# 0010. Network: vendor endpoints only, OS certificate store

Status: Accepted · 2026-11-27

Amended by [0016](0016-openai-endpoints.md): OpenAI's renewal and usage endpoints.

## Context

Rota handles login keys, so every outside connection is a risk. Testing found two practical problems. Rust's built-in certificate list failed where antivirus or a corporate proxy re-signs HTTPS. Anthropic's login server also blocks some generic program names.

## Decision

- Rota connects only to:
  - Anthropic: `platform.claude.com` to renew logins, `api.anthropic.com` for usage and profile
  - xAI: the issuer's discovery and token endpoints, which must be `https`, and the billing endpoint for usage
  - GitHub releases, for updates
- HTTPS uses the OS certificate store (`reqwest` with `native-tls`).
- Requests identify themselves as `Rota/<version>`.
- There's no Rota server, no analytics and no crash reporting.
- The usage endpoints aren't documented. When one fails or changes, Rota shows "Usage unavailable", and switching keeps working.

## Consequences

- Works behind TLS-inspecting proxies.
- A new outside service means a new ADR and an update to SECURITY.md.
