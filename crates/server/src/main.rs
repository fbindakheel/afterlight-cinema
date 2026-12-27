//! Standalone coordination server for an always-on machine. The desktop app embeds the same library.
//! It takes no arguments and asks nothing: `HOSTING_GUIDE.md` lists the environment variables.
use afterlight_protocol::{InviteLink, is_address};
use afterlight_server::{
    Options, Running, admin,
    gate::{Net, everyone},
    private::{self, Listen, PORT},
};
use anyhow::{Context, Result, anyhow, bail};
use std::{
    io::{BufRead, IsTerminal, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
use tokio::sync::mpsc;
use tracing_subscriber::{EnvFilter, Layer, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt};

/// `println!` ends the program when nobody reads its output any more, and then nothing would be saved.
macro_rules! say { ($($x:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($x)*); }} }

#[tokio::main]
async fn main() -> ExitCode {
    // Answers to whoever runs this server have the normal output to themselves.
    let managed = std::env::var_os("AFTERLIGHT_ADMIN").is_some();
    let output = move || -> Box<dyn Write> { if managed { Box::new(std::io::stderr()) } else { Box::new(std::io::stdout()) } };
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(std::io::stdout().is_terminal())
                .with_writer(output)
                .with_filter(filter_fn(|meta| afterlight_protocol::diagnostic_target(meta.target()))),
        )
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "Afterlight Cinema server can't start: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn verbose_logging_drops_dependency_wire_output() {
        use std::io::{Seek, SeekFrom};
        let mut captured = tempfile::tempfile().unwrap();
        let subscriber = tracing_subscriber::registry().with(EnvFilter::new("trace")).with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(captured.try_clone().unwrap())
                .with_filter(filter_fn(|meta| afterlight_protocol::diagnostic_target(meta.target()))),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::trace!(target: "tungstenite::handshake::client", "synthetic-bearer-marker");
            tracing::debug!(target: "afterlight_server::test", "application-diagnostic-marker");
        });
        captured.seek(SeekFrom::Start(0)).unwrap();
        let mut logged = String::new();
        captured.read_to_string(&mut logged).unwrap();
        assert!(logged.contains("application-diagnostic-marker"));
        assert!(!logged.contains("synthetic-bearer-marker"));
    }
}

async fn run() -> Result<()> {
    // Asked for first, so that a stop that comes early is a clean one too.
    let stop = stop_asked()?;
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let listen =
        Listen::parse(&set("AFTERLIGHT_LISTEN").unwrap_or_else(|| format!("127.0.0.1:{PORT}"))).map_err(|e| anyhow!(e))?;
    let dir = PathBuf::from(set("AFTERLIGHT_DATA").unwrap_or_else(|| "afterlight-data".into()));
    let given = given_addresses(&set("AFTERLIGHT_ADDRS").unwrap_or_default());
    let managed = match set("AFTERLIGHT_ADMIN").as_deref() {
        None => false,
        Some("stdio") => true,
        Some(x) => bail!("AFTERLIGHT_ADMIN is \"{x}\". The only thing it can be is \"stdio\"."),
    };
    if let Listen::At(l) = &listen {
        l.iter().try_for_each(|a| free(*a))?;
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("the data folder {} can't be created", dir.display()))?;
    let _alone = only_one(&dir)?;

    let port = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), listen.port());
    let s = match &listen {
        Listen::At(l) => {
            let s = afterlight_server::start(Some(&dir), l[0]).await.map_err(|e| explain(e, l[0], &dir))?;
            let rest: Vec<(SocketAddr, Vec<Net>)> = l[1..].iter().map(|a| (*a, everyone())).collect();
            if let Some((a, e)) = s.listen(&rest).into_iter().next() {
                bail!("listening on {a} doesn't work: {e}");
            }
            s
        }
        Listen::Private { .. } => {
            let o = Options { standalone: true, closed: true, ..Default::default() };
            afterlight_server::start_with(Some(&dir), port, o).await.map_err(|e| explain(e, port, &dir))?
        }
    };
    if let Some(m) = set("AFTERLIGHT_RELAY_MBPS") {
        let m = m.trim().parse().map_err(|_| anyhow!("AFTERLIGHT_RELAY_MBPS is \"{m}\", which isn't a whole number."))?;
        s.app.relay.limit(m);
    }
    let mut net = Network { listen, given, open: vec![], told: false };
    if let Listen::At(l) = &net.listen {
        l.iter().enumerate().for_each(|(i, a)| say!("Listening on {}", if i == 0 { s.addr } else { *a }));
    }
    net.look(&s);
    say!("Certificate fingerprint: {}", s.fingerprint);
    if s.unclaimed() {
        if managed { say!("Nobody owns this server yet. Server Hub shows how to set it up.") } else { first_steps(&s) }
    }
    let _ = std::io::stdout().flush();

    let mut asked = if managed { requests() } else { mpsc::channel(1).1 };
    tokio::pin!(stop);
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            () = &mut stop => break,
            // Tailscale and other networks may come up later than this server, or change.
            _ = tick.tick() => net.look(&s),
            r = asked.recv(), if managed => match r {
                Some(line) => {
                    let s = &s;
                    // Some of it is slow on purpose, such as protecting a password.
                    let a = tokio::task::block_in_place(|| admin::answer(s, &line));
                    if let Some(a) = a {
                        say!("{a}");
                        let _ = std::io::stdout().flush();
                    }
                    if line.contains("\"names\"") {
                        net.look(s);
                    }
                }
                // Whoever runs this server is gone, so nobody could stop it any more.
                None => break,
            },
        }
    }
    say!("Stopping");
    s.stop();
    s.gone().await;
    s.save()?;
    say!("Stopped. Everything is saved.");
    Ok(())
}

