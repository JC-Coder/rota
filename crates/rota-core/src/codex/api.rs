//! The two OpenAI endpoints Rota calls. They're what Codex itself uses, and the usage one
//! isn't documented, so every call can fail gracefully. Both addresses are fixed here and
//! never come from `auth.json`, `config.toml` or the environment, so a changed file can't
//! send a refresh token somewhere else (ADR 0016).

use std::future::Future;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::api::describe;
use crate::error::{Error, Result};

pub const TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
pub const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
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
}
