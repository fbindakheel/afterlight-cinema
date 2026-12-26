//! Choosing how to reach another PC. Every known address is tried at the same time; whoever answers with the
//! right certificate is a candidate. Home network first, then whichever of the rest is really better,
//! by what was measured rather than by its name. A path in use is only given up for a clear gain.
use crate::tools;
use crate::{Engine, address_kind};
use afterlight_protocol::*;
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, atomic::Ordering::SeqCst},
    time::{Duration, Instant},
};

/// loopback | lan | tailscale | virtual | public
pub fn kind_of(addr: &str) -> &'static str {
    let host = addr.rsplit_once(':').map_or(addr, |x| x.0).trim_matches(['[', ']']);
    // Names in a Tailscale network end like this, and only lead somewhere inside it.
    let Ok(ip) = host.parse::<IpAddr>() else { return if host.ends_with(".ts.net") { "tailscale" } else { "public" } };
    match (address_kind(ip), ip.to_canonical()) {
        // Tailscale hands out exactly these two ranges.
        ("virtual", IpAddr::V4(_)) => "tailscale",
        ("virtual", IpAddr::V6(a)) if a.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0] => "tailscale",
        ("none", _) => "lan",
        (k, _) => k,
    }
}
fn tier(kind: &str) -> u8 {
    match kind {
        "loopback" => 0,
        "lan" => 1,
        _ => 2,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub addr: String,
    pub kind: &'static str,
    /// Milliseconds there and back, on a connection that is already open.
    pub rtt: f64,
    /// Which edition of the rules it follows.
    pub wire: u32,
}
/// What was learned about an address before. Kept between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    pub speed: f64,
    pub fails: u32,
    pub at: i64,
}
const FRESH: i64 = 30 * 60_000;

/// Best first. `now` is the path in use, if any.
pub fn rank(mut v: Vec<Answer>, past: &HashMap<String, Past>, now: Option<&str>, at: i64) -> Vec<Answer> {
    let get = |a: &Answer| past.get(&a.addr).filter(|p| at - p.at < FRESH).cloned().unwrap_or_default();
    // In milliseconds, so everything can be weighed against distance. Lower is better.
    let cost = |a: &Answer| {
        let p = get(a);
        let mut c = a.rtt + f64::from(p.fails.min(5)) * 150.0;
        if Some(a.addr.as_str()) == now {
            c = c * 0.7 - 15.0; // changing for a small gain isn't worth the interruption
        }
        if a.kind == "tailscale" {
            c -= 10.0; // as good as any other, and nothing is open to the internet
        }
        c
    };
    v.sort_by(|a, b| {
        let (pa, pb) = (get(a), get(b));
        let faster = |x: f64, y: f64| x > 0.0 && y > 0.0 && x > y * 1.3;
        tier(a.kind).cmp(&tier(b.kind)).then_with(|| match (faster(pa.speed, pb.speed), faster(pb.speed, pa.speed)) {
            (true, _) if pa.fails <= pb.fails => std::cmp::Ordering::Less,
            (_, true) if pb.fails <= pa.fails => std::cmp::Ordering::Greater,
            _ => cost(a).total_cmp(&cost(b)),
        })
    });
    v
}

