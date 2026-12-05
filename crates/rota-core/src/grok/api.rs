//! The xAI endpoints Rota calls. They're what Grok Build itself uses, and they aren't
//! documented, so every call can fail gracefully.

use std::future::Future;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::api::describe;
use crate::error::{Error, Result};

pub const BILLING_URL: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";

#[derive(Debug, Clone, Deserialize)]
pub struct GrokToken {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RefreshRequest {
    pub issuer: String,
    pub client_id: String,
    pub refresh_token: String,
    pub principal_type: Option<String>,
    pub principal_id: Option<String>,
}

pub trait GrokApi: Send + Sync {
    fn refresh(&self, req: &RefreshRequest) -> impl Future<Output = Result<GrokToken>> + Send;
    fn usage(&self, access_token: &str, user_id: &str) -> impl Future<Output = Result<Value>> + Send;
}

pub struct HttpGrokApi {
    http: reqwest::Client,
    version: tokio::sync::OnceCell<Option<String>>,
}

impl HttpGrokApi {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Rota/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client builds");
        Self { http, version: tokio::sync::OnceCell::new() }
    }

    async fn client_version(&self) -> Option<&str> {
        self.version
            .get_or_init(|| async {
                let grok = tokio::task::spawn_blocking(super::signin::find_grok).await.ok().flatten()?;
                super::signin::version(&grok).await
            })
            .await
            .as_deref()
    }
}

impl Default for HttpGrokApi {
    fn default() -> Self {
        Self::new()
    }
}

fn net_err(e: reqwest::Error) -> Error {
    Error::GrokApi(describe(&e))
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
    let dead = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v.get("error")?.as_str().map(|e| matches!(e, "invalid_grant" | "invalid_client")))
        .unwrap_or(false);
    if dead {
        return Err(Error::Unauthorized);
    }
    let snippet: String = body.chars().take(200).collect();
    Err(Error::GrokApi(format!("{status}: {snippet}")))
}

impl GrokApi for HttpGrokApi {
    async fn refresh(&self, req: &RefreshRequest) -> Result<GrokToken> {
        if !req.issuer.starts_with("https://") {
            return Err(Error::GrokApi(format!("unexpected sign-in server {}", req.issuer)));
        }
        let config_url = format!("{}/.well-known/openid-configuration", req.issuer.trim_end_matches('/'));
        let config: Value = check(self.http.get(config_url).send().await.map_err(net_err)?)
            .await?
            .json()
            .await
            .map_err(net_err)?;
        let endpoint = config
            .get("token_endpoint")
            .and_then(Value::as_str)
            .filter(|e| e.starts_with("https://"))
            .ok_or_else(|| Error::GrokApi("the sign-in server didn't say where to renew logins".into()))?;
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", req.refresh_token.as_str()),
            ("client_id", req.client_id.as_str()),
        ];
        if let (Some(t), Some(id)) = (&req.principal_type, &req.principal_id) {
            form.push(("principal_type", t));
            form.push(("principal_id", id));
        }
        let resp = self.http.post(endpoint).form(&form).send().await.map_err(net_err)?;
        check(resp).await?.json().await.map_err(net_err)
    }

    async fn usage(&self, access_token: &str, user_id: &str) -> Result<Value> {
        let mut req = self
            .http
            .get(BILLING_URL)
            .bearer_auth(access_token)
            .header("X-XAI-Token-Auth", "xai-grok-cli")
            .header("x-userid", user_id)
            .header("x-grok-client-mode", "headless");
        if let Some(v) = self.client_version().await {
            req = req.header("x-grok-client-version", v);
        }
        check(req.send().await.map_err(net_err)?).await?.json().await.map_err(net_err)
    }
}
