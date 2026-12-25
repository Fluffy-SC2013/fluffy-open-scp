use super::*;
use serde_json::Value;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLogin {
    pub id: u64,
    pub user_code: String,
    pub verification_uri: &'static str,
    pub expires_in: u64,
    pub interval: u64,
}
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PollResult {
    Pending {
        #[serde(rename = "retryAfter")]
        retry_after: u64,
    },
    Authorized {
        user: GithubUser,
    },
}
impl GithubFeedback {
    pub async fn start(&self) -> Result<DeviceLogin, CommandError> {
        if self.client_id.is_empty() {
            return Err(error("github_not_configured"));
        }
        let id = {
            let mut state = self.lock()?;
            state.expire();
            if state.submitting {
                return Err(error("github_busy"));
            }
            state.epoch += 1;
            state.flow = None;
            state.session = None;
            state.last = None;
            state.epoch
        };
        let result = http::json(
            self.client()?
                .post(format!("{}/login/device/code", self.endpoints.oauth))
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", self.client_id.as_str()),
                    ("scope", "public_repo"),
                ]),
            false,
        )
        .await?;
        if let Some(code) = result["error"].as_str() {
            return Err(oauth_error(code));
        }
        let device_code = result["device_code"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| error("github_invalid_response"))?
            .to_owned();
        let user_code = result["user_code"]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 32)
            .ok_or_else(|| error("github_invalid_response"))?
            .to_owned();
        let expires_in = result["expires_in"]
            .as_u64()
            .filter(|s| *s > 0 && *s <= 3600)
            .ok_or_else(|| error("github_invalid_response"))?;
        let interval = result["interval"].as_u64().unwrap_or(5).clamp(5, 300);
        let mut state = self.lock()?;
        if state.epoch != id {
            return Err(error("github_auth_cancelled"));
        }
        state.flow = Some(Flow {
            id,
            device_code,
            expires: Instant::now() + Duration::from_secs(expires_in),
            next_poll: Instant::now() + Duration::from_secs(interval),
            interval,
            in_flight: false,
            token: None,
        });
        Ok(DeviceLogin {
            id,
            user_code,
            verification_uri: DEVICE_URL,
            expires_in,
            interval,
        })
    }
    pub async fn poll(&self, id: u64) -> Result<PollResult, CommandError> {
        let (code, cached) = {
            let mut state = self.lock()?;
            let flow = state
                .flow
                .as_mut()
                .filter(|f| f.id == id)
                .ok_or_else(|| error("github_auth_cancelled"))?;
            if flow.token.is_none() && flow.expires <= Instant::now() {
                state.flow = None;
                return Err(error("github_auth_expired"));
            }
            if flow.in_flight || flow.next_poll > Instant::now() {
                return Ok(PollResult::Pending {
                    retry_after: flow
                        .next_poll
                        .saturating_duration_since(Instant::now())
                        .as_secs()
                        .saturating_add(1)
                        .max(1),
                });
            }
            flow.in_flight = true;
            flow.next_poll = Instant::now() + Duration::from_secs(flow.interval);
            (flow.device_code.clone(), flow.token.clone())
        };
        let _flight = FlowFlight {
            state: Arc::clone(&self.inner),
            id,
        };
        let token = if let Some(token) = cached {
            token
        } else {
            let result = http::json(
                self.client()?
                    .post(format!("{}/login/oauth/access_token", self.endpoints.oauth))
                    .header("Accept", "application/json")
                    .form(&[
                        ("client_id", self.client_id.as_str()),
                        ("device_code", code.as_str()),
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ]),
                false,
            )
            .await?;
            if let Some(code) = result["error"].as_str() {
                let mut state = self.lock()?;
                let flow = state
                    .flow
                    .as_mut()
                    .filter(|f| f.id == id)
                    .ok_or_else(|| error("github_auth_cancelled"))?;
                if code == "authorization_pending" || code == "slow_down" {
                    if code == "slow_down" {
                        flow.interval = (flow.interval + 5)
                            .max(result["interval"].as_u64().unwrap_or(0))
                            .min(3600);
                    }
                    flow.next_poll = Instant::now() + Duration::from_secs(flow.interval);
                    return Ok(PollResult::Pending {
                        retry_after: flow.interval,
                    });
                }
                state.flow = None;
                return Err(oauth_error(code));
            }
            let token = match token(&result) {
                Ok(token) => token,
                Err(e) => {
                    self.cancel(id)?;
                    return Err(e);
                }
            };
            let mut state = self.lock()?;
            let flow = state
                .flow
                .as_mut()
                .filter(|f| f.id == id)
                .ok_or_else(|| error("github_auth_cancelled"))?;
            flow.token = Some(token.clone());
            token
        };
        if token.expires.is_some_and(|time| time <= Instant::now()) {
            self.cancel(id)?;
            return Err(error("github_auth_expired"));
        }
        let user: GithubUser = serde_json::from_value(
            http::json(
                self.client()?
                    .get(format!("{}/user", self.endpoints.api))
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2026-03-10")
                    .bearer_auth(&token.value),
                false,
            )
            .await?,
        )
        .map_err(|_| error("github_invalid_response"))?;
        if user.id == 0
            || user.login.is_empty()
            || user.login.len() > 100
            || !user
                .login
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(error("github_invalid_response"));
        }
        let mut state = self.lock()?;
        if state.flow.as_ref().is_none_or(|f| f.id != id) {
            return Err(error("github_auth_cancelled"));
        }
        state.session = Some(Session {
            token,
            user: user.clone(),
        });
        state.flow = None;
        Ok(PollResult::Authorized { user })
    }
}
fn token(value: &Value) -> Result<Token, CommandError> {
    if value["token_type"]
        .as_str()
        .is_none_or(|value| !value.eq_ignore_ascii_case("bearer"))
    {
        return Err(error("github_invalid_response"));
    }
    let granted = value["scope"]
        .as_str()
        .unwrap_or("")
        .split([',', ' '])
        .any(|scope| scope == "public_repo" || scope == "repo");
    if !granted {
        return Err(error("github_forbidden"));
    }
    let token = value["access_token"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| error("github_invalid_response"))?;
    let expires = value["expires_in"]
        .as_u64()
        .map(|seconds| Instant::now() + Duration::from_secs(seconds.min(365 * 24 * 3600)));
    Ok(Token {
        value: token.into(),
        expires,
    })
}
fn oauth_error(code: &str) -> CommandError {
    error(match code {
        "access_denied" => "github_auth_denied",
        "expired_token" | "token_expired" => "github_auth_expired",
        "device_flow_disabled" | "incorrect_client_credentials" => "github_configuration",
        _ => "github_auth_failed",
    })
}
struct FlowFlight {
    state: Arc<Mutex<Inner>>,
    id: u64,
}
impl Drop for FlowFlight {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(flow) = state.flow.as_mut().filter(|flow| flow.id == self.id) {
                flow.in_flight = false;
            }
        }
    }
}
