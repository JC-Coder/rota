//! One secure slot per account for its saved login: Windows Credential Manager,
//! macOS Keychain, or the Secret Service on Linux.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::error::{Error, Result};

pub trait Vault: Send + Sync {
    fn get(&self, account_id: &str) -> Result<Option<String>>;
    fn set(&self, account_id: &str, secret: &str) -> Result<()>;
    fn delete(&self, account_id: &str) -> Result<()>;
}

pub struct KeyringVault {
    service: String,
}

/// Windows Credential Manager holds at most 2560 bytes of UTF-16 per item, and a Grok
/// Build login is longer. Longer secrets go in numbered pieces, and the main item holds
/// [`PIECES`] plus the count.
const MAX_ITEM_CHARS: usize = 1000;
const PIECES: &str = "rota-pieces:";

impl KeyringVault {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }

    fn entry(&self, account_id: &str) -> Result<keyring::Entry> {
        self.named(&format!("account:{account_id}"))
    }

    fn piece(&self, account_id: &str, i: usize) -> Result<keyring::Entry> {
        self.named(&format!("account:{account_id}#{i}"))
    }

    fn named(&self, user: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, user).map_err(vault_err)
    }

    fn read(entry: &keyring::Entry) -> Result<Option<String>> {
        match entry.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(vault_err(e)),
        }
    }

    fn set_one(entry: &keyring::Entry, value: &str) -> Result<()> {
        entry.set_password(value).map_err(vault_err)
    }

    fn remove(entry: &keyring::Entry) -> Result<()> {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(vault_err(e)),
        }
    }

    fn piece_count(&self, account_id: &str) -> Result<usize> {
        Ok(Self::read(&self.entry(account_id)?)?.as_deref().and_then(piece_count).unwrap_or(0))
    }

    fn remove_pieces(&self, account_id: &str, from: usize, to: usize) -> Result<()> {
        for i in from..to {
            Self::remove(&self.piece(account_id, i)?)?;
        }
        Ok(())
    }
}

fn vault_err(e: keyring::Error) -> Error {
    #[cfg(target_os = "linux")]
    if matches!(e, keyring::Error::PlatformFailure(_) | keyring::Error::NoStorageAccess(_)) {
        return Error::Vault(format!(
            "{e} (make sure a Secret Service keyring like GNOME Keyring or KWallet is running and unlocked)"
        ));
    }
    Error::Vault(e.to_string())
}

fn piece_count(main: &str) -> Option<usize> {
    main.strip_prefix(PIECES)?.parse().ok()
}

fn split(secret: &str) -> Vec<String> {
    let chars: Vec<char> = secret.chars().collect();
    chars.chunks(MAX_ITEM_CHARS).map(|c| c.iter().collect()).collect()
}

impl Vault for KeyringVault {
    fn get(&self, account_id: &str) -> Result<Option<String>> {
        let Some(main) = Self::read(&self.entry(account_id)?)? else { return Ok(None) };
        let Some(n) = piece_count(&main) else { return Ok(Some(main)) };
        let mut out = String::new();
        for i in 0..n {
            let part = Self::read(&self.piece(account_id, i)?)?
                .ok_or_else(|| Error::Vault(format!("saved login piece {i} of {n} is missing")))?;
            out.push_str(&part);
        }
        Ok(Some(out))
    }

    fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        let old = self.piece_count(account_id)?;
        if secret.chars().count() <= MAX_ITEM_CHARS && !secret.starts_with(PIECES) {
            Self::set_one(&self.entry(account_id)?, secret)?;
            return self.remove_pieces(account_id, 0, old);
        }
        let parts = split(secret);
        for (i, part) in parts.iter().enumerate() {
            Self::set_one(&self.piece(account_id, i)?, part)?;
        }
        // The pieces are all in place before the main item points at them.
        Self::set_one(&self.entry(account_id)?, &format!("{PIECES}{}", parts.len()))?;
        self.remove_pieces(account_id, parts.len(), old)
    }

    fn delete(&self, account_id: &str) -> Result<()> {
        let old = self.piece_count(account_id)?;
        Self::remove(&self.entry(account_id)?)?;
        self.remove_pieces(account_id, 0, old)
    }
}


/// In-memory vault for tests.
#[derive(Default)]
pub struct MemoryVault(Mutex<HashMap<String, String>>);

impl Vault for MemoryVault {
    fn get(&self, id: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, secret: &str) -> Result<()> {
        self.0.lock().unwrap().insert(id.into(), secret.into());
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_secrets_split_into_pieces_that_join_back() {
        let secret: String = (0..2500).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        let parts = split(&secret);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_ITEM_CHARS));
        assert_eq!(parts.concat(), secret);
        assert_eq!(piece_count("rota-pieces:3"), Some(3));
        assert_eq!(piece_count("{\"key\":1}"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_round_trip_of_a_long_then_short_secret() {
        let v = KeyringVault::new("RotaTest-vault-pieces");
        let id = format!("t-{}", uuid::Uuid::new_v4());
        let long: String = "x".repeat(2600);
        v.set(&id, &long).unwrap();
        assert_eq!(v.get(&id).unwrap().as_deref(), Some(long.as_str()));
        v.set(&id, "short").unwrap();
        assert_eq!(v.get(&id).unwrap().as_deref(), Some("short"));
        assert_eq!(KeyringVault::read(&v.piece(&id, 0).unwrap()).unwrap(), None);
        v.delete(&id).unwrap();
        assert_eq!(v.get(&id).unwrap(), None);
    }
}
