//! The first look at whoever connects, before anything is read or encrypted for them.
//! Which networks may come in at all is decided here a second time, whatever the listening address was.
use axum_server::accept::Accept;
use futures_util::task::AtomicWaker;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};

/// One network interface's address and how much of it is the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Net {
    pub ip: IpAddr,
    pub bits: u8,
}
impl Net {
    pub fn holds(&self, ip: IpAddr) -> bool {
        let cut = |a: u128, b: u128, of: u32| {
            let drop = of - u32::from(self.bits).min(of);
            drop >= of || a >> drop == b >> drop
        };
        match (self.ip.to_canonical(), ip.to_canonical()) {
            (IpAddr::V4(a), IpAddr::V4(b)) => cut(u32::from(a).into(), u32::from(b).into(), 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => cut(a.into(), b.into(), 128),
            _ => false,
        }
    }
}

/// Every address there is, for a server whose owner chose where it listens.
pub fn everyone() -> Vec<Net> {
    let all = [std::net::Ipv4Addr::UNSPECIFIED.into(), std::net::Ipv6Addr::UNSPECIFIED.into()];
    all.map(|ip| Net { ip, bits: 0 }).to_vec()
}

#[derive(Default)]
struct Inside {
    /// Whom each open door lets in. An address without an entry lets in only this PC itself.
    allowed: HashMap<IpAddr, Vec<Net>>,
    /// For a standalone server, whose owner chose the address and the firewall.
    any: Vec<Net>,
    open: HashMap<IpAddr, usize>,
    total: usize,
    /// Every connection there is: the door it came through, from where, and how to end it.
    inside: HashMap<u64, (IpAddr, IpAddr, Arc<Cut>)>,
    next: u64,
    /// Turned away, by address: how often, when last, and why.
    refused: HashMap<IpAddr, (u64, i64, &'static str)>,
}
impl Inside {
    fn may(&self, at: IpAddr, from: IpAddr) -> bool {
        // This PC itself, on whichever of its addresses.
        from.is_loopback() || from == at || self.allowed.get(&at).unwrap_or(&self.any).iter().any(|n| n.holds(from))
    }
}
/// Ends one connection from outside, also one that became a WebSocket and that the web server no longer knows.
#[derive(Default)]
struct Cut {
    now: AtomicBool,
    reading: AtomicWaker,
    writing: AtomicWaker,
}
impl Cut {
    fn cut(&self) {
        self.now.store(true, Ordering::SeqCst);
        self.reading.wake();
        self.writing.wake();
    }
    fn check(&self, w: &AtomicWaker, c: &Context<'_>) -> io::Result<()> {
        w.register(c.waker());
        if self.now.load(Ordering::SeqCst) { Err(io::ErrorKind::ConnectionAborted.into()) } else { Ok(()) }
    }
}
#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<Inside>>, Arc<Traffic>);
/// Everything that went over its connections since the start, encrypted as it was.
#[derive(Default)]
struct Traffic {
    read: AtomicU64,
    sent: AtomicU64,
}
/// Apps keep a handful of connections open. A household behind one address still fits.
const EACH: usize = 96;
const ALL: usize = 400;

impl Gate {
    /// Replaces who may connect to `at`. `None` closes it to everyone. Whoever is connected and no longer may be is cut
    /// off at once.
    pub fn allow(&self, at: IpAddr, who: Option<Vec<Net>>) {
        let mut g = self.0.lock();
        match who {
            Some(w) => g.allowed.insert(at.to_canonical(), w),
            None => g.allowed.remove(&at.to_canonical()),
        };
        for (at, from, cut) in g.inside.values() {
            if !g.may(*at, *from) {
                cut.cut();
            }
        }
    }
    pub fn allow_any(&self, who: Vec<Net>) {
        self.0.lock().any = who;
    }
    pub fn view(&self) -> Value {
        let g = self.0.lock();
        let mut l: Vec<_> = g.refused.iter().collect();
        l.sort_by_key(|x| -x.1.1);
        json!({"open": g.total, "total": g.refused.values().map(|x| x.0).sum::<u64>(),
            "from": l.iter().take(20).map(|(ip, x)| json!({"addr": ip.to_string(), "times": x.0, "at": x.1, "why": x.2})).collect::<Vec<_>>()})
    }
    /// Bytes received and sent since the start.
    pub fn traffic(&self) -> (u64, u64) {
        (self.1.read.load(Ordering::Relaxed), self.1.sent.load(Ordering::Relaxed))
    }
    pub fn refuse(&self, ip: IpAddr, why: &'static str) {
        let mut g = self.0.lock();
        if g.refused.len() >= 500
            && let Some(old) = g.refused.iter().min_by_key(|x| x.1.1).map(|x| *x.0)
        {
            g.refused.remove(&old);
        }
        let e = g.refused.entry(ip.to_canonical()).or_default();
        *e = (e.0 + 1, afterlight_protocol::now_ms(), why);
    }
    fn enter(&self, at: IpAddr, from: IpAddr) -> Result<Place, &'static str> {
        let (at, from) = (at.to_canonical(), from.to_canonical());
        let mut g = self.0.lock();
        let own = from.is_loopback() || from == at;
        if !g.may(at, from) {
            return Err("network");
        }
        let n = g.open.get(&from).copied().unwrap_or(0);
        if !own && (n >= EACH || g.total >= ALL) {
            return Err("many");
        }
        g.open.insert(from, n + 1);
        g.total += 1;
        g.next += 1;
        let (id, cut) = (g.next, Arc::<Cut>::default());
        g.inside.insert(id, (at, from, cut.clone()));
        Ok(Place { gate: self.clone(), from, id, cut })
    }
}
struct Place {
    gate: Gate,
    from: IpAddr,
    id: u64,
    cut: Arc<Cut>,
}
impl Place {
    fn sent(&self, r: &Poll<io::Result<usize>>) {
        if let Poll::Ready(Ok(n)) = r {
            self.gate.1.sent.fetch_add(*n as u64, Ordering::Relaxed);
        }
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let mut g = self.gate.0.lock();
        g.total -= 1;
        g.inside.remove(&self.id);
        if let Some(n) = g.open.get_mut(&self.from) {
            *n -= 1;
            if *n == 0 {
                g.open.remove(&self.from);
            }
        }
    }
}
/// A connection that gives its place back when it ends.
pub struct Held(TcpStream, Place);
impl AsyncRead for Held {
    fn poll_read(mut self: Pin<&mut Self>, c: &mut Context<'_>, b: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.1.cut.check(&self.1.cut.reading, c)?;
        let had = b.filled().len();
        let r = Pin::new(&mut self.0).poll_read(c, b);
        self.1.gate.1.read.fetch_add((b.filled().len() - had) as u64, Ordering::Relaxed);
        r
    }
}
impl AsyncWrite for Held {
    fn poll_write(mut self: Pin<&mut Self>, c: &mut Context<'_>, b: &[u8]) -> Poll<io::Result<usize>> {
        self.1.cut.check(&self.1.cut.writing, c)?;
        let r = Pin::new(&mut self.0).poll_write(c, b);
        self.1.sent(&r);
        r
    }
    fn poll_write_vectored(mut self: Pin<&mut Self>, c: &mut Context<'_>, b: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        self.1.cut.check(&self.1.cut.writing, c)?;
        let r = Pin::new(&mut self.0).poll_write_vectored(c, b);
        self.1.sent(&r);
        r
    }
    fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }
    fn poll_flush(mut self: Pin<&mut Self>, c: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(c)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, c: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(c)
    }
}
impl<S> Accept<TcpStream, S> for Gate {
    type Stream = Held;
    type Service = S;
    type Future = std::future::Ready<io::Result<(Held, S)>>;
    fn accept(&self, s: TcpStream, service: S) -> Self::Future {
        let r = s.local_addr().and_then(|at| Ok((at, s.peer_addr()?))).and_then(|(at, from): (SocketAddr, SocketAddr)| {
            self.enter(at.ip(), from.ip()).map_err(|why| {
                self.refuse(from.ip(), why);
                io::Error::other(why)
            })
        });
        std::future::ready(r.map(|p| (Held(s, p), service)))
    }
}

