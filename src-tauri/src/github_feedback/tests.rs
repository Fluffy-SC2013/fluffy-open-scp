use super::*;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
struct Mock {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
    done: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Mock {
    fn new(responses: Vec<(u16, Value)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let done = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&done);
        let worker = thread::spawn(move || {
            let mut responses: VecDeque<_> = responses.into();
            while !stop.load(Ordering::SeqCst) && !responses.is_empty() {
                let (mut socket, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    Err(_) => break,
                };
                // Accepted sockets can inherit the listener's nonblocking mode on Windows.
                // Wait for the full request before sending the mock response.
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0; 4096];
                loop {
                    let count = socket.read(&mut chunk).unwrap_or(0);
                    if count == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..count]);
                    if let Some(index) = bytes.windows(4).position(|value| value == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&bytes[..index]);
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if bytes.len() >= index + 4 + length {
                            break;
                        }
                    }
                }
                recorded
                    .lock()
                    .unwrap()
                    .push(String::from_utf8(bytes).unwrap());
                let (status, body) = responses.pop_front().unwrap();
                let body = body.to_string();
                let response = format!(
                    "HTTP/1.1 {status} Result\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes());
            }
        });
        Self {
            url,
            requests,
            done,
            worker: Some(worker),
        }
    }
    fn service(&self) -> GithubFeedback {
        GithubFeedback {
            client: OnceLock::from(Ok(Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .build()
                .unwrap())),
            client_id: "test-client".into(),
            endpoints: Endpoints {
                oauth: self.url.clone(),
                api: self.url.clone(),
            },
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }
    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}
