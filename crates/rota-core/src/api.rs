//! The few Anthropic endpoints Rota calls. They're what Claude Code itself uses, and
//! they aren't documented, so every call can fail gracefully.

use std::future::Future;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::error::{Error, Result};

pub const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
pub const API_BASE: &str = "https://api.anthropic.com";
/// Claude Code's public OAuth client id.
pub const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const OAUTH_BETA: &str = "oauth-2025-04-20";

#[derive(Debug, Clone, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    pub expires_in: i64,
    #[serde(default)]
    pub refresh_token_expires_in: Option<i64>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    pub account: ProfileAccount,
    #[serde(default)]
    pub organization: Option<ProfileOrg>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileAccount {
    pub uuid: String,
    pub email: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileOrg {
    #[serde(default)]
    pub name: Option<String>,
}

pub trait Api: Send + Sync {
    fn refresh(&self, refresh_token: &str, scopes: &[String]) -> impl Future<Output = Result<TokenResponse>> + Send;
    fn profile(&self, access_token: &str) -> impl Future<Output = Result<Profile>> + Send;
    fn usage(&self, access_token: &str) -> impl Future<Output = Result<Value>> + Send;
}

pub struct HttpApi {
    http: reqwest::Client,
}

impl HttpApi {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            // Anthropic's edge rejects some generic client names, so always send ours.
            .user_agent(concat!("Rota/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client builds");
        Self { http }
    }

    async fn get_json(&self, path: &str, access_token: &str) -> Result<Value> {
        let resp = self
            .http
            .get(format!("{API_BASE}{path}"))
            .bearer_auth(access_token)
            .header("anthropic-beta", OAUTH_BETA)
            .send()
            .await
            .map_err(net_err)?;
        check(resp).await?.json().await.map_err(net_err)
    }
}

impl Default for HttpApi {
    fn default() -> Self {
        Self::new()
    }
}

fn net_err(e: reqwest::Error) -> Error {
    Error::Api(describe(&e))
}

/// Include the underlying cause (TLS, DNS, ...) so failures are diagnosable.
pub(crate) fn describe(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        src = s.source();
    }
    msg
}

async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(Error::Unauthorized);
    }
    let body = resp.text().await.unwrap_or_default();
    // invalid_grant means the long key is dead or was replaced: needs a new sign-in.
    if status == reqwest::StatusCode::BAD_REQUEST && body.contains("invalid_grant") {
        return Err(Error::Unauthorized);
    }
    let snippet: String = body.chars().take(200).collect();
    Err(Error::Api(format!("{status}: {snippet}")))
}

impl Api for HttpApi {
    async fn refresh(&self, refresh_token: &str, scopes: &[String]) -> Result<TokenResponse> {
        let body = serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "client_id": CLIENT_ID,
            "scope": scopes.join(" "),
        });
        let resp = self
            .http
            .post(TOKEN_URL)
            .json(&body)
            .send()
            .await
            .map_err(net_err)?;
        check(resp).await?.json().await.map_err(net_err)
    }

    async fn profile(&self, access_token: &str) -> Result<Profile> {
        let v = self.get_json("/api/oauth/profile", access_token).await?;
        serde_json::from_value(v).map_err(|e| Error::Api(format!("unexpected profile shape: {e}")))
    }

    async fn usage(&self, access_token: &str) -> Result<Value> {
        self.get_json("/api/oauth/usage", access_token).await
    }
}
