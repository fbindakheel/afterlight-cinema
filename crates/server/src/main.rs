//! Standalone coordination server for an always-on machine. The desktop app embeds the same library.
use std::path::PathBuf;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let dir = PathBuf::from(std::env::var("AFTERLIGHT_DATA").unwrap_or_else(|_| "afterlight-data".into()));
    let addr = std::env::var("AFTERLIGHT_LISTEN").unwrap_or_else(|_| "127.0.0.1:47800".into());
    let s = afterlight_server::start(Some(&dir), addr.parse()?).await?;
    // Comma-separated addresses friends can use, for example a private-network one. Optional.
    let list = std::env::var("AFTERLIGHT_ADDRS").unwrap_or_default();
    s.set_addrs(list.split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect());
    println!("Listening on {}\nCertificate fingerprint: {}", s.addr, s.fingerprint);
    println!("First-run setup code (needed for the first account only): {}", s.setup_code);
    tokio::signal::ctrl_c().await?;
    s.stop();
    Ok(())
}
