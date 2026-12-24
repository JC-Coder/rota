//! One secure slot per account for its saved login: Windows Credential Manager,
//! macOS Keychain, or the Secret Service on Linux.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::error::{Error, Result};

pub trait Vault: Send + Sync {
    fn get(&self, account_id: &str) -> Result<Option<String>>;
    fn set(&self, account_id: &str, secret: &str) -> Result<()>;
    fn delete(&self, account_id: &str) -> Result<()>;
}

/// Reading an old macOS login also rewrites it, so one account's reads and saves take turns.
/// Otherwise that rewrite could put an expired login over one renewed in the meantime.
pub(crate) fn in_turn<T>(account_id: &str, f: impl FnOnce() -> T) -> T {
    static LOCKS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = LazyLock::new(Default::default);
    let lock = LOCKS.lock().unwrap_or_else(PoisonError::into_inner).entry(account_id.into()).or_default().clone();
    let _turn = lock.lock().unwrap_or_else(PoisonError::into_inner);
    f()
}

trait Items: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<String>>;
    fn write(&self, name: &str, value: &str) -> Result<()>;
    fn remove(&self, name: &str) -> Result<()>;
}

struct Keyring {
    service: String,
}

impl Keyring {
    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, name).map_err(vault_err)
    }
}

impl Items for Keyring {
    fn read(&self, name: &str) -> Result<Option<String>> {
        match self.entry(name)?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(vault_err(e)),
        }
    }

    fn write(&self, name: &str, value: &str) -> Result<()> {
        self.entry(name)?.set_password(value).map_err(vault_err)
    }

    fn remove(&self, name: &str) -> Result<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(vault_err(e)),
        }
    }
}

pub struct KeyringVault {
    items: Box<dyn Items>,
}

/// Windows Credential Manager holds at most 2560 bytes of UTF-16 per item, and a Grok
/// Build login is longer. Windows and Linux use numbered pieces with a count in the
/// main item. macOS still reads that format to consolidate older saved logins.
const MAX_ITEM_CHARS: usize = 1000;
const PIECES: &str = "rota-pieces:";

fn main_item(account_id: &str) -> String {
    format!("account:{account_id}")
}

fn piece(account_id: &str, i: usize) -> String {
    format!("account:{account_id}#{i}")
}

impl KeyringVault {
    pub fn new(service: impl Into<String>) -> Self {
        Self { items: Box::new(Keyring { service: service.into() }) }
    }

    fn piece_count(&self, account_id: &str) -> Result<usize> {
        Ok(self.items.read(&main_item(account_id))?.as_deref().and_then(piece_count).unwrap_or(0))
    }

    /// Last piece first, so whatever a failure leaves behind still starts at `from` and
    /// `delete` can find it without a count.
    fn remove_pieces(&self, account_id: &str, from: usize, to: usize) -> Result<()> {
        for i in (from..to).rev() {
            self.items.remove(&piece(account_id, i))?;
        }
        Ok(())
    }

    fn load(&self, account_id: &str) -> Result<Option<String>> {
        let Some(main) = self.items.read(&main_item(account_id))? else { return Ok(None) };
        let Some(n) = piece_count(&main) else { return Ok(Some(main)) };
        let mut out = String::new();
        for i in 0..n {
            let part = self
                .items
                .read(&piece(account_id, i))?
                .ok_or_else(|| Error::Vault(format!("saved login piece {i} of {n} is missing")))?;
            out.push_str(&part);
        }
        // Only migrate after every piece was read. A denied or missing item leaves the manifest intact.
        #[cfg(target_os = "macos")]
        if !out.starts_with(PIECES) {
            self.save(account_id, &out)?;
        }
        Ok(Some(out))
    }

