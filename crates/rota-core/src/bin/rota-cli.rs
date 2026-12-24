//! Small command line for testing the core before the desktop app exists.
//!
//!   rota-cli [--claude-dir DIR] [--data FILE] [--vault NAME] <command>
//!
//! Commands: list | import <config-dir> <name> | add <name> [email] | relink <name>
//!           | switch <name> | usage [name] | sync | setup | remove <name>

use std::path::PathBuf;

use rota_core::api::HttpApi;
use rota_core::codex::api::HttpCodexApi;
use rota_core::codex::live::CodexPaths;
use rota_core::grok::api::HttpGrokApi;
use rota_core::grok::live::GrokPaths;
use rota_core::live::ClaudePaths;
use rota_core::signin;
use rota_core::store::Store;
use rota_core::vault::KeyringVault;
use rota_core::{Error, Rota};

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Error> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let paths = match take("--claude-dir") {
        Some(d) => ClaudePaths::for_config_dir(&PathBuf::from(d)),
        None => ClaudePaths::default_home()?,
    };
    let store = Store::new(match take("--data") {
        Some(p) => PathBuf::from(p),
        None => Store::default_path()?,
    });
    let vault = KeyringVault::new(take("--vault").unwrap_or_else(|| "Rota".into()));
    let rota = Rota::new(
        paths,
        GrokPaths::default_home()?,
        CodexPaths::default_home()?,
        store,
        Box::new(vault),
        HttpApi::new(),
        HttpGrokApi::new(),
        HttpCodexApi::new(),
    );

    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    let find = |key: &str| -> Result<String, Error> { Ok(rota.store().load()?.find(key)?.id.clone()) };

    match arg(0).as_str() {
        "list" | "" => {
            for v in rota.list()? {
                let a = &v.account;
                println!(
                    "{} {:<12} {:<32} {:<14} login good until {}",
                    if v.is_live { "*" } else { " " },
                    a.name,
                    a.email,
                    a.plan.clone().unwrap_or_default(),
                    a.refresh_expires_at.map(fmt_ms).unwrap_or_else(|| "?".into()),
                );
            }
        }
        "import" => {
            let a = rota
                .import_from(&ClaudePaths::for_config_dir(&PathBuf::from(arg(1))), &arg(2), rota.next_color()?)
                .await?;
            println!("imported {} ({})", a.name, a.email);
        }
        "add" => {
            let claude = signin::find_claude().ok_or(Error::ClaudeNotFound)?;
            println!("Opening your browser. Finish signing in there...");
            let s = signin::sign_in(&claude, args.get(2).map(String::as_str)).await?;
            let a = rota.add_from_sign_in(&arg(1), rota.next_color()?, s).await?;
            println!("added {} ({})", a.name, a.email);
        }
        "relink" => {
            let id = find(&arg(1))?;
            let email = rota.store().load()?.get(&id)?.email.clone();
            let claude = signin::find_claude().ok_or(Error::ClaudeNotFound)?;
            println!("Opening your browser. Sign in as {email}...");
            let s = signin::sign_in(&claude, Some(&email)).await?;
            let a = rota.relink_from_sign_in(&id, s).await?;
            println!("re-linked {}", a.name);
        }
        "switch" => {
            let a = rota.switch(&find(&arg(1))?).await?;
            println!("switched to {} ({})", a.name, a.email);
        }
        "usage" => {
            let ids: Vec<String> = if args.len() > 1 {
                vec![find(&arg(1))?]
            } else {
                rota.store().load()?.accounts.iter().map(|a| a.id.clone()).collect()
            };
            for id in ids {
                let name = rota.store().load()?.get(&id)?.name.clone();
                match rota.usage(&id).await {
                    Ok(u) => {
                        let parts: Vec<String> = u
                            .limits
                            .iter()
                            .map(|l| format!("{} {:.0}%", l.kind, l.percent))
                            .collect();
                        println!("{name:<12} {}", parts.join("  "));
                    }
                    Err(e) => println!("{name:<12} unavailable: {e}"),
                }
            }
        }
        "sync" => println!("{:?}", rota.sync_live().await?),
        "setup" => {
            for i in rota_core::setup::check() {
                println!("[{}] {}: {}
    {}", if i.fixable { "fixable" } else { "manual" }, i.app, i.title, i.detail);
            }
        }
        "remove" => {
            rota.remove(&find(&arg(1))?, false).await?;
            println!("removed");
        }
        other => eprintln!("unknown command {other:?}"),
    }
    Ok(())
}

fn fmt_ms(ms: i64) -> String {
    let days = (ms - rota_core::login::now_ms()) as f64 / 86_400_000.0;
    if days < 0.0 { "expired".into() } else { format!("{days:.1} days") }
}
