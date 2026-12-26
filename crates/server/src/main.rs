//! Standalone coordination server for an always-on machine. The desktop app embeds the same library.
//! It takes no arguments and asks nothing: `HOSTING_GUIDE.md` lists the environment variables.
use afterlight_protocol::{InviteLink, is_address};
use afterlight_server::Running;
use anyhow::{Context, Result, bail};
use std::{
    io::{IsTerminal, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

const PORT: u16 = 47800;
/// `println!` ends the program when nobody reads its output any more, and then nothing would be saved.
macro_rules! say { ($($x:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($x)*); }} }

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Afterlight Cinema server can't start: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    // Asked for first, so that a stop that comes early is a clean one too.
    let stop = stop_asked()?;
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let at = address(&set("AFTERLIGHT_LISTEN").unwrap_or_else(|| format!("127.0.0.1:{PORT}")))?;
    let dir = PathBuf::from(set("AFTERLIGHT_DATA").unwrap_or_else(|| "afterlight-data".into()));
    let given = given_addresses(&set("AFTERLIGHT_ADDRS").unwrap_or_default());
    free(at)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("the data folder {} can't be created", dir.display()))?;
    let _alone = only_one(&dir)?;
    let s = afterlight_server::start(Some(&dir), at).await.map_err(|e| match e.downcast_ref::<std::io::Error>() {
        Some(io) if io.kind() == std::io::ErrorKind::AddrInUse => in_use(at),
        Some(io) if io.kind() == std::io::ErrorKind::AddrNotAvailable => {
            anyhow::anyhow!("this computer doesn't have the address {}. Check AFTERLIGHT_LISTEN.", at.ip())
        }
        _ => e.context(format!("starting on {at} with the data in {}", dir.display())),
    })?;
    let addrs = move || if given.is_empty() { own_addresses(at) } else { given.clone() };
    s.set_addrs(addrs());
    say!("Listening on {}\nCertificate fingerprint: {}", s.addr, s.fingerprint);
    if s.unclaimed() {
        first_steps(&s);
    }
    let _ = std::io::stdout().flush();

    tokio::pin!(stop);
    loop {
        tokio::select! {
            () = &mut stop => break,
            // Tailscale and other networks may come up later than this server.
            () = tokio::time::sleep(Duration::from_secs(30)) => s.set_addrs(addrs()),
        }
    }
    say!("Stopping");
    s.stop();
    s.gone().await;
    s.save()?;
    say!("Stopped. Everything is saved.");
    Ok(())
}

/// Only while nobody has an account: whoever has this code becomes the owner.
fn first_steps(s: &Running) {
    say!("First-run setup code (needed for the first account only): {}", s.setup_code);
    let mut h = vec![];
    if s.addr.ip().is_unspecified() || s.addr.ip().is_loopback() {
        h.push(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), s.addr.port()).to_string());
    }
    h.extend(s.app.addrs.lock().iter().cloned());
    h.dedup();
    let link = InviteLink { h, f: s.fingerprint.clone(), c: s.setup_code.clone() }.encode();
    say!("To become the owner, paste this under \"Join a friend\" in Afterlight Cinema. Don't share it: {link}");
}

fn address(text: &str) -> Result<SocketAddr> {
    let t = text.trim();
    if let Ok(a) = t.parse::<SocketAddr>() {
        return Ok(a);
    }
    if let Ok(ip) = t.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, PORT));
    }
    bail!("AFTERLIGHT_LISTEN is \"{t}\", which isn't an address and port. Use for example 127.0.0.1:{PORT} or 0.0.0.0:{PORT}.")
}
fn given_addresses(list: &str) -> Vec<String> {
    let mut l = vec![];
    for a in list.split(',').map(str::trim).filter(|a| !a.is_empty()) {
        if is_address(a) {
            l.push(a.to_string())
        } else {
            tracing::warn!("AFTERLIGHT_ADDRS: \"{a}\" isn't an address and port, so it isn't used")
        }
    }
    l
}
/// Where others can reach a server that listens on `at`: the private networks this computer is in, Tailscale first.
/// Public addresses are left for the owner to name.
fn own_addresses(at: SocketAddr) -> Vec<String> {
    if !at.ip().is_unspecified() {
        return vec![at.to_string()];
    }
    let mut l: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| (at.is_ipv6() || ip.is_ipv4()) && rank(*ip).is_some())
        .collect();
    l.sort_by_key(|ip| (rank(*ip), *ip));
    l.dedup();
    l.into_iter().map(|ip| SocketAddr::new(ip, at.port()).to_string()).collect()
}
fn rank(ip: IpAddr) -> Option<u8> {
    match ip {
        IpAddr::V4(a) if u32::from(a) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22 => Some(0),
        IpAddr::V4(a) if a.is_private() => Some(2),
        IpAddr::V6(a) if a.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0] => Some(1),
        _ => None,
    }
}