    fn save(&self, account_id: &str, secret: &str) -> Result<()> {
        let old = self.piece_count(account_id)?;
        let main = main_item(account_id);
        // macOS prompts per item. Keep the entire login in the existing account slot.
        if (cfg!(target_os = "macos") || secret.chars().count() <= MAX_ITEM_CHARS) && !secret.starts_with(PIECES) {
            self.items.write(&main, secret)?;
            if cfg!(target_os = "macos") && old > 0 && self.items.read(&main)?.as_deref() != Some(secret) {
                return Err(Error::Vault("Could not verify the saved login. Its pieces were kept.".into()));
            }
            // The login is saved. `delete` clears any piece that couldn't be removed here.
            let _ = self.remove_pieces(account_id, 0, old);
            return Ok(());
        }
        let parts = split(secret);
        for (i, part) in parts.iter().enumerate() {
            self.items.write(&piece(account_id, i), part)?;
        }
        // The pieces are all in place before the main item points at them.
        self.items.write(&main, &format!("{PIECES}{}", parts.len()))?;
        self.remove_pieces(account_id, parts.len(), old)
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
        in_turn(account_id, || self.load(account_id))
    }

    fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        in_turn(account_id, || self.save(account_id, secret))
    }

    fn delete(&self, account_id: &str) -> Result<()> {
        in_turn(account_id, || {
            let mut pieces = self.piece_count(account_id)?;
            // An earlier cleanup may have failed after the count was replaced.
            while self.items.read(&piece(account_id, pieces))?.is_some() {
                pieces += 1;
            }
            // The main item goes last, so a failed removal can be retried.
            self.remove_pieces(account_id, 0, pieces)?;
            self.items.remove(&main_item(account_id))
        })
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
        let long = "🔐login".repeat(1000);
        v.set(&id, &long).unwrap();
        assert_eq!(v.items.read(&main_item(&id)).unwrap().as_deref(), Some(long.as_str()));
        assert_eq!(v.items.read(&piece(&id, 0)).unwrap(), None);
        assert_eq!(v.get(&id).unwrap().as_deref(), Some(long.as_str()));
        v.set(&id, "short").unwrap();
        assert_eq!(v.get(&id).unwrap().as_deref(), Some("short"));
        assert_eq!(v.items.read(&piece(&id, 0)).unwrap(), None);
        v.delete(&id).unwrap();
        assert_eq!(v.get(&id).unwrap(), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_consolidates_split_logins_on_read_or_replacement() {
        let v = KeyringVault::new("RotaTest-vault-pieces");
        for replace in [false, true] {
            let id = uuid::Uuid::new_v4().to_string();
            let main = main_item(&id);
            let old = "ab🔐".repeat(900);
            let parts = split(&old);
            for (i, part) in parts.iter().enumerate() {
                v.items.write(&piece(&id, i), part).unwrap();
            }
            v.items.write(&main, &format!("{PIECES}{}", parts.len())).unwrap();

            let expected = if replace {
                let new = "updated".repeat(800);
                v.set(&id, &new).unwrap();
                new
            } else {
                assert_eq!(v.get(&id).unwrap(), Some(old.clone()));
                old
            };
            assert_eq!(v.items.read(&main).unwrap(), Some(expected.clone()));
            for i in 0..parts.len() {
                assert_eq!(v.items.read(&piece(&id, i)).unwrap(), None);
            }
            assert_eq!(v.get(&id).unwrap(), Some(expected));
            v.delete(&id).unwrap();
        }
    }

    #[derive(Clone, Default)]
    struct FakeItems {
        items: Arc<Mutex<HashMap<String, String>>>,
        stuck: Arc<Mutex<Option<String>>>,
    }

    impl FakeItems {
        fn vault(&self) -> KeyringVault {
            KeyringVault { items: Box::new(self.clone()) }
        }

        fn split_login(&self, id: &str, parts: &[&str]) {
            let mut items = self.items.lock().unwrap();
            for (i, part) in parts.iter().enumerate() {
                items.insert(piece(id, i), part.to_string());
            }
            items.insert(main_item(id), format!("{PIECES}{}", parts.len()));
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = self.items.lock().unwrap().keys().cloned().collect();
            names.sort();
            names
        }
    }

    impl Items for FakeItems {
        fn read(&self, name: &str) -> Result<Option<String>> {
            Ok(self.items.lock().unwrap().get(name).cloned())
        }
        fn write(&self, name: &str, value: &str) -> Result<()> {
            self.items.lock().unwrap().insert(name.into(), value.into());
            Ok(())
        }
        fn remove(&self, name: &str) -> Result<()> {
            if self.stuck.lock().unwrap().as_deref() == Some(name) {
                return Err(Error::Vault("denied".into()));
            }
            self.items.lock().unwrap().remove(name);
            Ok(())
        }
    }

    #[test]
    fn pieces_left_by_a_failed_cleanup_go_when_the_account_is_removed() {
        let fake = FakeItems::default();
        let v = fake.vault();
        fake.split_login("stuck", &["a", "b", "c"]);
        *fake.stuck.lock().unwrap() = Some(piece("stuck", 1));

        v.set("stuck", "new").unwrap();
        assert_eq!(v.get("stuck").unwrap().as_deref(), Some("new"));
        assert_eq!(fake.names(), [main_item("stuck"), piece("stuck", 0), piece("stuck", 1)]);

        assert!(v.delete("stuck").is_err());
        assert_eq!(v.get("stuck").unwrap().as_deref(), Some("new"));
        *fake.stuck.lock().unwrap() = None;
        v.delete("stuck").unwrap();
        assert!(fake.names().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_failed_cleanup_still_returns_the_migrated_login() {
        let fake = FakeItems::default();
        fake.split_login("read", &["old ", "login"]);
        *fake.stuck.lock().unwrap() = Some(piece("read", 1));
        assert_eq!(fake.vault().get("read").unwrap().as_deref(), Some("old login"));
        assert_eq!(fake.items.lock().unwrap()[&main_item("read")], "old login");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn migrating_an_old_login_never_overwrites_a_renewed_one() {
        use std::sync::mpsc;
        use std::time::Duration;

        let fake = FakeItems::default();
        fake.split_login("race", &["old ", "login"]);
        let (reached, at_last_piece) = mpsc::channel();
        let (saved, renewal_saved) = mpsc::channel();
        let renewal_saved = Mutex::new(renewal_saved);
        // Hold the migration after its last read, long enough for an unguarded save to land.
        let reader = {
            let slow = SlowItems { fake: fake.clone(), reached, renewal_saved };
            std::thread::spawn(move || KeyringVault { items: Box::new(slow) }.get("race").unwrap())
        };
        at_last_piece.recv_timeout(Duration::from_secs(5)).unwrap();
        fake.vault().set("race", "renewed").unwrap();
        let _ = saved.send(());
        assert_eq!(reader.join().unwrap().as_deref(), Some("old login"));
        assert_eq!(fake.vault().get("race").unwrap().as_deref(), Some("renewed"));
        assert_eq!(fake.names(), [main_item("race")]);
    }

    #[cfg(target_os = "macos")]
    struct SlowItems {
        fake: FakeItems,
        reached: std::sync::mpsc::Sender<()>,
        renewal_saved: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    #[cfg(target_os = "macos")]
    impl Items for SlowItems {
        fn read(&self, name: &str) -> Result<Option<String>> {
            let value = self.fake.read(name);
            if name == piece("race", 1) {
                self.reached.send(()).unwrap();
                let _ = self.renewal_saved.lock().unwrap().recv_timeout(std::time::Duration::from_millis(200));
            }
            value
        }
        fn write(&self, name: &str, value: &str) -> Result<()> {
            self.fake.write(name, value)
        }
        fn remove(&self, name: &str) -> Result<()> {
            self.fake.remove(name)
        }
    }
}