/// Everywhere one server listens. Every address is a door of its own that can be opened and closed.
pub struct Doors {
    pub gate: Gate,
    tls: Arc<rustls::ServerConfig>,
    app: axum::Router,
    open: Mutex<HashMap<SocketAddr, Door>>,
    leaving: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}
/// Waits until closed ports are really shut.
pub type Gone = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
type Door = (axum_server::Handle<SocketAddr>, tokio::task::JoinHandle<()>);
impl Doors {
    pub fn new(tls: rustls::ServerConfig, gate: Gate, app: axum::Router) -> Self {
        Doors { gate, tls: Arc::new(tls), app, open: Default::default(), leaving: Default::default() }
    }
    /// The first door, which stays open until everything closes.
    pub fn first(&self, at: SocketAddr) -> io::Result<SocketAddr> {
        let (at, h) = serve(at, self.tls.clone(), self.gate.clone(), self.app.clone())?;
        self.open.lock().insert(at, h);
        Ok(at)
    }
    /// Opens and closes doors until exactly `first` and these are left. Returns the ones that didn't open.
    pub fn set(&self, first: SocketAddr, want: &[(SocketAddr, Vec<Net>)]) -> Vec<(SocketAddr, String)> {
        let (mut open, mut bad) = (self.open.lock(), vec![]);
        let shut: Vec<_> = open.keys().filter(|a| **a != first && !want.iter().any(|w| w.0 == **a)).copied().collect();
        for a in shut {
            self.shut(a, open.remove(&a));
        }
        for (a, who) in want {
            self.gate.allow(a.ip(), Some(who.clone()));
            if open.contains_key(a) {
                continue;
            }
            match serve(*a, self.tls.clone(), self.gate.clone(), self.app.clone()) {
                Ok((_, h)) => {
                    open.insert(*a, h);
                }
                Err(e) => {
                    self.gate.allow(a.ip(), None);
                    bad.push((*a, e.to_string()));
                }
            }
        }
        bad
    }
    pub fn list(&self) -> Vec<SocketAddr> {
        let mut l: Vec<_> = self.open.lock().keys().copied().collect();
        l.sort();
        l
    }
    /// Closes them all, with every connection made through them.
    pub fn close(&self) {
        for (a, d) in self.open.lock().drain() {
            self.shut(a, Some(d));
        }
    }
    fn shut(&self, a: SocketAddr, d: Option<Door>) {
        // From here on nobody is let in; the port itself goes as soon as its task has seen this.
        self.gate.allow(a.ip(), None);
        if let Some((h, t)) = d {
            h.shutdown();
            self.leaving.lock().push(t);
        }
    }
    /// Resolves once the ports closed so far don't answer any more, so that "closed" is true when it is said.
    pub fn gone(&self) -> Gone {
        let l = std::mem::take(&mut *self.leaving.lock());
        Box::pin(async move {
            // It takes a moment at most. Whoever waits is told in any case; the gate is shut already.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), futures_util::future::join_all(l)).await;
        })
    }
}
impl Drop for Doors {
    fn drop(&mut self) {
        self.close()
    }
}