fn device() -> Value {
    json!({"device_code":"private-device-code","user_code":"ABCD-1234","expires_in":900,"interval":5})
}
fn access() -> Value {
    json!({"access_token":"private-access-token","token_type":"bearer","scope":"public_repo","expires_in":28800})
}
fn user() -> GithubUser {
    GithubUser {
        login: "octocat".into(),
        id: 1,
    }
}
fn signed_in(service: &GithubFeedback) {
    service.lock().unwrap().session = Some(Session {
        token: Token {
            value: "private-access-token".into(),
            expires: None,
        },
        user: user(),
    });
}
fn ready(service: &GithubFeedback) {
    service.lock().unwrap().flow.as_mut().unwrap().next_poll = Instant::now();
}
fn issue(retry: bool) -> IssueRequest {
    IssueRequest {
        title: "  A real problem  ".into(),
        body: "Description\n\nSteps".into(),
        retry_uncertain: retry,
    }
}
#[test]
fn github_feedback_device_flow_obeys_intervals_and_keeps_tokens_backend_only() {
    tauri::async_runtime::block_on(async {
        let mock = Mock::new(vec![
            (200, device()),
            (200, json!({"error":"authorization_pending"})),
            (200, json!({"error":"slow_down","interval":10})),
            (200, access()),
            (200, json!({"login":"octocat","id":1})),
            (
                201,
                json!({"number":42,"html_url":format!("{REPOSITORY_URL}/issues/42")}),
            ),
        ]);
        let service = mock.service();
        let login = service.start().await.unwrap();
        assert_eq!(mock.count(), 1);
        let visible = serde_json::to_string(&login).unwrap();
        assert!(!visible.contains("private-device-code"));
        assert!(visible.contains("ABCD-1234"));
        assert!(matches!(
            service.poll(login.id).await.unwrap(),
            auth::PollResult::Pending { .. }
        ));
        assert_eq!(mock.count(), 1);
        ready(&service);
        assert!(matches!(
            service.poll(login.id).await.unwrap(),
            auth::PollResult::Pending { .. }
        ));
        ready(&service);
        assert!(matches!(
            service.poll(login.id).await.unwrap(),
            auth::PollResult::Pending { retry_after: 10 }
        ));
        assert_eq!(service.lock().unwrap().flow.as_ref().unwrap().interval, 10);
        ready(&service);
        assert!(matches!(
            service.poll(login.id).await.unwrap(),
            auth::PollResult::Authorized { .. }
        ));
        let status = serde_json::to_string(&service.status().unwrap()).unwrap();
        assert!(status.contains("octocat"));
        assert!(!status.contains("private-access-token"));
        let created = service.create_issue(issue(false)).await.unwrap();
        assert_eq!(created.number, 42);
        let count = mock.count();
        assert_eq!(service.create_issue(issue(false)).await.unwrap().number, 42);
        assert_eq!(mock.count(), count);
        let requests = mock.requests.lock().unwrap();
        assert!(requests[0].contains("scope=public_repo"));
        assert!(!requests[0].contains("client_secret"));
        let last = requests.last().unwrap();
        assert!(last.starts_with(&format!("POST /repos/{REPOSITORY}/issues ")));
        assert!(
            last.to_lowercase()
                .contains("authorization: bearer private-access-token")
        );
        assert!(last.contains("\"title\":\"A real problem\""));
    });
}
#[test]
fn github_feedback_denial_expiry_and_cancel_are_terminal() {
    tauri::async_runtime::block_on(async {
        for (code, expected) in [
            ("access_denied", "github_auth_denied"),
            ("expired_token", "github_auth_expired"),
            ("device_flow_disabled", "github_configuration"),
        ] {
            let mock = Mock::new(vec![(200, device()), (200, json!({"error":code}))]);
            let service = mock.service();
            let login = service.start().await.unwrap();
            ready(&service);
            assert_eq!(service.poll(login.id).await.err().unwrap().code, expected);
            assert!(service.lock().unwrap().flow.is_none());
        }
        let mock = Mock::new(vec![(200, device())]);
        let service = mock.service();
        let login = service.start().await.unwrap();
        service.cancel(login.id).unwrap();
        assert_eq!(
            service.poll(login.id).await.err().unwrap().code,
            "github_auth_cancelled"
        );
        assert_eq!(mock.count(), 1);
    });
}
#[test]
fn github_feedback_profile_retry_does_not_exchange_a_second_token() {
    tauri::async_runtime::block_on(async {
        let mock = Mock::new(vec![
            (200, device()),
            (200, access()),
            (503, json!({"message":"unavailable"})),
            (200, json!({"login":"octocat","id":1})),
        ]);
        let service = mock.service();
        let login = service.start().await.unwrap();
        ready(&service);
        assert_eq!(
            service.poll(login.id).await.err().unwrap().code,
            "github_unavailable"
        );
        assert!(
            service
                .lock()
                .unwrap()
                .flow
                .as_ref()
                .unwrap()
                .token
                .is_some()
        );
        ready(&service);
        assert!(matches!(
            service.poll(login.id).await.unwrap(),
            auth::PollResult::Authorized { .. }
        ));
        assert_eq!(
            mock.requests
                .lock()
                .unwrap()
                .iter()
                .filter(|request| request.starts_with("POST /login/oauth/access_token"))
                .count(),
            1
        );
    });
}
#[test]
fn github_feedback_issue_errors_preserve_auth_and_never_blindly_retry_unknown_results() {
    tauri::async_runtime::block_on(async {
        for (status, expected) in [
            (401, "github_auth_required"),
            (403, "github_forbidden"),
            (404, "github_repository_unavailable"),
            (410, "github_repository_unavailable"),
            (422, "github_invalid_issue"),
            (429, "github_rate_limited"),
            (503, "github_submission_unknown"),
        ] {
            let mock = Mock::new(vec![(status, json!({"message":"not exposed"}))]);
            let service = mock.service();
            signed_in(&service);
            assert_eq!(
                service.create_issue(issue(false)).await.err().unwrap().code,
                expected
            );
            assert_eq!(mock.count(), 1);
            assert!(!service.lock().unwrap().submitting);
            assert_eq!(service.status().unwrap().user.is_none(), status == 401);
        }
        let mock = Mock::new(vec![
            (503, json!({})),
            (
                201,
                json!({"number":43,"html_url":format!("{REPOSITORY_URL}/issues/43")}),
            ),
        ]);
        let service = mock.service();
        signed_in(&service);
        assert_eq!(
            service.create_issue(issue(false)).await.err().unwrap().code,
            "github_submission_unknown"
        );
        assert!(service.create_issue(issue(false)).await.is_err());
        assert_eq!(mock.count(), 1);
        assert_eq!(service.create_issue(issue(true)).await.unwrap().number, 43);
        assert_eq!(mock.count(), 2);
    });
}
#[test]
fn github_feedback_validation_and_disconnect_do_not_make_requests() {
    tauri::async_runtime::block_on(async {
        let mock = Mock::new(vec![]);
        let service = mock.service();
        assert_eq!(
            service.create_issue(issue(false)).await.err().unwrap().code,
            "github_auth_required"
        );
        signed_in(&service);
        let mut invalid = issue(false);
        invalid.title = " ".into();
        assert_eq!(
            service.create_issue(invalid).await.err().unwrap().code,
            "github_invalid_issue"
        );
        service.lock().unwrap().submitting = true;
        assert_eq!(
            service.create_issue(issue(false)).await.err().unwrap().code,
            "github_busy"
        );
        assert_eq!(service.disconnect().err().unwrap().code, "github_busy");
        service.lock().unwrap().submitting = false;
        service.disconnect().unwrap();
        assert!(service.status().unwrap().user.is_none());
        assert_eq!(mock.count(), 0);
    });
}