/// Reads requests on a thread of its own: standard input can't be waited for in any other way everywhere.
fn requests() -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel(16);
    std::thread::spawn(move || {
        let mut r = std::io::stdin().lock();
        loop {
            let mut l = vec![];
            // Nothing asked here is long, so a line without an end can't fill the memory.
            match (&mut r).take(64 * 1024).read_until(b'\n', &mut l) {
                Ok(n) if n > 0 => {}
                _ => return,
            }
            if tx.blocking_send(String::from_utf8_lossy(&l).trim().to_string()).is_err() {
                return;
            }
        }
    });
    rx
}

/// What is open now, and what friends are told about it.
struct Network {
    listen: Listen,
    given: Vec<String>,
    open: Vec<SocketAddr>,
    told: bool,
}
impl Network {
    fn look(&mut self, s: &Running) {
        let mut l = match &self.listen {
            Listen::At(at) => {
                if self.given.is_empty() {
                    at.iter()
                        .flat_map(|a| {
                            own_addresses(SocketAddr::new(a.ip(), if a.port() == 0 { s.addr.port() } else { a.port() }))
                        })
                        .collect()
                } else {
                    vec![]
                }
            }
            Listen::Private { home, port } => {
                let want: Vec<_> =
                    private::addresses(*home).into_iter().map(|(ip, who)| (SocketAddr::new(ip, *port), who)).collect();
                let bad = s.listen(&want);
                let now: Vec<SocketAddr> = want.iter().map(|w| w.0).filter(|a| !bad.iter().any(|b| b.0 == *a)).collect();
                for a in now.iter().filter(|a| !self.open.contains(a)) {
                    say!("Listening on {a}");
                }
                for a in self.open.iter().filter(|a| !now.contains(a)) {
                    say!("No longer listening on {a}");
                }
                if now.is_empty() && !self.told {
                    match bad.first() {
                        Some((a, e)) => say!("Waiting: {a} can't be opened yet ({e})"),
                        None => {
                            say!("Waiting for Tailscale. This server opens as soon as Tailscale is connected on this computer.")
                        }
                    }
                }
                self.told = now.is_empty();
                self.open.clone_from(&now);
                now.iter().map(ToString::to_string).collect()
            }
        };
        l.extend(self.given.iter().cloned());
        l.extend(s.app.names.lock().iter().cloned());
        let mut seen = std::collections::HashSet::new();
        l.retain(|a: &String| seen.insert(a.clone()));
        s.set_addrs(l);
    }
}

/// Only while nobody has an account, and only without a program that shows it: whoever has this becomes the owner.
fn first_steps(s: &Running) {
    if !std::io::stdout().is_terminal() && std::env::var("AFTERLIGHT_SETUP_STDOUT").as_deref() != Ok("1") {
        say!("Nobody owns this server yet. Run it in a terminal or use Server Hub to set it up.");
        return;
    }
    say!("First-run setup code (needed for the first account only): {}", s.setup_code);
    let mut h = vec![];
    if s.addr.ip().is_unspecified() || s.addr.ip().is_loopback() {
        h.push(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), s.addr.port()).to_string());
    }
    h.extend(s.app.addrs.lock().iter().cloned());
    h.dedup();
    let link = InviteLink { h, f: s.fingerprint.clone(), c: s.setup_code.clone() }.encode();
    say!("To become the owner, paste this under \"Join a friend\" in Afterlight Cinema. Don't share it: {link}");
    say!("It works once and for 30 minutes. Restarting this server makes a new one.");
}

fn given_addresses(list: &str) -> Vec<String> {
    let mut l = vec![];
    for a in list.split(',').map(str::trim).filter(|a| !a.is_empty()) {
        if is_address(a) {
            l.push(a.to_string());
        } else {
            tracing::warn!("an entry in AFTERLIGHT_ADDRS is not an address and port");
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
    let l = private::addresses(true).into_iter().filter(|x| at.is_ipv6() || x.0.is_ipv4());
    l.map(|x| SocketAddr::new(x.0, at.port()).to_string()).collect()
}

fn explain(e: anyhow::Error, at: SocketAddr, dir: &Path) -> anyhow::Error {
    match e.downcast_ref::<std::io::Error>().map(std::io::Error::kind) {
        Some(std::io::ErrorKind::AddrInUse) => in_use(at),
        Some(std::io::ErrorKind::AddrNotAvailable) => {
            anyhow!("this computer doesn't have the address {}. Check AFTERLIGHT_LISTEN.", at.ip())
        }
        _ => e.context(format!("starting on {at} with the data in {}", dir.display())),
    }
}
fn in_use(at: SocketAddr) -> anyhow::Error {
    anyhow!(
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
    // A program can be started with Ctrl+C switched off, and passes that on to everything it starts. Without this, such a
    // server could only be ended the hard way.
    unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0) };
    let (mut c, mut brk, mut close, mut off) = (ctrl_c()?, ctrl_break()?, ctrl_close()?, ctrl_shutdown()?);
    Ok(async move {
        tokio::select! { _ = c.recv() => {}, _ = brk.recv() => {}, _ = close.recv() => {}, _ = off.recv() => {} }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_others_are_told() {
        assert_eq!(
            given_addresses("100.64.0.1:47800, ,pc.tail.ts.net:47800,nonsense"),
            ["100.64.0.1:47800", "pc.tail.ts.net:47800"]
        );
        assert_eq!(own_addresses("127.0.0.1:47800".parse().unwrap()), ["127.0.0.1:47800"]);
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
