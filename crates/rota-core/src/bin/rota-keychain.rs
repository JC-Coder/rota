#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        return std::process::ExitCode::FAILURE;
    };
    let pin = option_env!("ROTA_KEYCHAIN_CERT").unwrap_or_default();
    match rota_core::mac_vault::serve(path.as_ref(), pin) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The Rota Keychain helper requires macOS.");
    std::process::exit(1);
}
