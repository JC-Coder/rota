//! The old folder-per-account setup (`~/.claude-acc-*`). Once Rota holds an account and
//! nothing uses its folder any more, the folder can go to the Trash.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::live::{self, ClaudePaths};
use crate::sessions::{self, Session};
use crate::store::{StoreData, Tool};

pub const PREFIX: &str = ".claude-acc-";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OldFolder {
    pub path: String,
    pub email: Option<String>,
    /// Its account is in Rota (matched by account ID), so its login is kept there.
    pub in_rota: bool,
    /// What still uses the folder.
    pub used_by: Vec<String>,
    pub removable: bool,
}

pub fn list(data: &StoreData, running: &[Session]) -> Vec<OldFolder> {
    let Some(home) = dirs::home_dir() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(&home) else { return vec![] };
    let pinned = crate::setup::pinned_folders();
    let mut out: Vec<OldFolder> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(PREFIX))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| describe(&e.path(), data, &pinned, running))
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn describe(dir: &Path, data: &StoreData, pinned: &[(String, PathBuf)], running: &[Session]) -> OldFolder {
    let acct = live::read_oauth_account(&ClaudePaths::for_config_dir(dir)).ok().flatten();
    let in_rota = acct.as_ref().and_then(crate::uuid_of).is_some_and(|u| data.by_uuid(Tool::Claude, &u).is_some());
    let mut used_by: Vec<String> = pinned
        .iter()
        .filter(|(_, p)| sessions::same_dir(p, dir))
        .map(|(app, _)| app.clone())
        .collect();
    for s in running.iter().filter(|s| s.config_dir.as_deref().is_some_and(|d| sessions::same_dir(d, dir))) {
        used_by.push(format!("a Claude session in {}", s.app));
    }
    used_by.dedup();
    OldFolder {
        path: dir.to_string_lossy().into(),
        email: acct.as_ref().and_then(crate::email_of),
        removable: used_by.is_empty() && (in_rota || acct.is_none()),
        in_rota,
        used_by,
    }
}

/// Move one old folder to the Trash (Recycle Bin on Windows), checking again first that
/// nothing needs it. On a Mac its login also has its own Keychain item, which goes too.
pub fn move_to_trash(path: &str, data: &StoreData, running: &[Session]) -> Result<()> {
    let dir = PathBuf::from(path);
    let home = dirs::home_dir().ok_or(Error::NoHome)?;
    let named_ok = dir.parent() == Some(home.as_path())
        && dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PREFIX));
    if !named_ok || !dir.is_dir() {
        return Err(Error::Unsupported("Rota only cleans up old account folders in your home folder"));
    }
    let f = describe(&dir, data, &crate::setup::pinned_folders(), running);
    if !f.used_by.is_empty() {
        return Err(Error::Message(format!("{} still uses this folder.", f.used_by.join(" and "))));
    }
    if !f.removable {
        return Err(Error::Message("Add this folder's account to Rota first, so its login isn't lost.".into()));
    }
    let ctx = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    let ctx = {
        // Finder's way asks for permission to control Finder; this one doesn't.
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut ctx = ctx;
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx
    };
    ctx.delete(&dir).map_err(|e| Error::Message(format!("Couldn't move {} to the Trash: {e}", dir.display())))?;
    if let live::CredStore::Keychain { .. } = ClaudePaths::for_config_dir(&dir).credentials {
        let _ = live::delete_credentials(&ClaudePaths::for_config_dir(&dir).credentials);
    }
    Ok(())
}
