//! Checks that every app follows Rota's switches, i.e. uses the default Claude folder.
//!
//! Things that pin an app to one account's folder:
//! - a `CLAUDE_CONFIG_DIR` environment variable
//! - VS Code (and forks) `claudeCode.environmentVariables` setting with `CLAUDE_CONFIG_DIR`
//! - T3 Code provider instances with their own `homePath`
//! - a `CODEX_HOME` environment variable, which sends Codex to another folder

use std::ops::Range;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result, io_err};

const EDITORS: &[&str] = &["Code", "Code - Insiders", "Cursor", "Windsurf", "VSCodium"];
const VSCODE_KEY: &str = "claudeCode.environmentVariables";
const ACCOUNT_DIALOG_VAR: &str = "CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG";
const ACCOUNT_DIALOG_ID: &str = "claude:account-dialog";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub id: String,
    pub app: String,
    pub title: String,
    pub detail: String,
    pub fixable: bool,
    pub ignorable: bool,
}

pub fn check() -> Vec<Issue> {
    let mut out = vec![];
    if let Some(dir) = user_env_var("CLAUDE_CONFIG_DIR") {
        out.push(Issue {
            id: "env".into(),
            app: "System".into(),
            title: "CLAUDE_CONFIG_DIR is set for your user".into(),
            detail: format!(
                "Apps started from your desktop use {dir} instead of the default folder. Remove the CLAUDE_CONFIG_DIR environment variable, then sign out and back in to your computer."
            ),
            fixable: false,
            ignorable: false,
        });
    }
    if let Some(dir) = user_env_var("CODEX_HOME") {
        out.push(Issue {
            id: "env:codex".into(),
            app: "System".into(),
            title: "CODEX_HOME is set for your user".into(),
            detail: format!(
                "Codex uses {dir} instead of ~/.codex, so Rota can't switch its login. Remove the CODEX_HOME environment variable, then sign out and back in to your computer."
            ),
            fixable: false,
            ignorable: false,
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
                ignorable: false,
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
            ignorable: false,
        });
    }
    if let Some(path) = claude_settings_path()
        && path.parent().is_some_and(|d| d.is_dir())
        && !account_dialog_disabled(&path)
    {
        out.push(Issue {
            id: ACCOUNT_DIALOG_ID.into(),
            app: "Claude Code".into(),
            title: "Claude Code stops open conversations after a switch".into(),
            detail: format!(
                "Claude Code won't continue a conversation that started on another account. Fixing adds {ACCOUNT_DIALOG_VAR} to ~/.claude/settings.json (a backup is kept), so conversations carry on after a switch and their earlier messages are sent under the account in use. It applies to sessions started afterwards, so reload VS Code windows."
            ),
            fixable: true,
            ignorable: true,
        });
    }
    out
}

pub fn fix(id: &str) -> Result<()> {
    if id == ACCOUNT_DIALOG_ID {
        return fix_account_dialog();
    }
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

fn claude_settings_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".claude").join("settings.json"))
}

fn account_dialog_disabled(path: &std::path::Path) -> bool {
    let in_file = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v.pointer(&format!("/env/{ACCOUNT_DIALOG_VAR}")).and_then(Value::as_str) == Some("1"));
    in_file || user_env_var(ACCOUNT_DIALOG_VAR).as_deref() == Some("1")
}

fn fix_account_dialog() -> Result<()> {
    let path = claude_settings_path().ok_or(Error::NoHome)?;
    let existing = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_err(&path)(e)),
    };
    let Some(new_text) = disable_account_dialog(existing.as_deref().unwrap_or(""))? else { return Ok(()) };
    if let Some(text) = &existing {
        let backup = path.with_extension("json.rota-backup");
        if !backup.exists() {
            std::fs::write(&backup, text).map_err(io_err(&backup))?;
        }
    }
    crate::live::atomic_write(&path, new_text.as_bytes())
}

