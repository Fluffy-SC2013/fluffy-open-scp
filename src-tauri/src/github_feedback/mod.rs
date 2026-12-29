//! GitHub feedback boundary: one fixed public repository, credentials in process memory only.
mod auth;
mod http;
#[cfg(test)]
mod tests;
use crate::activity::CommandError;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
pub const REPOSITORY: &str = "Fluffy-SC2013/fluffy-open-scp";
pub const REPOSITORY_URL: &str = "https://github.com/Fluffy-SC2013/fluffy-open-scp";
const DEVICE_URL: &str = "https://github.com/login/device";
fn error(code: &str) -> CommandError {
    CommandError::new(code, code)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct GithubUser {
    pub login: String,
    pub id: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedIssue {
    pub number: u64,
    pub url: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    configured: bool,
    repository: &'static str,
    repository_url: &'static str,
    user: Option<GithubUser>,
    version: &'static str,
    os: &'static str,
    arch: &'static str,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssueRequest {
    title: String,
    body: String,
    #[serde(default)]
    retry_uncertain: bool,
}
#[derive(Clone)]
struct Token {
    value: String,
    expires: Option<Instant>,
}
struct Session {
    token: Token,
    user: GithubUser,
}
struct Flow {
    id: u64,
    device_code: String,
    expires: Instant,
    next_poll: Instant,
    interval: u64,
    in_flight: bool,
    token: Option<Token>,
}
#[derive(Default)]
struct Inner {
    epoch: u64,
    flow: Option<Flow>,
    session: Option<Session>,
    submitting: bool,
    last: Option<(String, CreatedIssue)>,
    uncertain: Option<String>,
}
impl Inner {
    fn expire(&mut self) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.token.expires.is_some_and(|time| time <= Instant::now()))
        {
            self.session = None;
            self.last = None;
        }
    }
}
#[derive(Clone)]
struct Endpoints {
    oauth: String,
    api: String,
}
pub struct GithubFeedback {
    client: OnceLock<Result<Client, ()>>,
    client_id: String,
    endpoints: Endpoints,
    inner: Arc<Mutex<Inner>>,
}
impl GithubFeedback {
    pub fn new() -> Self {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../config/github-oauth.json"))
                .unwrap_or_default();
        Self {
            client: OnceLock::new(),
            client_id: config["client_id"].as_str().unwrap_or("").into(),
            endpoints: Endpoints {
                oauth: "https://github.com".into(),
                api: "https://api.github.com".into(),
            },
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }
    // Initialize the network stack only when feedback is used; never delay or fail app startup.
    fn client(&self) -> Result<&Client, CommandError> {
        self.client
            .get_or_init(|| {
                Client::builder()
                    .https_only(true)
                    .redirect(reqwest::redirect::Policy::none())
                    .retry(reqwest::retry::never())
                    .timeout(Duration::from_secs(25))
                    .connect_timeout(Duration::from_secs(10))
                    .user_agent(concat!("OpenSCP-Feedback/", env!("CARGO_PKG_VERSION")))
                    .build()
                    .map_err(|_| ())
            })
            .as_ref()
            .map_err(|_| error("github_unavailable"))
    }
    fn lock(&self) -> Result<MutexGuard<'_, Inner>, CommandError> {
        self.inner.lock().map_err(|_| error("github_internal"))
    }
    pub fn status(&self) -> Result<Status, CommandError> {
        let mut state = self.lock()?;
        state.expire();
        Ok(Status {
            configured: !self.client_id.is_empty(),
            repository: REPOSITORY,
            repository_url: REPOSITORY_URL,
            user: state.session.as_ref().map(|s| s.user.clone()),
            version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        })
    }
    fn cancel(&self, id: u64) -> Result<(), CommandError> {
        let mut state = self.lock()?;
        if state.flow.as_ref().is_some_and(|f| f.id == id) {
            state.epoch += 1;
            state.flow = None;
        }
        Ok(())
    }
    fn disconnect(&self) -> Result<(), CommandError> {
        let mut state = self.lock()?;
        if state.submitting {
            return Err(error("github_busy"));
        }
        state.epoch += 1;
        state.flow = None;
        state.session = None;
        state.last = None;
        state.uncertain = None;
        Ok(())
    }
    pub async fn create_issue(&self, request: IssueRequest) -> Result<CreatedIssue, CommandError> {
        let title = request.title.trim();
        let body = request.body.trim();
        if title.is_empty()
            || title.chars().count() > 256
            || body.is_empty()
            || body.chars().count() > 65536
        {
            return Err(error("github_invalid_issue"));
        }
        let signature = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(title, body)).map_err(|_| error("github_invalid_issue"))?
            )
        );
        let token = {
            let mut state = self.lock()?;
            state.expire();
            let session = state
                .session
                .as_ref()
                .ok_or_else(|| error("github_auth_required"))?;
            let token = session.token.value.clone();
            if let Some((key, issue)) = &state.last {
                if *key == signature {
                    return Ok(issue.clone());
                }
            }
            if state.submitting {
                return Err(error("github_busy"));
            }
            if state.uncertain.as_deref() == Some(&signature) && !request.retry_uncertain {
                return Err(error("github_submission_unknown"));
            }
            state.submitting = true;
            token
        };
        let _flight = SubmitFlight(Arc::clone(&self.inner));
        let response = http::json(
            self.client()?
                .post(format!("{}/repos/{REPOSITORY}/issues", self.endpoints.api))
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2026-03-10")
                .bearer_auth(&token)
                .json(&serde_json::json!({"title":title,"body":body})),
            true,
        )
        .await;
        let outcome = response.and_then(|value| {
            let number = value["number"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| error("github_submission_unknown"))?;
            let url = value["html_url"]
                .as_str()
                .ok_or_else(|| error("github_submission_unknown"))?;
            if url != format!("{REPOSITORY_URL}/issues/{number}") {
                return Err(error("github_submission_unknown"));
            }
            Ok(CreatedIssue {
                number,
                url: url.into(),
            })
        });
        let mut state = self.lock()?;
        match &outcome {
            Ok(issue) => {
                state.last = Some((signature, issue.clone()));
                state.uncertain = None;
            }
            Err(e) if e.code == "github_submission_unknown" => state.uncertain = Some(signature),
            Err(e) if e.code == "github_auth_required" => {
                state.session = None;
                state.last = None;
            }
            _ => {}
        }
        outcome
    }
}
struct SubmitFlight(Arc<Mutex<Inner>>);
impl Drop for SubmitFlight {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.submitting = false;
        }
    }
}
#[cfg_attr(tauri_host, tauri::command)]
pub fn feedback_github_status(
    state: crate::host::State<'_, GithubFeedback>,
) -> Result<Status, CommandError> {
    state.status()
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn feedback_github_start(
    state: crate::host::State<'_, GithubFeedback>,
) -> Result<auth::DeviceLogin, CommandError> {
    state.start().await
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn feedback_github_poll(
    state: crate::host::State<'_, GithubFeedback>,
    id: u64,
) -> Result<auth::PollResult, CommandError> {
    state.poll(id).await
}
#[cfg_attr(tauri_host, tauri::command)]
pub fn feedback_github_cancel(
    state: crate::host::State<'_, GithubFeedback>,
    id: u64,
) -> Result<(), CommandError> {
    state.cancel(id)
}
#[cfg_attr(tauri_host, tauri::command)]
pub fn feedback_github_disconnect(
    state: crate::host::State<'_, GithubFeedback>,
) -> Result<(), CommandError> {
    state.disconnect()
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn feedback_github_create_issue(
    state: crate::host::State<'_, GithubFeedback>,
    request: IssueRequest,
) -> Result<CreatedIssue, CommandError> {
    state.create_issue(request).await
}
#[cfg_attr(tauri_host, tauri::command)]
pub fn feedback_github_open(target: String, number: Option<u64>) -> Result<(), CommandError> {
    let url = match target.as_str() {
        "authorize" => DEVICE_URL.into(),
        "issues" => format!("{REPOSITORY_URL}/issues"),
        "issue" => format!(
            "{REPOSITORY_URL}/issues/{}",
            number
                .filter(|n| *n > 0)
                .ok_or_else(|| error("github_invalid_link"))?
        ),
        _ => return Err(error("github_invalid_link")),
    };
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", &url])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| error("github_browser_failed"))?;
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(&url)
        .spawn()
        .map_err(|_| error("github_browser_failed"))?;
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    std::process::Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map_err(|_| error("github_browser_failed"))?;
    Ok(())
}
