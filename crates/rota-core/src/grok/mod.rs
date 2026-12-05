//! Grok Build support: the same account switching Rota does for Claude Code, for xAI's
//! `grok` coding agent.

pub mod api;
pub mod live;
pub mod signin;
pub mod usage;

mod rota;

#[cfg(test)]
pub(crate) mod tests;
