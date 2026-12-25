use super::*;
/// Do not return raw HTTP bodies or transport diagnostics: they may contain credentials.
pub(super) async fn json(
    request: reqwest::RequestBuilder,
    creating: bool,
) -> Result<serde_json::Value, CommandError> {
    let response = request.send().await.map_err(|e| {
        error(if creating && !e.is_connect() {
            "github_submission_unknown"
        } else {
            "github_network"
        })
    })?;
    let status = response.status();
    if !status.is_success() {
        let rate_limited = status.as_u16() == 429
            || response.headers().contains_key("retry-after")
            || response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0");
        return Err(error(if rate_limited {
            "github_rate_limited"
        } else {
            match status.as_u16() {
                401 => "github_auth_required",
                403 => "github_forbidden",
                404 | 410 => "github_repository_unavailable",
                422 => "github_invalid_issue",
                500..=599 if creating => "github_submission_unknown",
                _ => "github_unavailable",
            }
        }));
    }
    let invalid = if creating {
        "github_submission_unknown"
    } else {
        "github_invalid_response"
    };
    if response
        .content_length()
        .is_some_and(|length| length > 1024 * 1024)
    {
        return Err(error(invalid));
    }
    let bytes = response.bytes().await.map_err(|_| error(invalid))?;
    if bytes.len() > 1024 * 1024 {
        return Err(error(invalid));
    }
    serde_json::from_slice(&bytes).map_err(|_| error(invalid))
}
