// Signed test caller used only by scripts/test-mac-keychain.sh.
#[cfg(target_os = "macos")]
fn main() {
    use rota_core::mac_vault::MacVault;
    use rota_core::vault::Vault;

    let vault = MacVault {
        helper: std::env::current_exe().unwrap().with_file_name("rota-keychain"),
        certificate: option_env!("ROTA_KEYCHAIN_CERT").unwrap_or_default(),
    };
    let id = std::env::args().nth(1).unwrap();
    assert!(id.starts_with("test-"));
    if std::env::args().nth(2).as_deref() == Some("reject") {
        assert!(vault.get(&id).is_err());
        return;
    }
    let long = "Rota fixture 🔐".repeat(200);
    match option_env!("ROTA_TEST_BUILD") {
        Some("first") => {
            assert_eq!(vault.get(&id).unwrap(), None);
            for _ in 0..10 {
                // Saving a manifest stores it as one piece. Replacing that piece makes an old split login.
                vault.set(&id, "rota-pieces:1").unwrap();
                vault.set(&format!("{id}#0"), "old").unwrap();
                std::thread::scope(|s| {
                    s.spawn(|| vault.get(&id).unwrap());
                    s.spawn(|| {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        vault.set(&id, "renewed").unwrap()
                    });
                });
                assert_eq!(vault.get(&id).unwrap().as_deref(), Some("renewed"));
            }
            vault.set(&id, &long).unwrap();
        }
        Some("second") => {
            assert_eq!(vault.get(&id).unwrap(), Some(long));
            vault.set(&id, "short").unwrap();
            assert_eq!(vault.get(&id).unwrap().as_deref(), Some("short"));
            vault.delete(&id).unwrap();
            assert_eq!(vault.get(&id).unwrap(), None);
        }
        _ => panic!("Run scripts/test-mac-keychain.sh"),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
