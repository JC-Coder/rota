//! Checks that every app follows Rota's switches, i.e. uses the default Claude folder.
//!
//! Things that pin an app to one account's folder:
//! - a `CLAUDE_CONFIG_DIR` environment variable
//! - VS Code (and forks) `claudeCode.environmentVariables` setting with `CLAUDE_CONFIG_DIR`
//! - T3 Code provider instances with their own `homePath`

use std::ops::Range;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result, io_err};

const EDITORS: &[&str] = &["Code", "Code - Insiders", "Cursor", "Windsurf", "VSCodium"];
const VSCODE_KEY: &str = "claudeCode.environmentVariables";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub id: String,
    pub app: String,
    pub title: String,
    pub detail: String,
    pub fixable: bool,
}

pub fn check() -> Vec<Issue> {
    let mut out = vec![];
    if let Some(dir) = user_env_config_dir() {
        out.push(Issue {
            id: "env".into(),
            app: "System".into(),
            title: "CLAUDE_CONFIG_DIR is set for your user".into(),
            detail: format!(
                "Apps started from your desktop use {dir} instead of the default folder. Remove the CLAUDE_CONFIG_DIR environment variable, then sign out and back in to your computer."
            ),
            fixable: false,
        });
    }
    for (app, path) in editor_settings() {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Some(dirs) = pinned_dirs(&text)
            && !dirs.is_empty()
        {
            out.push(Issue {
                id: format!("editor:{app}"),
                app: editor_name(&app).into(),
                title: format!("{} is pinned to one account", editor_name(&app)),
                detail: format!(
                    "Its Claude extension uses {} instead of the default folder. Fixing removes that setting (a backup is kept). Reload the window afterwards.",
                    dirs.join(", ")
                ),
                fixable: true,
            });
        }
    }
    if let Some(names) = t3_pinned_providers() {
        out.push(Issue {
            id: "t3".into(),
            app: "T3 Code".into(),
            title: "T3 Code has its own per-account Claude providers".into(),
            detail: format!(
                "{} keep their own logins and won't follow Rota. Pick the plain Claude provider in T3 Code to use whichever account Rota has switched to.",
                names.join(", ")
            ),
            fixable: false,
        });
    }
    out
}

pub fn fix(id: &str) -> Result<()> {
    let Some(app) = id.strip_prefix("editor:") else {
        return Err(Error::Unsupported("this one has to be changed by hand"));
    };
    let path = editor_settings()
        .into_iter()
        .find(|(a, _)| a == app)
        .map(|(_, p)| p)
        .ok_or_else(|| Error::UnknownAccount(app.into()))?;
    let text = std::fs::read_to_string(&path).map_err(io_err(&path))?;
    let Some(new_text) = unpin(&text) else { return Ok(()) };
    let backup = path.with_extension("json.rota-backup");
    if !backup.exists() {
        std::fs::write(&backup, &text).map_err(io_err(&backup))?;
    }
    crate::live::atomic_write(&path, new_text.as_bytes())
}

/// `CLAUDE_CONFIG_DIR` as desktop apps see it. On Windows that's the saved user and
/// system variables (this process may have been started from a terminal that set it just
/// for itself). Elsewhere it's this process's environment.
fn user_env_config_dir() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for key in [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"] {
            let out = std::process::Command::new("reg")
                .args(["query", key, "/v", "CLAUDE_CONFIG_DIR"])
                .creation_flags(0x0800_0000)
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(v) = text
                .lines()
                .find_map(|l| l.split_once("REG_EXPAND_SZ").or_else(|| l.split_once("REG_SZ")).map(|(_, v)| v.trim().to_string()))
                .filter(|v| !v.is_empty())
            {
                return Some(v);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|v| !v.is_empty())
    }
}

fn editor_name(app: &str) -> &str {
    match app {
        "Code" => "VS Code",
        "Code - Insiders" => "VS Code Insiders",
        other => other,
    }
}