/// Asks every address at once. Once one has answered, the others get only a moment more, so a dead address
/// never holds anyone up.
pub async fn survey(http: &reqwest::Client, addrs: &[String], path: &str) -> Vec<Answer> {
    let mut all: FuturesUnordered<_> = addrs
        .iter()
        .filter(|a| is_address(a))
        .take(16)
        .map(|a| {
            let (h, a, url) = (http.clone(), a.clone(), format!("https://{a}{path}"));
            async move {
                let ask = || async {
                    // Any reply will do: only the right PC holds the key to the certificate.
                    let r = if path.starts_with("/api") { h.post(&url).json(&json!({})) } else { h.get(&url) };
                    let r = r.timeout(Duration::from_secs(5)).send().await.ok()?;
                    let wire = afterlight_server::wire_of(r.headers());
                    r.bytes().await.ok().map(|_| wire)
                };
                // The first call sets the connection up; only the second one shows the distance.
                ask().await?;
                let t = Instant::now();
                let wire = ask().await?;
                Some(Answer { kind: kind_of(&a), addr: a, rtt: t.elapsed().as_secs_f64() * 1000.0, wire })
            }
        })
        .collect();
    let (mut out, mut until): (Vec<Answer>, _) = (vec![], tokio::time::Instant::now() + Duration::from_secs(8));
    while let Ok(Some(r)) = tokio::time::timeout_at(until, all.next()).await {
        let Some(a) = r else { continue };
        let more = if tier(a.kind) < 2 { 60.0 } else { (a.rtt * 4.0).clamp(300.0, 1200.0) };
        until = until.min(tokio::time::Instant::now() + Duration::from_millis(more as u64));
        out.push(a);
    }
    out
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Tailscale {
    /// missing | stopped | login | connected
    pub state: String,
    pub ips: Vec<String>,
    /// Tailscale itself said so, which counts for more than an address that looks like one of its own.
    #[serde(skip)]
    pub sure: bool,
    #[serde(skip)]
    peers: Vec<(Vec<String>, bool, String)>,
}
/// Reads what `tailscale status --json` says. Unknown or changed output just means knowing less.
pub fn read_tailscale(v: &Value) -> Tailscale {
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
    let state = match v["BackendState"].as_str().unwrap_or("") {
        "Running" => "connected",
        "NeedsLogin" | "NeedsMachineAuth" => "login",
        _ => "stopped",
    };
    let peers = v["Peer"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, p)| {
            let relay = p["PeerRelay"].as_str().filter(|x| !x.is_empty()).or(p["Relay"].as_str()).unwrap_or("");
            (list(&p["TailscaleIPs"]), p["CurAddr"].as_str().is_some_and(|x| !x.is_empty()), relay.to_string())
        })
        .collect();
    Tailscale { state: state.into(), sure: state == "connected", ips: list(&v["Self"]["TailscaleIPs"]), peers }
}
impl Tailscale {
    /// Whether traffic to this address goes straight there. `None` when Tailscale doesn't say.
    pub fn direct(&self, addr: &str) -> Option<bool> {
        let ip = addr.rsplit_once(':').map_or(addr, |x| x.0).trim_matches(['[', ']']);
        let p = self.peers.iter().find(|p| p.0.iter().any(|x| x == ip))?;
        (p.1 || !p.2.is_empty()).then_some(p.1)
    }
}
fn tailscale_exe() -> Option<PathBuf> {
    let mut l: Vec<PathBuf> = std::env::var_os("AFTERLIGHT_TAILSCALE").map(PathBuf::from).into_iter().collect();
    let name = if cfg!(windows) { "tailscale.exe" } else { "tailscale" };
    for k in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = std::env::var_os(k) {
            l.push(PathBuf::from(p).join("Tailscale").join(name));
        }
    }
    if let Some(p) = std::env::var_os("PATH") {
        l.extend(std::env::split_paths(&p).map(|d| d.join(name)));
    }
    l.into_iter().find(|p| p.is_file())
}

