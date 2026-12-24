//! Rota core: keeps several Claude Code and Grok Build logins and swaps the live one, so
//! every app using the tool's default folder follows the switch.

pub mod alerts;
pub mod antigravity;
pub mod api;
pub mod codex;
pub mod error;
pub mod folders;
pub mod grok;
pub mod live;
pub mod login;
mod rota;
pub mod sessions;
pub mod settings;
pub mod setup;
pub mod signin;
pub mod store;
pub mod usage;
pub mod vault;
#[cfg(target_os = "macos")]
pub mod mac_vault;

pub use error::{Error, Result};
pub use rota::{AccountView, COLORS, Rota, SyncOutcome, email_of, plan_label, uuid_of};

#[cfg(test)]
mod tests;
