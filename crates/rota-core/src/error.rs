use std::path::PathBuf;

use crate::store::Tool;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Antigravity(&'static str),

    #[error("couldn't read or write {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },

    #[error("{path} isn't valid JSON: {source}")]
    Json { path: PathBuf, source: serde_json::Error },

    #[error("couldn't find your home folder")]
    NoHome,

    #[error("Couldn't confirm this is still the active login. Refresh Rota and try again.")]
    LoginChanged,

    #[error("Couldn't verify local sign-out. The account is still saved in Rota.")]
    SignOutFailed,

    #[error("secure storage error: {0}")]
    Vault(String),

    #[error("no account called {0:?}")]
    UnknownAccount(String),

    #[error("{0} has no saved login. Sign in to it again.")]
    NoSavedLogin(String),

    #[error("the current {} login ({email}) isn't in Rota yet. Add it first so it isn't lost.", .tool.label())]
    UnknownLiveLogin { email: String, tool: Tool },

    #[error("you signed in as {got}, but this account is {expected}. Nothing was saved.")]
    WrongAccount { expected: String, got: String },

    #[error("that account is already in Rota as {0:?}")]
    DuplicateAccount(String),

    #[error("Claude Code isn't installed, or Rota can't find it")]
    ClaudeNotFound,

    #[error("Grok Build isn't installed, or Rota can't find it")]
    GrokNotFound,

    #[error("Grok Build is renewing its login. Try again in a moment.")]
    GrokBusy,

    #[error("Codex isn't installed, or Rota can't find it")]
    CodexNotFound,

    #[error("Codex is busy with its login file. Try again in a moment.")]
    CodexBusy,

    #[error("Codex is renewing this login, try again in a moment.")]
    CodexRenewing,

    #[error("sign-in didn't finish: {0}")]
    LoginFailed(String),

    #[error("The login was rejected (it may have expired). Sign in again.")]
    Unauthorized,

    #[error("Anthropic request failed: {0}")]
    Api(String),

    #[error("xAI request failed: {0}")]
    GrokApi(String),

    #[error("OpenAI request failed: {0}")]
    CodexApi(String),

    #[error("{0}")]
    CodexUnsupportedStore(String),

    #[error("the switch didn't stick, so nothing was changed: {0}")]
    SwitchVerifyFailed(String),

    #[error("{0}")]
    Unsupported(&'static str),

    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn io_err(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}