fn editor_settings() -> Vec<(String, PathBuf)> {
    let Some(base) = (if cfg!(target_os = "linux") { dirs::config_dir() } else { dirs::data_dir() }) else {
        return vec![];
    };
    EDITORS
        .iter()
        .map(|a| (a.to_string(), base.join(a).join("User").join("settings.json")))
        .filter(|(_, p)| p.is_file())
        .collect()
}

fn t3_pinned_providers() -> Option<Vec<String>> {
    let path = dirs::home_dir()?.join(".t3").join("userdata").join("settings.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let names: Vec<String> = v
        .get("providerInstances")?
        .as_object()?
        .values()
        .filter(|p| p.get("driver").and_then(Value::as_str) == Some("claudeAgent"))
        .filter(|p| p.get("enabled").and_then(Value::as_bool).unwrap_or(true))
        .filter(|p| p.pointer("/config/homePath").and_then(Value::as_str).is_some_and(|h| !h.is_empty()))
        .filter_map(|p| p.get("displayName").and_then(Value::as_str).map(String::from))
        .collect();
    (!names.is_empty()).then_some(names)
}

/// Folders an app is set to use instead of the default one, with the app's name.
pub fn pinned_folders() -> Vec<(String, PathBuf)> {
    let mut out = vec![];
    if let Some(dir) = user_env_config_dir() {
        out.push(("your CLAUDE_CONFIG_DIR setting".into(), expand_home(&dir)));
    }
    for (app, path) in editor_settings() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            for d in pinned_dirs(&text).unwrap_or_default() {
                out.push((editor_name(&app).into(), expand_home(&d)));
            }
        }
    }
    for d in t3_provider_homes() {
        out.push(("T3 Code".into(), d.join(".claude")));
        out.push(("T3 Code".into(), d));
    }
    out
}

/// Every Claude provider's folder in T3 Code, including ones that are turned off, since
/// turning one back on would need its folder.
fn t3_provider_homes() -> Vec<PathBuf> {
    let Some(path) = dirs::home_dir().map(|h| h.join(".t3").join("userdata").join("settings.json")) else { return vec![] };
    let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return vec![] };
    let Some(providers) = v.get("providerInstances").and_then(Value::as_object) else { return vec![] };
    providers
        .values()
        .filter(|p| p.get("driver").and_then(Value::as_str) == Some("claudeAgent"))
        .filter_map(|p| p.pointer("/config/homePath").and_then(Value::as_str))
        .filter(|h| !h.is_empty())
        .map(expand_home)
        .collect()
}

fn expand_home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(p),
    }
}

/// The `CLAUDE_CONFIG_DIR` values set in the editor's Claude extension settings.
fn pinned_dirs(text: &str) -> Option<Vec<String>> {
    let range = find_value(text, VSCODE_KEY)?;
    let arr = parse_lenient(&text[range])?;
    Some(
        arr.as_array()?
            .iter()
            .filter(|e| e.get("name").and_then(Value::as_str) == Some("CLAUDE_CONFIG_DIR"))
            .filter_map(|e| e.get("value").and_then(Value::as_str).map(String::from))
            .collect(),
    )
}

/// Remove `CLAUDE_CONFIG_DIR` entries from the setting, leaving the rest of the file
/// (comments, formatting, trailing commas) exactly as it was.
fn unpin(text: &str) -> Option<String> {
    let range = find_value(text, VSCODE_KEY)?;
    let arr = parse_lenient(&text[range.clone()])?;
    let kept: Vec<&Value> = arr
        .as_array()?
        .iter()
        .filter(|e| e.get("name").and_then(Value::as_str) != Some("CLAUDE_CONFIG_DIR"))
        .collect();
    if kept.len() == arr.as_array()?.len() {
        return None;
    }
    let new_value = if kept.is_empty() {
        "[]".to_string()
    } else {
        let items: Vec<String> = kept.iter().map(|v| format!("    {v}")).collect();
        format!("[\n{}\n  ]", items.join(",\n"))
    };
    Some(format!("{}{}{}", &text[..range.start], new_value, &text[range.end..]))
}