/// Serves `app` on one address behind the gate. Dropping or shutting down the handle closes that address only.
fn serve(at: SocketAddr, tls: Arc<rustls::ServerConfig>, gate: Gate, app: axum::Router) -> io::Result<(SocketAddr, Door)> {
    use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
    let l = listen(at)?;
    let at = l.local_addr()?;
    let h = axum_server::Handle::new();
    let door = RustlsAcceptor::new(RustlsConfig::from_config(tls)).acceptor(gate);
    let mut srv = axum_server::from_tcp(l)?.acceptor(door).handle(h.clone());
    crate::hang_up_on_silence(srv.http_builder());
    let t = tokio::spawn(async move {
        if let Err(e) = srv.serve(app.into_make_service_with_connect_info::<SocketAddr>()).await {
            tracing::error!("stopped listening: {e}");
        }
    });
    Ok((at, (h, t)))
}
/// std sets nothing that lets a second program share the port, on Windows or elsewhere.
fn listen(at: SocketAddr) -> io::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind(at)?;
    l.set_nonblocking(true)?;
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    #[test]
    fn networks() {
        let n = |s: &str, bits| Net { ip: ip(s), bits };
        assert!(n("192.168.1.5", 24).holds(ip("192.168.1.77")) && !n("192.168.1.5", 24).holds(ip("192.168.2.77")));
        assert!(n("192.168.1.5", 24).holds(ip("::ffff:192.168.1.9")), "the same address in its other form");
        assert!(n("100.64.0.0", 10).holds(ip("100.101.2.3")) && !n("100.64.0.0", 10).holds(ip("100.1.2.3")));
        assert!(n("fd7a:115c:a1e0::", 48).holds(ip("fd7a:115c:a1e0::9")) && !n("fd7a:115c:a1e0::", 48).holds(ip("fd7b::9")));
        assert!(n("0.0.0.0", 0).holds(ip("8.8.8.8")) && !n("0.0.0.0", 0).holds(ip("2a01::1")));
        assert!(!n("10.0.0.1", 32).holds(ip("10.0.0.2")));
    }
    #[test]
    fn only_the_networks_named_come_in() {
        let g = Gate::default();
        let at = ip("192.168.1.5");
        assert!(g.enter(at, ip("192.168.1.77")).is_err(), "nothing is open until somebody says so");
        g.allow(at, Some(vec![Net { ip: at, bits: 24 }]));
        let first = g.enter(at, ip("192.168.1.77")).ok().unwrap();
        assert!(g.enter(at, ip("10.8.0.2")).is_err() && g.enter(at, ip("8.8.8.8")).is_err());
        assert!(g.enter(ip("10.0.0.5"), ip("192.168.1.77")).is_err(), "each door has its own list");
        // Closing or narrowing a door ends what came through it, and leaves everyone else alone.
        g.allow(at, Some(vec![Net { ip: ip("0.0.0.0"), bits: 0 }]));
        let far = g.enter(at, ip("8.8.8.8")).ok().unwrap();
        g.allow(at, Some(vec![Net { ip: at, bits: 24 }]));
        let cut = |p: &Place| p.cut.now.load(Ordering::SeqCst);
        assert!(cut(&far) && !cut(&first));
        drop(far);
        assert!(g.enter(at, at).is_ok() && g.enter(ip("127.0.0.1"), ip("127.0.0.1")).is_ok());
        let l: Vec<_> = (1..EACH).map(|_| g.enter(at, ip("192.168.1.77")).ok().unwrap()).collect();
        assert!(g.enter(at, ip("192.168.1.77")).is_err(), "one address can't take every place");
        assert!(g.enter(at, ip("192.168.1.78")).is_ok());
        g.allow(at, None);
        assert!(cut(&first) && l.iter().all(cut));
        drop((l, first));
        assert_eq!(g.view()["open"], 0);
        assert!(g.0.lock().inside.is_empty());
        assert!(g.enter(at, ip("192.168.1.77")).is_err());
    }
}