/// Set `env.CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG` to "1" in the text of a Claude Code
/// `settings.json`, touching nothing else. `None` means it was already set.
fn disable_account_dialog(text: &str) -> Result<Option<String>> {
    let bad = |source| Error::Json { path: PathBuf::from("settings.json"), source };
    if text.trim().is_empty() {
        return Ok(Some(format!("{{\n  \"env\": {{\n    \"{ACCOUNT_DIALOG_VAR}\": \"1\"\n  }}\n}}\n")));
    }
    let before: Value = serde_json::from_str(text).map_err(bad)?;
    let Some(top) = before.as_object() else {
        return Err(Error::Unsupported("settings.json isn't a JSON object"));
    };
    let member = format!("\"{ACCOUNT_DIALOG_VAR}\": \"1\"");
    let multiline = text.contains('\n');
    let new_text = match find_value(text, "env") {
        Some(env) => {
            let Some(env_obj) = top.get("env").and_then(Value::as_object) else {
                return Err(Error::Unsupported("\"env\" in settings.json isn't an object"));
            };
            if env_obj.get(ACCOUNT_DIALOG_VAR).and_then(Value::as_str) == Some("1") {
                return Ok(None);
            }
            let env_text = &text[env.clone()];
            if let Some(v) = find_value(env_text, ACCOUNT_DIALOG_VAR) {
                format!("{}\"1\"{}", &text[..env.start + v.start], &text[env.start + v.end..])
            } else {
                let close = env.end - 1;
                let head = text[env.start..close].trim_end();
                let key_line = text[..env.start].rfind('\n').map_or(0, |n| n + 1);
                let key_indent: String = text[key_line..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                let empty = head == "{";
                let insert = match (env_text.contains('\n'), empty) {
                    (true, true) => format!("\n{key_indent}  {member}\n{key_indent}"),
                    (true, false) => format!(",\n{key_indent}  {member}\n{key_indent}"),
                    (false, true) => format!(" {member} "),
                    (false, false) => format!(", {member} "),
                };
                format!("{}{}{}{}", &text[..env.start], head, insert, &text[close..])
            }
        }
        None => {
            let close = text.rfind('}').ok_or(Error::Unsupported("settings.json isn't a JSON object"))?;
            let head = text[..close].trim_end();
            let empty = head.ends_with('{');
            let block = |indent: &str| format!("\"env\": {{\n{indent}  {member}\n{indent}}}");
            let insert = match (multiline, empty) {
                (true, true) => format!("\n  {}\n", block("  ")),
                (true, false) => format!(",\n  {}\n", block("  ")),
                (false, true) => format!(" \"env\": {{ {member} }} "),
                (false, false) => format!(", \"env\": {{ {member} }}"),
            };
            format!("{head}{insert}{}", &text[close..])
        }
    };
    let after: Value = serde_json::from_str(&new_text).map_err(bad)?;
    let after_env = after.get("env").and_then(Value::as_object);
    let mut expected_env = top.get("env").and_then(Value::as_object).cloned().unwrap_or_default();
    expected_env.insert(ACCOUNT_DIALOG_VAR.into(), Value::String("1".into()));
    let mut expected = top.clone();
    expected.insert("env".into(), Value::Object(expected_env));
    if after_env.and_then(|e| e.get(ACCOUNT_DIALOG_VAR)).and_then(Value::as_str) != Some("1")
        || after.as_object() != Some(&expected)
    {
        return Err(Error::Unsupported("couldn't edit settings.json safely"));
    }
    Ok(Some(new_text))
}

/// An environment variable as desktop apps see it. On Windows that's the saved user and
/// system variables (this process may have been started from a terminal that set it just
/// for itself). Elsewhere it's this process's environment.
fn user_env_var(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for key in [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"] {
            let out = std::process::Command::new("reg")
                .args(["query", key, "/v", name])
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
        std::env::var(name).ok().filter(|v| !v.is_empty())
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
    if let Some(dir) = user_env_var("CLAUDE_CONFIG_DIR") {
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

    fn dialog(text: &str) -> String {
        disable_account_dialog(text).unwrap().unwrap()
    }

    fn dialog_value(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn dialog_replaces_other_value_only() {
        let s = "{\n  \"model\": \"opus\",\n  \"env\": {\n    \"CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG\": \"0\",\n    \"A\": \"b\"\n  },\n  \"z\": [1,  2]\n}\n";
        let out = dialog(s);
        assert_eq!(out, s.replace("\"0\"", "\"1\""));
    }

    #[test]
    fn dialog_already_set_is_none() {
        let s = r#"{"env":{"CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG":"1"}}"#;
        assert!(disable_account_dialog(s).unwrap().is_none());
    }

    #[test]
    fn dialog_inserts_into_existing_env() {
        let s = "{\n  \"b\": 1,\n  \"env\": {\n    \"A\": \"b\"\n  },\n  \"a\": [1,  2]\n}\n";
        let out = dialog(s);
        assert_eq!(
            out,
            "{\n  \"b\": 1,\n  \"env\": {\n    \"A\": \"b\",\n    \"CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG\": \"1\"\n  },\n  \"a\": [1,  2]\n}\n"
        );
        assert_eq!(dialog_value(&out)["env"]["A"], "b");
    }

    #[test]
    fn dialog_inserts_into_empty_and_inline_env() {
        for s in ["{\"env\": {}}", "{\n  \"env\": {\n  }\n}", "{\"env\":{\"A\":\"b\"}}"] {
            let v = dialog_value(&dialog(s));
            assert_eq!(v["env"]["CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG"], "1");
        }
    }

    #[test]
    fn dialog_adds_env_to_top_level() {
        let s = "{\n  \"model\": \"opus\",\n  \"hooks\": {\"x\": [1,   2]}\n}\n";
        let out = dialog(s);
        assert!(out.starts_with("{\n  \"model\": \"opus\",\n  \"hooks\": {\"x\": [1,   2]},\n  \"env\": {"));
        let v = dialog_value(&out);
        assert_eq!(v["env"]["CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG"], "1");
        assert_eq!(v["model"], "opus");
        assert_eq!(dialog_value(&dialog("{}"))["env"]["CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG"], "1");
        assert_eq!(dialog_value(&dialog(r#"{"a":1}"#))["a"], 1);
    }

    #[test]
    fn dialog_creates_file_content_when_missing() {
        let out = dialog("");
        assert_eq!(dialog_value(&out), serde_json::json!({"env": {"CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG": "1"}}));
    }

    #[test]
    fn dialog_refuses_bad_json_and_non_object_env() {
        assert!(disable_account_dialog("{ // note\n \"a\": 1 }").is_err());
        assert!(disable_account_dialog("not json").is_err());
        assert!(disable_account_dialog("[1]").is_err());
        assert!(disable_account_dialog(r#"{"env": "x"}"#).is_err());
        assert!(disable_account_dialog(r#"{"env": []}"#).is_err());
    }
}