impl Engine {
    /// Asks Tailscale itself, at most every few seconds and only when someone wants to know.
    pub async fn tailscale(&self) -> Tailscale {
        let mut g = self.tail.lock().await;
        if let Some((at, t)) = &*g
            && at.elapsed() < Duration::from_secs(8)
        {
            return t.clone();
        }
        let own: Vec<String> =
            crate::local_ips().iter().map(|i| i.to_string()).filter(|i| kind_of(&format!("{i}:1")) == "tailscale").collect();
        let mut t = match tailscale_exe() {
            Some(exe) => {
                let mut c = tools::command(&exe);
                match tools::run(c.args(["status", "--json"]), tools::Trust::Helper, Duration::from_secs(5)).await {
                    Ok(o) => serde_json::from_slice(&o.stdout)
                        .map(|v| read_tailscale(&v))
                        .unwrap_or(Tailscale { state: "stopped".into(), ..Default::default() }),
                    _ => Tailscale { state: "stopped".into(), ..Default::default() },
                }
            }
            None => Tailscale { state: "missing".into(), ..Default::default() },
        };
        // The address itself is proof, whatever the tool said or wherever it is installed.
        if t.state != "connected" && t.state != "login" && !own.is_empty() {
            (t.state, t.ips) = ("connected".into(), own);
        }
        *g = Some((Instant::now(), t.clone()));
        t
    }
    fn past(&self) -> HashMap<String, Past> {
        let mut g = self.path_past.lock();
        g.get_or_insert_with(|| self.store.kv("paths").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()).clone()
    }
    pub fn learn(&self, addr: &str, f: impl FnOnce(&mut Past)) {
        let mut all = self.past();
        let p = all.entry(addr.into()).or_default();
        if now_ms() - p.at > FRESH {
            *p = Past::default();
        }
        f(p);
        p.at = now_ms();
        if all.len() > 100
            && let Some(k) = all.iter().min_by_key(|x| x.1.at).map(|x| x.0.clone())
        {
            all.remove(&k);
        }
        let _ = self.store.put_kv("paths", &serde_json::to_string(&all).unwrap_or_default());
        *self.path_past.lock() = Some(all);
    }
    pub fn path_speed(&self, addr: &str) -> Option<f64> {
        self.past().get(addr).filter(|p| now_ms() - p.at < FRESH && p.speed > 0.0).map(|p| p.speed)
    }
    pub fn ranked(&self, v: Vec<Answer>) -> Vec<Answer> {
        rank(v, &self.past(), None, now_ms())
    }
    pub async fn best(&self, http: &reqwest::Client, addrs: &[String], path: &str, now: Option<&str>) -> Vec<Answer> {
        let mut l = survey(http, addrs, path).await;
        l.retain(|a| a.wire >= OLDEST);
        rank(l, &self.past(), now, now_ms())
    }
    /// Addresses to give to others: the open ones, and nothing about networks this PC is closed to.
    pub fn advertised(&self, port: u16) -> Vec<String> {
        let s = self.store.settings();
        let mut v = vec![];
        let a = s.public_addr.trim();
        if s.public_hosting && !a.is_empty() {
            v.push(match a.parse::<IpAddr>() {
                Ok(ip) => crate::sock(ip, port),
                Err(_) if a.contains(':') => a.into(),
                _ => format!("{a}:{port}"),
            });
        }
        v.extend(self.open.lock().iter().map(|i| crate::sock(*i, port)));
        v.retain(|a| is_address(a));
        v
    }