fn in_use(at: SocketAddr) -> anyhow::Error {
    anyhow::anyhow!(
        "port {} is already in use by another program. Stop that program, or choose another port in AFTERLIGHT_LISTEN.",
        at.port()
    )
}
/// Windows lets a second program listen on one address of a port that another one has on all of them. Then friends
/// would reach either, so whoever answers there already counts as having it.
fn free(at: SocketAddr) -> Result<()> {
    let ip = match at.ip() {
        IpAddr::V4(a) if a.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(a) if a.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let answers =
        at.port() != 0 && TcpStream::connect_timeout(&SocketAddr::new(ip, at.port()), Duration::from_millis(500)).is_ok();
    if answers { Err(in_use(at)) } else { Ok(()) }
}
/// Two servers on the same data would undo each other's work. The lock ends with the program, however it ends.
fn only_one(dir: &Path) -> Result<std::fs::File> {
    let p = dir.join("running.lock");
    let f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&p)
        .with_context(|| format!("the data folder {} can't be written to", dir.display()))?;
    match f.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!("another Afterlight Cinema server is already using the data folder {}.", dir.display())
        }
        // Some network drives know no locks. The port still keeps most mistakes away.
        Err(e) => tracing::warn!("the data folder can't be locked: {e}"),
        Ok(()) => {}
    }
    Ok(f)
}

/// Resolves when the person, the system or the program that started this one asks it to stop.
#[cfg(unix)]
fn stop_asked() -> Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut int, mut term) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
    Ok(async move {
        tokio::select! { _ = int.recv() => {}, _ = term.recv() => {} }
    })
}
#[cfg(windows)]
fn stop_asked() -> Result<impl Future<Output = ()>> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_shutdown};
    let (mut c, mut brk, mut close, mut off) = (ctrl_c()?, ctrl_break()?, ctrl_close()?, ctrl_shutdown()?);
    Ok(async move {
        tokio::select! { _ = c.recv() => {}, _ = brk.recv() => {}, _ = close.recv() => {}, _ = off.recv() => {} }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_to_listen_on() {
        for (t, want) in [
            ("127.0.0.1:47800", "127.0.0.1:47800"),
            (" 0.0.0.0:9000 ", "0.0.0.0:9000"),
            ("100.64.1.2", "100.64.1.2:47800"),
            ("[::]:47800", "[::]:47800"),
            ("::1", "[::1]:47800"),
        ] {
            assert_eq!(address(t).unwrap().to_string(), want);
        }
        for t in ["localhost:47800", "47800", "1.2.3.4:99999", "x"] {
            assert!(address(t).unwrap_err().to_string().contains("AFTERLIGHT_LISTEN"), "{t}");
        }
    }
    #[test]
    fn addresses_others_are_told() {
        assert_eq!(
            given_addresses("100.64.0.1:47800, ,pc.tail.ts.net:47800,nonsense"),
            ["100.64.0.1:47800", "pc.tail.ts.net:47800"]
        );
        assert_eq!(own_addresses("127.0.0.1:47800".parse().unwrap()), ["127.0.0.1:47800"]);
        let r = |s: &str| rank(s.parse().unwrap());
        assert!(r("100.101.1.1") < r("fd7a:115c:a1e0::1") && r("fd7a:115c:a1e0::1") < r("192.168.1.5"));
        for no in ["8.8.8.8", "127.0.0.1", "169.254.1.1", "2a01::1", "fe80::1", "100.128.0.1"] {
            assert_eq!(r(no), None, "{no}");
        }
    }
    #[test]
    fn a_port_or_folder_someone_has() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let e = free(l.local_addr().unwrap()).unwrap_err().to_string();
        assert!(e.contains("already in use"), "{e}");
        let d = tempfile::tempdir().unwrap();
        let one = only_one(d.path()).unwrap();
        assert!(only_one(d.path()).unwrap_err().to_string().contains("already using"));
        drop(one);
        assert!(only_one(d.path()).is_ok());
    }
}