/// Byte range of the value of top-level `key` in a JSON-with-comments document.
fn find_value(text: &str, key: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    let needle = format!("\"{key}\"");
    let mut i = 0;
    let mut depth = 0i32;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let end = skip_string(b, i)?;
                if depth == 1 && text[i..end] == needle {
                    let mut j = skip_ws(b, end);
                    if b.get(j) != Some(&b':') {
                        i = end;
                        continue;
                    }
                    j = skip_ws(b, j + 1);
                    let vend = skip_value(b, j)?;
                    return Some(j..vend);
                }
                i = end;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => i = text[i..].find('\n').map_or(b.len(), |n| i + n),
            b'/' if b.get(i + 1) == Some(&b'*') => i = text[i + 2..].find("*/").map_or(b.len(), |n| i + 2 + n + 2),
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn skip_string(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else {
            break;
        }
    }
    i
}

/// End of the JSON value starting at `start` (brackets matched, strings/comments skipped).
fn skip_value(b: &[u8], start: usize) -> Option<usize> {
    match b.get(start)? {
        b'"' => skip_string(b, start),
        b'[' | b'{' => {
            let mut depth = 0i32;
            let mut i = start;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = skip_string(b, i)?;
                        continue;
                    }
                    b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => {
                        i = skip_ws(b, i);
                        continue;
                    }
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            None
        }
        _ => {
            let mut i = start;
            while i < b.len() && !matches!(b[i], b',' | b'}' | b']' | b'\n') {
                i += 1;
            }
            Some(i)
        }
    }
}

/// Parse a JSONC fragment: drop comments and trailing commas, then parse as JSON.
fn parse_lenient(s: &str) -> Option<Value> {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let end = skip_string(b, i)?;
                out.push_str(&s[i..end]);
                i = end;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => i = skip_ws(b, i),
            b',' => {
                let j = skip_ws(b, i + 1);
                if !matches!(b.get(j), Some(b']') | Some(b'}')) {
                    out.push(',');
                }
                i += 1;
            }
            c => {
                out.push(c as char);
                i += 1;
            }
        }
    }
    serde_json::from_str(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = r#"{
  "[typescript]": {
    "editor.defaultFormatter": "x", // keep this comment
  },
  "claudeCode.focusView": true,
  "claudeCode.environmentVariables": [
    { "name": "CLAUDE_CONFIG_DIR", "value": "C:\\Users\\me\\.claude-acc-work" }
  ],
  "after": [1, 2,],
}"#;

    #[test]
    fn finds_pinned_folder_in_jsonc() {
        assert_eq!(pinned_dirs(SETTINGS).unwrap(), vec![r"C:\Users\me\.claude-acc-work".to_string()]);
    }

    #[test]
    fn unpin_changes_only_that_value() {
        let out = unpin(SETTINGS).unwrap();
        assert!(out.contains(r#""claudeCode.environmentVariables": [],"#));
        assert!(out.contains("// keep this comment"));
        assert!(out.contains(r#""after": [1, 2,],"#));
        assert!(pinned_dirs(&out).unwrap().is_empty());
        assert!(unpin(&out).is_none());
    }

    #[test]
    fn unpin_keeps_other_variables() {
        let s = r#"{ "claudeCode.environmentVariables": [ {"name":"A","value":"1"}, {"name":"CLAUDE_CONFIG_DIR","value":"x"} ] }"#;
        let out = unpin(s).unwrap();
        assert!(out.contains(r#"{"name":"A","value":"1"}"#));
        assert!(!out.contains("CLAUDE_CONFIG_DIR"));
    }

    #[test]
    fn nested_key_with_same_name_is_ignored() {
        let s = r#"{ "x": { "claudeCode.environmentVariables": [ {"name":"CLAUDE_CONFIG_DIR","value":"x"} ] } }"#;
        assert!(pinned_dirs(s).is_none());
    }
}