    /// Notices cables, Wi-Fi and private networks coming and going, and keeps the host informed about how
    /// this PC reaches it. One small task with long pauses.
    pub async fn watch_network(me: std::sync::Weak<Self>) {
        let mut seen = crate::local_ips();
        let (mut round, mut told, mut settled) = (0u32, (Net::default(), Instant::now()), false);
        let mut moved = false;
        loop {
            let Some(knob) = me.upgrade().map(|e| e.doors_knob.clone()) else { return };
            let asked = tokio::time::timeout(Duration::from_secs(5), knob.notified()).await.is_ok();
            let Some(e) = me.upgrade() else { return };
            if asked {
                settled = e.doors().await;
                continue;
            }
            round += 1;
            let now = crate::local_ips();
            if now != seen || e.networks_stale().await {
                seen = now;
                tracing::info!("the network changed");
                *e.tail.lock().await = None;
                settled = e.network_changed().await;
            } else if !settled && round % 6 == 0 {
                // Something that should be open isn't yet, such as Tailscale still starting up.
                *e.tail.lock().await = None;
                settled = e.doors().await;
            }
            let Ok(l) = e.link() else { continue };
            if !l.up.load(SeqCst) {
                told.0 = Net::default();
                continue;
            }
            if round % 720 == 0 {
                // About once an hour. It asks the host only when half a day has passed.
                let _ = l.renew(&e).await;
            }
            let (direct, relayed) = (e.transfers.direct.swap(0, SeqCst), e.transfers.relayed.swap(0, SeqCst));
            if direct + relayed > 0 || moved {
                l.send(json!({"t":"flow","direct":direct,"relayed":relayed}));
            }
            moved = direct + relayed > 0;
            if round % 3 != 0 && !told.0.kind.is_empty() {
                continue;
            }
            let n = e.net_now(round % 24 == 0 || told.0.kind.is_empty()).await;
            let far = |a: Option<f64>, b: Option<f64>| match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() > (b * 0.25).max(5.0),
                (a, b) => a.is_some() != b.is_some(),
            };
            if n.kind != told.0.kind || far(n.rtt, told.0.rtt) || n.speed != told.0.speed || told.1.elapsed().as_secs() > 120 {
                l.send(json!({"t":"net","net":n}));
                e.emit(json!({"t":"net","net":n}));
                told = (n, Instant::now());
            }
        }
    }
    async fn network_changed(self: &Arc<Self>) -> bool {
        self.transfers.forget_routes();
        let settled = self.doors().await;
        self.emit(json!({"t":"host"}));
        if let Ok(l) = self.link() {
            l.look.notify_one();
        }
        settled
    }
    /// How this PC reaches the host right now. Only what was measured.
    pub async fn net_now(&self, ask: bool) -> Net {
        let Ok(l) = self.link() else { return Net::default() };
        let addr = l.addr();
        let (own, mut kind) = (l.host.lock().own, kind_of(&addr).to_string());
        if own {
            kind = "local".into();
        } else if kind == "tailscale" {
            if ask {
                let d = self.tailscale().await.direct(&addr);
                *self.tail_direct.lock() = d;
            }
            match *self.tail_direct.lock() {
                Some(true) => kind = "tailscale-direct".into(),
                Some(false) => kind = "tailscale-relay".into(),
                None => {}
            }
        }
        let c = l.clock.lock();
        let speed =
            self.past().get(&format!("host:{}", l.fp())).filter(|p| now_ms() - p.at < FRESH && p.speed > 0.0).map(|p| p.speed);
        Net { kind, rtt: c.rtt(), jitter: c.jitter(), speed, drops: l.drops.load(SeqCst), at: now_ms() }
    }
    /// The full check someone asks for: every address, and a short transfer of at most 4 MB.
    pub async fn net_test(self: &Arc<Self>) -> anyhow::Result<Value> {
        let l = self.link()?;
        if self.play.s.lock().how_is_remote() {
            anyhow::bail!("The film is using the connection. Try again when it's paused or finished.");
        }
        let addrs = l.host.lock().addrs.clone();
        let mut all = addrs.clone();
        if !all.contains(&l.addr()) {
            all.push(l.addr());
        }
        let found = self.best(&l.http, &all, "/api/ping", Some(&l.addr())).await;
        let t = self.tailscale().await;
        let speed = match l.speed_test().await {
            Ok(s) => Some(s),
            Err(x) => {
                tracing::info!("speed test: {x}");
                None
            }
        };
        if let Some(s) = speed {
            self.learn(&format!("host:{}", l.fp()), |p| p.speed = s);
        }
        let net = self.net_now(true).await;
        l.send(json!({"t":"net","net":net}));
        let paths: Vec<Value> = all
            .iter()
            .map(|a| {
                let hit = found.iter().find(|x| x.addr == *a);
                json!({"addr": a, "kind": kind_of(a), "ok": hit.is_some(), "rtt": hit.map(|h| h.rtt), "used": *a == l.addr(), "direct": t.direct(a)})
            })
            .collect();
        l.look.notify_one();
        Ok(json!({"net": net, "paths": paths, "tailscale": t}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(addr: &str, rtt: f64) -> Answer {
        Answer { addr: addr.into(), kind: kind_of(addr), rtt, wire: WIRE }
    }
    #[test]
    fn kinds() {
        for (x, k) in [
            ("192.168.1.4:47800", "lan"),
            ("100.101.2.3:47800", "tailscale"),
            ("[fd7a:115c:a1e0::1]:47800", "tailscale"),
            ("[fd12::1]:47800", "virtual"),
            ("8.8.8.8:1", "public"),
            ("[2a01::1]:1", "public"),
            ("cinema.example.org:47800", "public"),
            ("127.0.0.1:1", "loopback"),
        ] {
            assert_eq!(kind_of(x), k, "{x}");
        }
    }
    #[test]
    fn the_better_path_wins_not_the_better_name() {
        let none = HashMap::new();
        let first = |v: Vec<Answer>, p: &HashMap<String, Past>, now: Option<&str>| rank(v, p, now, 1_000_000)[0].addr.clone();
        let (lan, tail, open) = ("192.168.1.4:1", "100.64.0.9:1", "81.2.3.4:1");
        // At home, even if something else answered faster.
        assert_eq!(first(vec![a(tail, 1.0), a(lan, 9.0), a(open, 2.0)], &none, None), lan);
        // Elsewhere: no bonus for being called direct.
        assert_eq!(first(vec![a(open, 30.0), a(tail, 32.0)], &none, None), tail);
        assert_eq!(first(vec![a(open, 20.0), a(tail, 180.0)], &none, None), open);
        // Measured speed counts for more than distance.
        let p = |s: f64, fails| Past { speed: s, fails, at: 999_000 };
        let m = HashMap::from([(open.to_string(), p(2e6, 0)), (tail.to_string(), p(9e6, 0))]);
        assert_eq!(first(vec![a(open, 20.0), a(tail, 60.0)], &m, None), tail);
        // A path that keeps failing loses its place, and old news doesn't count.
        let m = HashMap::from([(open.to_string(), p(0.0, 3))]);
        assert_eq!(first(vec![a(open, 20.0), a(tail, 180.0)], &m, None), tail);
        let old = HashMap::from([(open.to_string(), Past { at: 1_000_000 - FRESH - 1, ..p(0.0, 5) })]);
        assert_eq!(first(vec![a(open, 20.0), a(tail, 180.0)], &old, None), open);
        // No hopping back and forth for a few milliseconds.
        assert_eq!(first(vec![a(open, 40.0), a(tail, 50.0)], &none, Some(open)), open);
        assert_eq!(first(vec![a(open, 40.0), a(tail, 30.0)], &none, Some(open)), open);
        assert_eq!(first(vec![a(open, 300.0), a(tail, 40.0)], &none, Some(open)), tail);
    }
    #[test]
    fn tailscale_output() {
        let v = json!({"BackendState":"Running","Self":{"TailscaleIPs":["100.64.0.1"]},"Peer":{
            "k1":{"TailscaleIPs":["100.64.0.2","fd7a:115c:a1e0::2"],"CurAddr":"81.2.3.4:41641","Relay":"fra"},
            "k2":{"TailscaleIPs":["100.64.0.3"],"CurAddr":"","Relay":"fra"},
            "k3":{"TailscaleIPs":["100.64.0.4"],"CurAddr":"","Relay":""}}});
        let t = read_tailscale(&v);
        assert_eq!(t.state, "connected");
        assert_eq!(t.direct("100.64.0.2:47800"), Some(true));
        assert_eq!(t.direct("[fd7a:115c:a1e0::2]:47800"), Some(true));
        assert_eq!(t.direct("100.64.0.3:47800"), Some(false));
        assert_eq!((t.direct("100.64.0.4:1"), t.direct("100.64.0.9:1")), (None, None), "never guesses");
        assert_eq!(read_tailscale(&json!({"BackendState":"NeedsLogin"})).state, "login");
        assert_eq!(read_tailscale(&json!({"BackendState":"Stopped"})).state, "stopped");
        assert_eq!(read_tailscale(&json!("junk")).state, "stopped");
    }
}
