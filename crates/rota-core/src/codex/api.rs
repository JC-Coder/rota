//! The OpenAI endpoints Rota calls. They're what Codex itself uses, and only the token one
//! is a standard, so every call can fail gracefully. Every address is fixed here and never
//! comes from `auth.json`, `config.toml` or the environment, so a changed file can't send a
//! token somewhere else (ADR 0016, 0019).

use std::future::Future;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::api::describe;
use crate::error::{Error, Result};

pub const TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
pub const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
/// The account's banked resets, with when each one runs out (ADR 0019).
pub const RESETS_URL: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
/// Spends one banked reset. Only ever called when the person confirms it (ADR 0019).
pub const USE_RESET_URL: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume";
/// The only sign-in server Rota will renew a login against.
pub const ISSUER: &str = "https://auth.openai.com";
/// Codex's public OAuth client id, used when the login doesn't name one.
pub const DEFAULT_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

/// What a renewal sends back. Any field can be missing, and Codex keeps the old value then.
#[derive(Clone, Deserialize)]
pub struct CodexToken {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct RefreshRequest {
    pub client_id: String,
    pub refresh_token: String,
}

impl std::fmt::Debug for RefreshRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshRequest").field("client_id", &self.client_id).finish_non_exhaustive()
    }
}

pub trait CodexApi: Send + Sync {
    fn refresh(&self, req: &RefreshRequest) -> impl Future<Output = Result<CodexToken>> + Send;
    fn usage(&self, access_token: &str, account_id: &str) -> impl Future<Output = Result<Value>> + Send;
    fn reset_credits(&self, access_token: &str, account_id: &str) -> impl Future<Output = Result<Value>> + Send;
    /// Spends one banked reset. `redeem_request_id` makes a repeat of the same request
    /// harmless, so pass a fresh one for each press of the button.
    fn use_reset(&self, access_token: &str, account_id: &str, redeem_request_id: &str) -> impl Future<Output = Result<Value>> + Send;
}

/// The body for [`USE_RESET_URL`]. No `credit_id`, so OpenAI picks which reset to spend.
pub fn use_reset_body(redeem_request_id: &str) -> Value {
    serde_json::json!({ "redeem_request_id": redeem_request_id })
}

pub struct HttpCodexApi {
    http: reqwest::Client,
}

impl HttpCodexApi {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Rota/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client builds");
        Self { http }
    }
}

impl Default for HttpCodexApi {
    fn default() -> Self {
        Self::new()
    }
}

fn net_err(e: reqwest::Error) -> Error {
    Error::CodexApi(describe(&e))
}

/// The error codes OpenAI uses when a refresh token can never work again.
fn is_dead_login(code: &str) -> bool {
    matches!(
        code.to_ascii_lowercase().as_str(),
        "invalid_grant" | "refresh_token_expired" | "refresh_token_reused" | "refresh_token_invalidated"
    )
}

/// The error code in a response body, whether it's `{"error": "code"}`,
/// `{"error": {"code": "code"}}` or `{"code": "code"}`.
fn error_code(body: &Value) -> Option<&str> {
    let err = body.get("error");
    err.and_then(Value::as_str)
        .or_else(|| err.and_then(|e| e.get("code")).and_then(Value::as_str))
        .or_else(|| body.get("code").and_then(Value::as_str))
}

/// Only the status goes into errors: the body can echo credentials.
async fn check(resp: reqwest::Response, refreshing: bool) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(Error::Unauthorized);
    }
    let body = resp.text().await.unwrap_or_default();
    let dead = serde_json::from_str::<Value>(&body).ok().and_then(|v| error_code(&v).map(is_dead_login)).unwrap_or(false);
    if refreshing && dead {
        return Err(Error::Unauthorized);
    }
    Err(Error::CodexApi(status.to_string()))
}

impl CodexApi for HttpCodexApi {
    async fn refresh(&self, req: &RefreshRequest) -> Result<CodexToken> {
        let body = serde_json::json!({
            "client_id": req.client_id,
            "grant_type": "refresh_token",
            "refresh_token": req.refresh_token,
        });
        let resp = self.http.post(TOKEN_URL).json(&body).send().await.map_err(net_err)?;
        check(resp, true).await?.json().await.map_err(net_err)
    }

    async fn usage(&self, access_token: &str, account_id: &str) -> Result<Value> {
        let resp = self
            .http
            .get(USAGE_URL)
            .bearer_auth(access_token)
            .header("ChatGPT-Account-Id", account_id)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(net_err)?;
        check(resp, false).await?.json().await.map_err(net_err)
    }

    async fn reset_credits(&self, access_token: &str, account_id: &str) -> Result<Value> {
        let resp = self
            .http
            .get(RESETS_URL)
            .bearer_auth(access_token)
            .header("ChatGPT-Account-Id", account_id)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(net_err)?;
        check(resp, false).await?.json().await.map_err(net_err)
    }

    async fn use_reset(&self, access_token: &str, account_id: &str, redeem_request_id: &str) -> Result<Value> {
        let resp = self
            .http
            .post(USE_RESET_URL)
            .bearer_auth(access_token)
            .header("ChatGPT-Account-Id", account_id)
            .header("Accept", "application/json")
            .json(&use_reset_body(redeem_request_id))
            .send()
            .await
            .map_err(net_err)?;
        check(resp, false).await?.json().await.map_err(net_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dead_logins_are_recognised_in_every_body_shape() {
        for body in [
            json!({"error": "refresh_token_reused"}),
            json!({"error": {"code": "refresh_token_expired", "message": "x"}}),
            json!({"code": "invalid_grant"}),
            json!({"error": "Refresh_Token_Invalidated"}),
        ] {
            assert!(error_code(&body).is_some_and(is_dead_login), "{body}");
        }
        assert!(!error_code(&json!({"error": "server_error"})).is_some_and(is_dead_login));
        assert!(error_code(&json!({})).is_none());
    }

    #[test]
    fn the_reset_body_lets_openai_pick_the_credit() {
        assert_eq!(use_reset_body("r-1"), json!({"redeem_request_id": "r-1"}));
    }
}
