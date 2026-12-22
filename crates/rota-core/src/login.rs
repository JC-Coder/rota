//! Helpers for the `claudeAiOauth` login block. We keep it as raw JSON so fields we
//! don't know about survive a round trip untouched.

use serde_json::Value;

use crate::api::TokenResponse;

pub fn access_token(login: &Value) -> Option<&str> {
    login.get("accessToken")?.as_str()
}

pub fn refresh_token(login: &Value) -> Option<&str> {
    login.get("refreshToken")?.as_str().filter(|t| !t.is_empty())
}

/// When the short key runs out (ms since epoch).
pub fn expires_at(login: &Value) -> Option<i64> {
    login.get("expiresAt")?.as_i64()
}

/// When the long key runs out and a real sign-in is needed (ms since epoch).
pub fn refresh_expires_at(login: &Value) -> Option<i64> {
    login.get("refreshTokenExpiresAt")?.as_i64()
}

pub fn scopes(login: &Value) -> Vec<String> {
    login
        .get("scopes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// True if the short key is missing or runs out within `margin_ms`.
pub fn needs_refresh(login: &Value, now_ms: i64, margin_ms: i64) -> bool {
    expires_at(login).is_none_or(|t| t <= now_ms + margin_ms)
}

/// True if only a new sign-in helps. Signed-out logins can keep their block with empty keys.
pub fn is_dead(login: &Value, now_ms: i64) -> bool {
    refresh_token(login).is_none() || refresh_expires_at(login).is_some_and(|t| t <= now_ms)
}

pub fn same_login(a: &Value, b: &Value) -> bool {
    refresh_token(a).is_some() && refresh_token(a) == refresh_token(b)
}

/// Apply a refresh response the same way Claude Code does.
pub fn apply_refresh(login: &mut Value, resp: &TokenResponse, now_ms: i64) {
    let Some(obj) = login.as_object_mut() else { return };
    obj.insert("accessToken".into(), resp.access_token.clone().into());
    if let Some(rt) = &resp.refresh_token {
        obj.insert("refreshToken".into(), rt.clone().into());
    }
    obj.insert("expiresAt".into(), (now_ms + resp.expires_in * 1000).into());
    if let Some(secs) = resp.refresh_token_expires_in {
        obj.insert("refreshTokenExpiresAt".into(), (now_ms + secs * 1000).into());
    }
    if let Some(scope) = resp.scope.as_deref().filter(|s| !s.is_empty()) {
        let list: Vec<Value> = scope.split(' ').map(|s| s.to_string().into()).collect();
        obj.insert("scopes".into(), list.into());
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn apply_refresh_updates_keys_and_keeps_the_rest() {
        let mut l = json!({"accessToken":"a","refreshToken":"r","expiresAt":1,"subscriptionType":"max","scopes":["x"]});
        let resp = TokenResponse {
            access_token: "a2".into(),
            refresh_token: Some("r2".into()),
            expires_in: 100,
            refresh_token_expires_in: Some(200),
            scope: Some("x y".into()),
        };
        apply_refresh(&mut l, &resp, 1_000);
        assert_eq!(l["accessToken"], "a2");
        assert_eq!(l["refreshToken"], "r2");
        assert_eq!(l["expiresAt"], 101_000);
        assert_eq!(l["refreshTokenExpiresAt"], 201_000);
        assert_eq!(l["subscriptionType"], "max");
        assert_eq!(scopes(&l), vec!["x", "y"]);
    }

    #[test]
    fn needs_refresh_uses_margin() {
        let l = json!({"expiresAt": 10_000});
        assert!(!needs_refresh(&l, 0, 5_000));
        assert!(needs_refresh(&l, 6_000, 5_000));
        assert!(needs_refresh(&json!({}), 0, 0));
    }
}
