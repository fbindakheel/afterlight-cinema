//! The Afterlight desktop engine. The Tauri shell and the test bridge are thin layers over
//! [`Engine::dispatch`] (requests) and [`Engine::subscribe`] (events).
pub mod check;
pub mod find;
mod intro;
mod live;
pub mod media;
pub mod net;
pub mod ollama;
pub mod paths;
pub mod player;
pub mod quality;
pub mod session;
pub mod store;
pub mod subgen;
pub mod subs;
pub mod subshare;
pub mod timing;
pub mod tls;
pub mod transfer;
pub mod update;
pub mod usage;

use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use net::Link;
use parking_lot::Mutex;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, Ordering::SeqCst},
    },
    time::Duration,
};
use store::{Host, Settings, Store};
use tokio::sync::{Notify, Semaphore, broadcast};
use transfer::Transfers;

#[derive(Clone)]
pub struct Dirs {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub downloads: PathBuf,
    pub pictures: PathBuf,
    pub resources: PathBuf,
}
type Current = (Arc<Link>, tokio::task::JoinHandle<()>);

pub struct Engine {
    pub store: Store,
    pub dirs: Dirs,
    pub transfers: Transfers,
    pub quality: quality::Encoders,
    pub(crate) usage: usage::Usage,
    pub updates: update::Updates,
    pub finder: find::Finder,
    /// The invitation waiting for an answer, and how many were clicked: an answer names the one it is for.
    clicked: Mutex<(u64, Option<String>)>,
    /// Rooms waiting to have their openings looked for, and how long after sharing that starts, in ms.
    intro_rooms: intro::Rooms,
    pub intro_wait: std::sync::atomic::AtomicU64,
    rt: tokio::runtime::Handle,
    /// Bytes of memory for models, for tests. Zero means what this PC has.
    pub ai_memory: std::sync::atomic::AtomicU64,
    intro_slot: tokio::sync::Mutex<()>,
    #[allow(clippy::type_complexity)]
    pub(crate) offers: Mutex<HashMap<String, (std::time::Instant, Vec<quality::Rung>, bool)>>,
    pub play: session::Playing,
    pub mpv_options: Vec<(String, String)>,
    /// Makes this PC's clock wrong by so many milliseconds. Only tests set it.
    pub skew: std::sync::atomic::AtomicI64,
    ev: broadcast::Sender<Value>,
    link: Mutex<Option<Current>>,
    host: tokio::sync::Mutex<Option<afterlight_server::Running>>,
    host_view: Mutex<Option<Value>>,
    peer: Mutex<Option<(u16, String)>>,
    pub(crate) loopback_port: AtomicU16,
    pub(crate) secret: String,
    pub(crate) tick: Notify,
    shares: Mutex<Vec<Value>>,
    share_cancel: Mutex<HashMap<String, Arc<AtomicBool>>>,
    share_slot: Semaphore,
    pub(crate) subjobs: Mutex<HashMap<String, Value>>,
    pub(crate) sub_cancel: Mutex<HashMap<String, Arc<subgen::Flags>>>,
    pub(crate) ai_slot: Semaphore,
    pub(crate) syncs: Mutex<HashMap<String, subshare::Sync>>,
    pub(crate) sync_slot: Semaphore,
    sub_turn: tokio::sync::Mutex<()>,
    pub(crate) sub_bodies: Mutex<Vec<(String, String, String)>>,
    pub(crate) runtime_lock: tokio::sync::Mutex<()>,
    pub(crate) installs: Mutex<HashMap<String, Value>>,
    pub(crate) talked: Mutex<subgen::Talked>,
    pub(crate) busy: Mutex<HashSet<String>>,
    pub(crate) tail: tokio::sync::Mutex<Option<(std::time::Instant, paths::Tailscale)>>,
    pub(crate) tail_direct: Mutex<Option<bool>>,
    pub(crate) path_past: Mutex<Option<HashMap<String, paths::Past>>>,
}

fn arg<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| anyhow!("Invalid request: {e}"))
}

/// Private, CGNAT and link-local ranges can't be reached from the public internet.
pub fn address_kind(ip: IpAddr) -> &'static str {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let o = a.octets();
            if a.is_loopback() {
                "loopback"
            } else if o[0] == 100 && (64..128).contains(&o[1]) {
                "virtual"
            } else if a.is_private() {
                "lan"
            } else if a.is_link_local() {
                "none"
            } else {
                "public"
            }
        }
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            if a.is_loopback() {
                "loopback"
            } else if s & 0xffc0 == 0xfe80 {
                "none"
            } else if s & 0xfe00 == 0xfc00 {
                "virtual"
            } else {
                "public"
            }
        }
    }
}
fn local_ips() -> Vec<IpAddr> {
    let mut v: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|i| !matches!(address_kind(*i), "loopback" | "none"))
        .collect();
    v.sort_by_key(|i| (i.is_ipv6(), address_kind(*i)));
    v.dedup();
    v
}
fn sock(ip: IpAddr, port: u16) -> String {
    std::net::SocketAddr::new(ip, port).to_string()
}

impl Engine {
    pub async fn start(dirs: Dirs, mpv_options: Vec<(String, String)>) -> Result<Arc<Engine>> {
        for d in [&dirs.data, &dirs.cache] {
            std::fs::create_dir_all(d)?;
        }
        // Pieces of lower qualities are only worth keeping while the app runs.
        let _ = std::fs::remove_dir_all(dirs.cache.join("quality"));
        let store = Store::open(&dirs.data)?;
        let e = Arc::new(Engine {
            store,
            dirs,
            mpv_options,
            skew: 0.into(),
            transfers: Default::default(),
            quality: Default::default(),
            usage: Default::default(),
            updates: Default::default(),
            finder: Default::default(),
            clicked: Default::default(),
            intro_rooms: Default::default(),
            intro_wait: 15_000.into(),
            rt: tokio::runtime::Handle::current(),
            ai_memory: 0.into(),
            intro_slot: Default::default(),
            offers: Default::default(),
            play: Default::default(),
            ev: broadcast::channel(1024).0,
            link: Default::default(),
            host: Default::default(),
            host_view: Default::default(),
            peer: Default::default(),
            loopback_port: 0.into(),
            secret: afterlight_server::auth::random_token(),
            tick: Notify::new(),
            shares: Default::default(),
            share_cancel: Default::default(),
            share_slot: Semaphore::new(1),
            syncs: Default::default(),
            sync_slot: Semaphore::new(1),
            sub_turn: Default::default(),
            sub_bodies: Default::default(),
            subjobs: Default::default(),
            sub_cancel: Default::default(),
            ai_slot: Semaphore::new(1),
            runtime_lock: Default::default(),
            installs: Default::default(),
            talked: Default::default(),
            busy: Default::default(),
            tail: Default::default(),
            tail_direct: Default::default(),
            path_past: Default::default(),
        });
        e.loopback_port.store(transfer::serve_loopback(e.clone()).await?, SeqCst);
        e.apply_limits();
        tokio::spawn(e.clone().run_session());
        tokio::spawn(Engine::watch_network(Arc::downgrade(&e)));
        let e2 = e.clone();
        tokio::spawn(async move {
            if e2.store.settings().host_enabled
                && let Err(x) = e2.host_start().await
            {
                tracing::error!("hosting: {x:#}");
                e2.emit(json!({"t":"host","error":x.to_string()}));
            }
            if let Some(h) = e2.store.hosts().first() {
                let _ = e2.connect(&h.fp).await;
            }
            e2.transfers_restore();
            e2.subs_resume().await;
            e2.trim_cache();
        });
        // Transfer figures move only while something is moving.
        let w = Arc::downgrade(&e);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(700)).await;
                let Some(e) = w.upgrade() else { break };
                e.quality_tidy();
                e.usage.rest();
                if e.transfers
                    .map
                    .lock()
                    .values()
                    .any(|t| matches!(t.status(), transfer::Status::Active | transfer::Status::Verifying))
                {
                    e.emit(json!({"t":"transfers"}));
                }
            }
        });
        Ok(e)
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.ev.subscribe()
    }
    pub fn emit(&self, v: Value) {
        let _ = self.ev.send(v);
    }
    pub fn link(&self) -> Result<Arc<Link>> {
        self.link.lock().as_ref().map(|l| l.0.clone()).ok_or_else(|| anyhow!("You aren't connected to a host yet."))
    }
    /// Offered to room members only, through the host. The listener opens the first time we connect.
    pub fn peer_endpoint(&self) -> Option<Endpoint> {
        let (port, fp) = self.peer.lock().clone()?;
        let mut addrs = self.advertised(port);
        if addrs.is_empty() {
            addrs.push(format!("127.0.0.1:{port}"));
        }
        Some(Endpoint { addrs, fp })
    }
    fn apply_limits(&self) {
        let s = self.store.settings();
        let cap = |x: u32| if s.low_resource { if x == 0 { 8000 } else { x.min(8000) } } else { x };
        self.transfers.down.set(cap(s.down_limit_kbps));
        self.transfers.up.set(cap(s.up_limit_kbps));
        self.person_limit(s.person_up_kbps);
    }

    // ── Connecting ─────────────────────────────────────────────────────────────
    async fn adopt(self: &Arc<Self>, host: Host, token: String, addr: String) -> Result<()> {
        if self.peer.lock().is_none() {
            let (p, fp, _) = transfer::serve_peers(self.clone(), self.store.settings().peer_port).await?;
            *self.peer.lock() = Some((p, fp));
        }
        self.watch_close();
        let new = Link::start(self.clone(), host, token, addr);
        if let Some((_, t)) = self.link.lock().replace(new) {
            t.abort();
        }
        self.transfers_rekick();
        self.emit(json!({"t":"conn"}));
        Ok(())
    }
    fn transfers_rekick(self: &Arc<Self>) {
        self.schedule();
    }
    async fn connect(self: &Arc<Self>, fp: &str) -> Result<()> {
        let h = self.store.hosts().into_iter().find(|h| h.fp == fp).ok_or_else(|| anyhow!("Unknown host."))?;
        let token = self.store.secret(&h.fp).ok_or_else(|| anyhow!("Sign in to {} again.", h.name))?;
        let addr = if h.own {
            format!("127.0.0.1:{}", self.store.settings().host_port)
        } else {
            net::locate(self, &tls::client(&h.fp), &h.addrs)
                .await
                .unwrap_or_else(|_| h.addrs.first().cloned().unwrap_or_default())
        };
        self.adopt(h, token, addr).await
    }
    async fn enter(
        self: &Arc<Self>,
        fp: String,
        addrs: Vec<String>,
        own: bool,
        method: &str,
        name: String,
        body: Value,
    ) -> Result<()> {
        let http = tls::client(&fp);
        let addr = net::locate(self, &http, &addrs).await?;
        let s = net::post(&http, &addr, None, method, &body).await?;
        let token = s["token"].as_str().unwrap_or_default().to_string();
        let info = net::post(&http, &addr, Some(&token), "server.info", &json!({})).await?;
        let name = if own { name } else { info["name"].as_str().map_or(name, |n| format!("{n}'s cinema")) };
        let h = Host {
            fp,
            name,
            addrs,
            username: body["username"].as_str().unwrap_or("").into(),
            user: s["user"].as_str().unwrap_or("").into(),
            ticket_key: info["ticket_key"].as_str().unwrap_or("").into(),
            own,
        };
        self.store.set_secret(&h.fp, Some(&token)).context("Couldn't save your sign-in securely.")?;
        self.store.save_host(&h)?;
        self.adopt(h, token, addr).await
    }
    pub fn on_link_up(self: Arc<Self>) {
        tokio::spawn(async move {
            if let Ok(l) = self.link()
                && let Ok(v) = l.call("server.info", json!({})).await
                && let Ok(a) = serde_json::from_value(v["addrs"].clone())
            {
                l.hear_addrs(&self, a);
            }
            // The room may have moved on while we were away.
            let room = self.play.s.lock().room.clone();
            if let Some(r) = room {
                let _ = self.watch_open(&r).await;
            }
            for t in self.transfers.map.lock().values() {
                if t.status() == transfer::Status::Waiting {
                    t.nudge();
                }
            }
            self.emit(json!({"t":"changed","part":"all"}));
            self.flush_history().await;
            // Films kept by an earlier version join the library too.
            let (fp, known) = (self.link().map(|l| l.fp()).unwrap_or_default(), self.store.shelf());
            for (hash, r) in self.store.transfers() {
                if r.status == "done"
                    && r.host == fp
                    && !known.iter().any(|x| x.hash == hash)
                    && let Ok(m) = serde_json::from_str::<Media>(&r.media)
                {
                    self.shelve(m).await;
                }
            }
        });
    }
    pub fn on_event(self: &Arc<Self>, v: Value) {
        match v["t"].as_str() {
            Some("relay") => {
                let (e, v2) = (self.clone(), v);
                tokio::spawn(async move {
                    if let Err(x) = e.relay_answer(v2).await {
                        tracing::info!("relay: {x}");
                    }
                });
                return;
            }
            Some("playback") => {
                if let Ok(p) = serde_json::from_value(v["playback"].clone()) {
                    self.on_playback(v["room"].as_str().unwrap_or(""), p);
                }
            }
            Some("changed") if v["part"] == "deleted" => {
                if self.play.s.lock().room.as_deref() == v["room"].as_str() {
                    self.watch_close();
                }
            }
            Some("changed") if v["part"] == "room" => {
                let room = v["room"].as_str().unwrap_or("").to_string();
                if self.play.s.lock().room.as_deref() == Some(&room) {
                    let e = self.clone();
                    tokio::spawn(async move { e.watch_open(&room).await });
                }
            }
            Some("addrs") => {
                if let (Ok(l), Ok(a)) = (self.link(), serde_json::from_value(v["addrs"].clone())) {
                    l.hear_addrs(self, a);
                }
                return;
            }
            Some("cut") => {
                if let (Ok(l), Some(u), Some(at)) = (self.link(), v["user"].as_str(), v["at"].as_i64()) {
                    self.cut(&l.fp(), u, at);
                }
                return;
            }
            Some("grant") => self.on_grant(v["media"].as_str().unwrap_or(""), v["state"].as_str().unwrap_or("")),
            Some("print") => {
                let (e, get) = (self.clone(), |k: &str| v[k].as_str().unwrap_or("").to_string());
                let (m, h) = (get("media"), get("hash"));
                tokio::spawn(async move {
                    if let Err(x) = e.print_answer(m, h).await {
                        tracing::info!("sound comparison: {x}");
                    }
                });
                return;
            }
            Some("changed") if v["part"] == "media" => {
                for t in self.transfers.map.lock().values() {
                    if t.status() == transfer::Status::Waiting {
                        t.nudge();
                    }
                }
            }
            _ => {}
        }
        self.emit(v);
    }

    // ── Hosting ────────────────────────────────────────────────────────────────
    async fn host_start(self: &Arc<Self>) -> Result<()> {
        let mut g = self.host.lock().await;
        if g.is_some() {
            return Ok(());
        }
        let port = self.store.settings().host_port;
        let r = afterlight_server::start(Some(&self.dirs.data.join("server")), ([0, 0, 0, 0], port).into())
            .await
            .with_context(|| format!("Port {port} is already in use. Choose another in Settings, under Hosting."))?;
        if let Some(t) = self.store.secret("tmdb") {
            r.app.catalog.set_token(Some(t));
        }
        r.set_addrs(self.advertised(r.addr.port()));
        *self.host_view.lock() = Some(json!({"fp": r.fingerprint, "port": r.addr.port(), "setup": r.setup_code}));
        *g = Some(r);
        self.emit(json!({"t":"host"}));
        Ok(())
    }
    /// The shell hands over whatever Windows started the app with. Only an invitation is kept, and it is never logged.
    pub fn clicked<S: AsRef<str>>(&self, args: impl IntoIterator<Item = S>) {
        let is = |s: &S| s.as_ref().get(..11).is_some_and(|h| h.eq_ignore_ascii_case("afterlight:"));
        let Some(s) = args.into_iter().find(is) else { return };
        // An empty one stands for a damaged link, so the person hears why nothing happens.
        let link = InviteLink::decode(s.as_ref()).map(|l| l.encode()).unwrap_or_default();
        {
            let mut c = self.clicked.lock();
            *c = (c.0 + 1, Some(link));
        }
        self.emit(json!({"t": "invite"}));
    }
    fn invite_look(&self, n: u64, s: &str) -> Value {
        let Some(l) = InviteLink::decode(s) else { return json!({"n": n, "bad": true}) };
        let h = self.store.hosts().into_iter().find(|h| h.fp == l.f);
        json!({"n": n, "link": s, "host": h.as_ref().map(|h| &h.name), "known": h.is_some() && self.store.secret(&l.f).is_some(),
            "own": h.as_ref().is_some_and(|h| h.own), "here": self.link().is_ok_and(|c| c.fp() == l.f), "at": l.h[0]})
    }
    fn invite_link(&self, code: &str) -> Result<String> {
        let l = self.link()?;
        let h = l.host.lock().clone();
        let mut addrs = vec![];
        if h.own {
            addrs = self.advertised(self.store.settings().host_port);
            if addrs.is_empty() {
                addrs.push(format!("127.0.0.1:{}", self.store.settings().host_port));
            }
        } else {
            addrs.push(l.addr());
            addrs.extend(h.addrs.iter().filter(|a| **a != l.addr()).cloned());
        }
        addrs.truncate(8);
        Ok(InviteLink { h: addrs, f: h.fp, c: code.into() }.encode())
    }
    async fn host_status(&self) -> Value {
        let s = self.store.settings();
        let (running, people) = match &*self.host.lock().await {
            Some(r) => (true, r.connected().len()),
            None => (false, 0),
        };
        let ips = local_ips();
        let addrs: Vec<Value> = ips.iter().map(|i| json!({"addr": sock(*i, s.host_port), "kind": paths::kind_of(&sock(*i, s.host_port)), "used": s.public_hosting || !s.public_addr.is_empty() || address_kind(*i) != "public"})).collect();
        let reach = if !s.public_addr.is_empty() {
            "forwarded"
        } else if s.public_hosting && ips.iter().any(|i| address_kind(*i) == "public") {
            "public"
        } else if ips.iter().any(|i| address_kind(*i) == "virtual") {
            "virtual"
        } else {
            "lan"
        };
        json!({"running": running, "enabled": s.host_enabled, "port": s.host_port, "public_addr": s.public_addr, "people": people, "addresses": addrs, "reach": reach, "tailscale": self.tailscale().await, "public_hosting": s.public_hosting, "up_limit": s.up_limit_kbps, "uploads": self.uploads_view(), "encoders": self.encoders_view(), "max_encoders": s.max_encoders, "usage": self.usage.now(), "sent": self.transfers.up.total.load(SeqCst), "peer_port": self.peer.lock().as_ref().map(|p| p.0)})
    }
    /// Runs only when the user presses the button: asks the router to forward the two ports.
    async fn open_ports(&self) -> Result<Value> {
        use igd_next::{PortMappingProtocol::TCP, aio::tokio::search_gateway};
        let s = self.store.settings();
        let gw = search_gateway(Default::default()).await.map_err(|_| anyhow!("Your router didn't answer. Turn on UPnP in the router, forward the ports yourself, or use a private network such as Tailscale."))?;
        let ip = local_ips()
            .into_iter()
            .find(|i| i.is_ipv4() && address_kind(*i) == "lan")
            .ok_or_else(|| anyhow!("This computer has no local network address."))?;
        let peer = self.peer.lock().as_ref().map_or(s.peer_port, |p| p.0);
        for p in [s.host_port, peer] {
            gw.add_port(TCP, p, std::net::SocketAddr::new(ip, p), 0, "Afterlight Cinema")
                .await
                .map_err(|e| anyhow!("The router refused to forward port {p}: {e}"))?;
        }
        let ext = gw
            .get_external_ip()
            .await
            .map_err(|e| anyhow!("The router forwarded the ports but didn't report its address: {e}"))?;
        if address_kind(ext) != "public" {
            bail!(
                "The ports are open on your router, but your provider shares one public address between customers (CGNAT), so friends still can't reach you directly. Use a private network such as Tailscale."
            );
        }
        let mut s = self.store.settings();
        s.public_addr = ext.to_string();
        self.store.save_settings(&s)?;
        Ok(json!({"addr": ext}))
    }

    // ── Sharing ────────────────────────────────────────────────────────────────
    fn share_say(&self, id: &str, v: Value) {
        {
            let mut s = self.shares.lock();
            if let Some(x) = s.iter_mut().find(|x| x["id"] == id) {
                for (k, y) in v.as_object().into_iter().flatten() {
                    x[k] = y.clone();
                }
            }
        }
        self.emit(json!({"t":"shares"}));
    }
    fn share_add(self: &Arc<Self>, room: String, paths: Vec<PathBuf>) -> Result<Value> {
        fn walk(p: &Path, depth: u8, out: &mut Vec<PathBuf>) {
            if out.len() >= 500 {
                return;
            }
            // Links are skipped so a shared folder can't expose files outside itself.
            if p.is_symlink() {
                return;
            }
            if p.is_dir() {
                if depth < 4 {
                    let mut v: Vec<_> = std::fs::read_dir(p)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
                        .collect();
                    v.sort();
                    for x in v {
                        walk(&x, depth + 1, out);
                    }
                }
            } else if p.is_file() {
                out.push(p.into());
            }
        }
        let mut files = vec![];
        for p in &paths {
            let mut v = vec![];
            walk(p, 0, &mut v);
            // Subtitle files inside a folder belong to their videos and are picked up automatically.
            if p.is_dir() {
                v.retain(|f| {
                    !["srt", "ass", "ssa", "vtt", "sub", "idx", "nfo", "txt"]
                        .contains(&f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str())
                });
            }
            files.extend(v);
        }
        if files.is_empty() {
            bail!("There are no files to share there.");
        }
        for f in &files {
            self.share_one(room.clone(), f.clone());
        }
        Ok(json!({"count": files.len()}))
    }
    fn share_one(self: &Arc<Self>, room: String, path: PathBuf) {
        let id = afterlight_server::auth::random_id();
        let cancel = Arc::new(AtomicBool::new(false));
        self.share_cancel.lock().insert(id.clone(), cancel.clone());
        self.shares.lock().push(json!({"id": id, "room": room, "path": path, "name": path.file_name().unwrap_or_default().to_string_lossy(), "stage": "queued", "progress": 0.0}));
        self.emit(json!({"t":"shares"}));
        let e = self.clone();
        tokio::spawn(async move {
            let r = async {
                let _one = e.share_slot.acquire().await?;
                e.share_run(&id, &room, &path, &cancel).await
            }
            .await;
            e.share_cancel.lock().remove(&id);
            match r {
                Ok(()) => {
                    e.shares.lock().retain(|x| x["id"] != id);
                    e.emit(json!({"t":"shares"}));
                }
                Err(x) => e.share_say(&id, json!({"stage": "failed", "error": x.to_string()})),
            }
        });
    }
    async fn share_run(self: &Arc<Self>, id: &str, room: &str, path: &Path, cancel: &Arc<AtomicBool>) -> Result<()> {
        if cancel.load(SeqCst) {
            bail!("Cancelled.");
        }
        let link = self.link()?;
        self.share_say(id, json!({"stage": "inspecting"}));
        let info = media::probe(&self.tool("ffprobe"), path).await.ok();
        let kind = media::kind(path, &info);
        self.share_say(id, json!({"stage": "hashing"}));
        let known = self
            .store
            .files()
            .into_iter()
            .find(|f| f.path == path && f.intact())
            .and_then(|f| self.store.kv(&format!("man:{}", f.hash)).and_then(|m| B64.decode(m).ok()).map(|m| (f.hash, m)));
        let (hash, man) = match known {
            Some(x) => x,
            None => {
                let (e, id2, p, c) = (self.clone(), id.to_string(), path.to_path_buf(), cancel.clone());
                let mut last = 0.0;
                tokio::task::spawn_blocking(move || {
                    media::hash_file(&p, &c, |x| {
                        if x - last > 0.01 {
                            last = x;
                            e.share_say(&id2, json!({"progress": x}))
                        }
                    })
                })
                .await??
            }
        };
        self.share_say(id, json!({"stage": "publishing", "progress": 1.0}));
        let info = info.filter(|_| kind == "video" || kind == "audio").unwrap_or_default();
        let thumb = if kind == "video" || kind == "image" {
            media::thumbnail(&self.tool("ffmpeg"), path, info.duration, kind == "image", 640).await
        } else {
            None
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let p = if kind == "video" || kind == "audio" {
            media::parse_name(&name)
        } else {
            media::Parsed { title: name.clone(), ..Default::default() }
        };
        // Registered before it is announced, so the first request already finds it.
        self.store.add_file(&hash, &link.fp(), path, "shared", true)?;
        self.store.put_kv(&format!("man:{hash}"), &B64.encode(&man))?;
        let size = std::fs::metadata(path)?.len();
        let r = link.call("media.add", json!({"room": room, "hash": hash, "size": size, "name": name, "kind": kind, "title": p.title, "season": p.season, "episode": p.episode, "year": p.year, "info": info, "thumb": thumb.map(|t| B64.encode(t)), "manifest": B64.encode(&man)})).await;
        if r.is_err() {
            let _ = self.store.stop_serving(&hash, &link.fp());
        }
        let mid = r?["id"].as_str().unwrap_or("").to_string();
        if self.store.settings().auto_subtitles
            && let Ok(m) = serde_json::from_value::<Media>(link.call("media.get", json!({"id": mid})).await?)
        {
            self.subs_start(m, false);
        }
        if kind == "video" {
            self.intro_soon(room);
        }
        Ok(())
    }

    // ── Requests from the interface ────────────────────────────────────────────
    pub async fn dispatch(self: &Arc<Self>, method: &str, v: Value) -> Result<Value> {
        let ok = || Ok(json!({}));
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        #[derive(Deserialize)]
        struct RoomA {
            room: String,
        }
        match method {
            "api" => {
                #[derive(Deserialize)]
                struct A {
                    method: String,
                    #[serde(default)]
                    params: Value,
                }
                let a: A = arg(v)?;
                if ["register", "login", "logout"].contains(&a.method.as_str()) {
                    bail!("Use the connection calls.");
                }
                let l = self.link()?;
                let r = l.call(&a.method, a.params).await?;
                if a.method == "password.change"
                    && let Some(t) = r["token"].as_str()
                {
                    let h = l.host.lock().clone();
                    let addr = l.addr();
                    self.store.set_secret(&h.fp, Some(t))?;
                    self.adopt(h, t.into(), addr).await?;
                    return ok();
                }
                Ok(r)
            }
            "ws" => {
                let l = self.link()?;
                if ["typing", "signal", "voice", "react"].contains(&v["t"].as_str().unwrap_or("")) {
                    l.send(v);
                }
                ok()
            }

            "conn.status" => {
                let cur = self.link.lock().as_ref().map(|l| l.0.clone());
                Ok(
                    json!({"current": cur.as_ref().map(|l| { let h = l.host.lock(); json!({"fp": h.fp, "name": h.name, "user": h.user, "username": h.username, "own": h.own, "up": l.up.load(SeqCst), "rtt": l.clock.lock().rtt()}) }), "hosts": self.store.hosts().iter().map(|h| json!({"fp": h.fp, "name": h.name, "username": h.username, "own": h.own})).collect::<Vec<_>>()}),
                )
            }
            "conn.host" => {
                #[derive(Deserialize)]
                struct A {
                    username: String,
                    display_name: String,
                    password: String,
                }
                let a: A = arg(v)?;
                self.host_start().await?;
                let hv = self.host_view.lock().clone().unwrap();
                let (fp, addrs) = (hv["fp"].as_str().unwrap().to_string(), vec![format!("127.0.0.1:{}", hv["port"])]);
                let body =
                    json!({"username": a.username, "display_name": a.display_name, "password": a.password, "code": hv["setup"]});
                let name = format!("{}'s cinema", a.display_name.trim());
                self.enter(fp, addrs, true, "register", name, body).await?;
                let mut s = self.store.settings();
                s.host_enabled = true;
                self.store.save_settings(&s)?;
                ok()
            }
            // An invitation somebody clicked. Nothing is contacted until the person says yes.
            "invite.waiting" => Ok(match &*self.clicked.lock() {
                (n, Some(s)) => self.invite_look(*n, s),
                _ => Value::Null,
            }),
            "invite.dismiss" => {
                #[derive(Deserialize)]
                struct A {
                    n: u64,
                }
                let (a, mut c): (A, _) = (arg(v)?, self.clicked.lock());
                // One that was clicked since then still waits.
                if c.0 == a.n {
                    c.1 = None;
                }
                ok()
            }
            "conn.join" => {
                #[derive(Deserialize)]
                struct A {
                    link: String,
                    username: Option<String>,
                    display_name: Option<String>,
                    password: Option<String>,
                    #[serde(default)]
                    existing: bool,
                    room_password: Option<String>,
                }
                let a: A = arg(v)?;
                let l = InviteLink::decode(&a.link);
                // Short codes hold no more than letters, digits and dashes.
                if l.is_none() && a.link.trim().len() > 16 {
                    bail!("That invitation link isn't complete. Copy the whole link, or ask for a new one.");
                }
                if let Some(l) = &l {
                    let known = self.store.hosts().iter().any(|h| h.fp == l.f) && self.store.secret(&l.f).is_some();
                    let on = self.link().is_ok_and(|c| c.fp() == l.f);
                    if !on {
                        if known {
                            self.connect(&l.f).await?;
                        } else {
                            let (Some(u), Some(p)) = (a.username, a.password) else { return Ok(json!({"needs": "account"})) };
                            let d = a.display_name.filter(|d| !d.trim().is_empty()).unwrap_or_else(|| u.clone());
                            self.enter(
                                l.f.clone(),
                                l.h.clone(),
                                false,
                                if a.existing { "login" } else { "register" },
                                format!("Host at {}", l.h.first().cloned().unwrap_or_default()),
                                json!({"username": u, "display_name": d, "password": p, "code": l.c}),
                            )
                            .await?;
                        }
                    }
                }
                let code = l.map(|l| l.c).unwrap_or(a.link.trim().to_uppercase());
                self.link()
                    .map_err(|_| {
                        anyhow!(
                            "A short code only works after you've joined that host once. Paste the full invitation link instead."
                        )
                    })?
                    .call("room.join", json!({"code": code, "password": a.room_password}))
                    .await
            }
            "conn.login" => {
                #[derive(Deserialize)]
                struct A {
                    fp: String,
                    username: String,
                    password: String,
                }
                let a: A = arg(v)?;
                let h = self.store.hosts().into_iter().find(|h| h.fp == a.fp).ok_or_else(|| anyhow!("Unknown host."))?;
                if h.own {
                    self.host_start().await?;
                }
                self.enter(h.fp, h.addrs, h.own, "login", h.name, json!({"username": a.username, "password": a.password}))
                    .await?;
                ok()
            }
            "conn.switch" => {
                #[derive(Deserialize)]
                struct A {
                    fp: String,
                }
                let a: A = arg(v)?;
                self.connect(&a.fp).await?;
                let h = self.link()?.host.lock().clone();
                self.store.save_host(&h)?;
                ok()
            }
            "conn.signout" => {
                let l = self.link()?;
                let _ = l.call("logout", json!({"token": l.token})).await;
                self.watch_close();
                self.store.set_secret(&l.fp(), None)?;
                if let Some((_, t)) = self.link.lock().take() {
                    t.abort();
                }
                self.emit(json!({"t":"conn"}));
                ok()
            }
            "invite.link" => {
                #[derive(Deserialize)]
                struct A {
                    room: String,
                    hours: Option<u32>,
                    uses: Option<u32>,
                }
                let a: A = arg(v)?;
                let r = self.link()?.call("invite.create", json!({"room": a.room, "hours": a.hours, "uses": a.uses})).await?;
                let c = r["code"].as_str().unwrap_or("");
                let link = self.invite_link(c)?;
                // Discord and some others only make web addresses clickable. The page opens the app; what follows # stays in the browser.
                let web = option_env!("AFTERLIGHT_JOIN_PAGE").filter(|p| p.starts_with("https://") && p.ends_with("/join/"));
                let web = web.map(|p| link.replacen("afterlight://join/", &format!("{p}#"), 1));
                Ok(json!({"code": c, "link": link, "web": web, "expires": r["expires"]}))
            }

            "host.status" => Ok(self.host_status().await),
            "host.set" => {
                #[derive(Deserialize)]
                struct A {
                    on: bool,
                }
                let a: A = arg(v)?;
                let mut s = self.store.settings();
                s.host_enabled = a.on;
                self.store.save_settings(&s)?;
                if a.on {
                    self.host_start().await?;
                } else if let Some(r) = self.host.lock().await.take() {
                    r.stop();
                }
                self.emit(json!({"t":"host"}));
                ok()
            }
            "net.now" => Ok(json!({"net": self.net_now(true).await, "tailscale": self.tailscale().await})),
            "net.test" => self.net_test().await,
            "host.ports" => self.open_ports().await,

            "share.add" => {
                #[derive(Deserialize)]
                struct A {
                    room: String,
                    paths: Vec<PathBuf>,
                }
                let a: A = arg(v)?;
                self.share_add(a.room, a.paths)
            }
            "share.list" => Ok(json!(*self.shares.lock())),
            "share.cancel" => {
                let a: Id = arg(v)?;
                if let Some(c) = self.share_cancel.lock().get(&a.id) {
                    c.store(true, SeqCst);
                } else {
                    self.shares.lock().retain(|x| x["id"] != a.id);
                    self.emit(json!({"t":"shares"}));
                }
                ok()
            }
            "share.retry" => {
                let a: Id = arg(v)?;
                let x = {
                    let mut s = self.shares.lock();
                    s.iter().position(|x| x["id"] == a.id && x["stage"] == "failed").map(|i| s.remove(i))
                };
                if let Some(x) = x {
                    self.share_one(x["room"].as_str().unwrap_or("").into(), x["path"].as_str().unwrap_or("").into());
                }
                ok()
            }
            "share.stop" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                }
                let a: A = arg(v)?;
                let l = self.link()?;
                self.store.stop_serving(&a.hash, &l.fp())?;
                l.call("source.set", json!({"hash": a.hash, "on": false})).await
            }
            "share.serve" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                }
                let a: A = arg(v)?;
                let l = self.link()?;
                let f = self.store.file(&a.hash).ok_or_else(|| anyhow!("Download this file first."))?;
                // Offered in the room it came from, not wherever else the same file turns up.
                let from = self.store.shelf().into_iter().find(|s| s.hash == a.hash && s.host == l.fp());
                let media = from.and_then(|s| serde_json::from_str::<Media>(&s.media).ok()).map(|m| m.id);
                self.store.add_file(&a.hash, &l.fp(), &f.path, &f.origin, true)?;
                l.call("source.set", json!({"hash": a.hash, "on": true, "media": media})).await
            }

            "dl.start" => {
                let a: Id = arg(v)?;
                let st = self.keep(&a.id, How::Download).await?;
                if st == "have" {
                    let m: Media = serde_json::from_value(self.link()?.call("media.get", json!({"id": a.id})).await?)?;
                    return Ok(json!({"already": self.store.file(&m.hash).map(|f| f.path)}));
                }
                Ok(json!({"state": st}))
            }
            "dl.list" => {
                let mut t: Vec<Value> = self.transfers.map.lock().values().map(|t| t.view()).collect();
                t.sort_by_key(|t| (-t["priority"].as_i64().unwrap_or(0), -t["created"].as_i64().unwrap_or(0)));
                Ok(json!({"items": t, "dir": self.download_dir(), "free": transfer::free_space(&self.download_dir())}))
            }
            "dl.control" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                    action: String,
                }
                let a: A = arg(v)?;
                self.transfer_control(&a.hash, &a.action)?;
                ok()
            }
            "library.list" => {
                let files = self.store.files();
                Ok(json!(
                    self.store
                        .shelf()
                        .into_iter()
                        .filter_map(|x| {
                            let f = files.iter().find(|f| f.hash == x.hash && f.origin != "cache")?;
                            let m: Media = serde_json::from_str(&x.media).ok()?;
                            Some(json!({"hash": x.hash, "media": m, "path": f.path, "there": f.intact(), "serve": f.serve, "position": x.position, "completed": x.completed, "last": x.last, "added": x.added,
                                "thumb": x.thumb.map(|t| format!("data:image/jpeg;base64,{}", B64.encode(t)))}))
                        })
                        .collect::<Vec<_>>()
                ))
            }
            // Forgets the entry. The file stays unless they asked for it to go too, in so many words.
            "library.remove" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                    #[serde(default)]
                    delete_file: bool,
                }
                let a: A = arg(v)?;
                if self.playing_hash().as_deref() == Some(&a.hash) {
                    bail!("It's playing right now. Close it first.");
                }
                if a.delete_file {
                    // Only a file this app downloaded. Never someone's original.
                    let f = self.store.files().into_iter().find(|f| f.hash == a.hash && f.origin == "download");
                    let f = f.ok_or_else(|| anyhow!("Only films downloaded with Afterlight can be deleted here."))?;
                    if let Ok(l) = self.link() {
                        let _ = l.call("source.set", json!({"hash": a.hash, "on": false})).await;
                    }
                    if f.path.exists() {
                        std::fs::remove_file(&f.path).context("Windows wouldn't delete the file. It may be open somewhere.")?;
                    }
                    self.store.drop_file(&a.hash)?;
                }
                self.store.unshelve(&a.hash)?;
                if self.transfers.map.lock().get(&a.hash).is_some_and(|t| t.status() == transfer::Status::Done) {
                    self.transfer_control(&a.hash, "clear")?;
                }
                self.emit(json!({"t":"library"}));
                ok()
            }
            "watch.state" => Ok(self.watch_view()),
            "watch.options" => self.watch_options().await,
            "watch.qualities" => self.watch_qualities().await,
            "watch.quality" => self.watch_quality(v["quality"].as_str().unwrap_or("")),
            "watch.how" => {
                #[derive(Deserialize)]
                struct A {
                    how: How,
                    #[serde(default)]
                    remember: bool,
                }
                let a: A = arg(v)?;
                self.watch_how(a.how, a.remember).await
            }
            "watch.local" => {
                #[derive(Deserialize)]
                struct A {
                    path: PathBuf,
                }
                let a: A = arg(v)?;
                self.watch_local(a.path)
            }
            "watch.solo" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                }
                let a: A = arg(v)?;
                self.watch_solo(&a.hash)
            }
            "local.files" => {
                let mut seen = HashSet::new();
                Ok(json!(
                    self.store.files().into_iter().filter(|f| f.intact() && seen.insert(f.hash.clone())).collect::<Vec<_>>()
                ))
            }

            // A wide still for banners, made once from the film itself on a PC that has it.
            "media.frame" => {
                let a: Id = arg(v)?;
                let l = self.link()?;
                let have = l.call("media.frame", json!({"id": a.id})).await?;
                if !have.is_null() {
                    return Ok(have);
                }
                let m: Media = serde_json::from_value(l.call("media.get", json!({"id": a.id})).await?)?;
                let Some(f) = self.store.file(&m.hash).filter(|_| m.kind == "video") else { return Ok(Value::Null) };
                let Some(j) = media::thumbnail(&self.tool("ffmpeg"), &f.path, m.info.duration, false, 1600).await else {
                    return Ok(Value::Null);
                };
                let b = B64.encode(&j);
                if l.host.lock().user == m.uploader {
                    let _ = l.call("media.frame.set", json!({"id": a.id, "jpeg": b})).await;
                }
                Ok(json!(format!("data:image/jpeg;base64,{b}")))
            }
            // The key is kept by Windows, handed only to the server running on this PC, and never read back out.
            "tmdb.status" => Ok(json!({"hosting": self.host.lock().await.is_some(), "set": self.store.secret("tmdb").is_some()})),
            "tmdb.set" => {
                #[derive(Deserialize)]
                struct A {
                    token: Option<String>,
                }
                let a: A = arg(v)?;
                let t = a.token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
                let g = self.host.lock().await;
                let Some(h) = g.as_ref() else { bail!("Only the PC that hosts can add a key. Turn hosting on first.") };
                if let Some(t) = &t {
                    if t.len() > 1000 || !t.bytes().all(|b| b.is_ascii_graphic()) {
                        bail!("That doesn't look like a TMDB key.");
                    }
                    h.app.catalog.check_token(t).await?;
                }
                self.store.set_secret("tmdb", t.as_deref())?;
                h.app.catalog.set_token(t);
                self.emit(json!({"t":"changed","part":"catalog"}));
                ok()
            }

            "watch.open" => {
                let a: RoomA = arg(v)?;
                self.watch_open(&a.room).await
            }
            "watch.close" => {
                self.watch_close();
                ok()
            }
            "play" => {
                #[derive(Deserialize)]
                struct A {
                    action: String,
                    #[serde(default)]
                    args: Value,
                }
                let a: A = arg(v)?;
                self.control(&a.action, a.args).await
            }
            "player.set" => {
                #[derive(Deserialize)]
                struct A {
                    key: String,
                    value: Value,
                }
                let a: A = arg(v)?;
                self.player_set(&a.key, &a.value).await
            }
            "player.tracks" => Ok(self.tracks()),
            "player.subs" => self.load_subs(v).await,

            "subs.jobs" => Ok(json!(self.subjobs.lock().values().collect::<Vec<_>>())),
            "subs.start" => {
                #[derive(Deserialize)]
                struct A {
                    id: String,
                    #[serde(default)]
                    force: bool,
                }
                let a: A = arg(v)?;
                let m = serde_json::from_value(self.link()?.call("media.get", json!({"id": a.id})).await?)?;
                self.subs_start(m, a.force);
                ok()
            }
            "subs.cancel" => {
                let a: Id = arg(v)?;
                if let Some(c) = self.sub_cancel.lock().get(&a.id) {
                    c.cancel.store(true, SeqCst);
                }
                ok()
            }
            "subs.pause" => {
                #[derive(Deserialize)]
                struct A {
                    id: String,
                    on: bool,
                }
                let a: A = arg(v)?;
                if let Some(c) = self.sub_cancel.lock().get(&a.id) {
                    c.pause.store(a.on, SeqCst);
                }
                ok()
            }
            "subs.cues" => {
                let a: Id = arg(v)?;
                let b = self.link()?.call("sub.get", json!({"id": a.id})).await?;
                let m: Media = serde_json::from_value(self.link()?.call("media.get", json!({"id": b["media"]})).await?)?;
                let raw = b["body"].as_str().unwrap_or("");
                // Edited where people see the lines, not where the file first had them.
                let body = match m.subs.iter().find(|s| s.id == a.id) {
                    Some(t) => timing::apply(&t.format, raw, &t.pieces, t.shift),
                    None => raw.into(),
                };
                let mut c = subs::parse(&body);
                for f in self
                    .store
                    .kv(&format!("flags:{}", a.id))
                    .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
                    .unwrap_or_default()
                {
                    if let Some(x) = f["i"].as_u64().and_then(|i| c.get_mut(i as usize)) {
                        x.flag = f["why"].as_str().map(String::from);
                    }
                }
                Ok(json!({"cues": c, "format": b["format"], "lang": b["lang"], "media": b["media"]}))
            }
            "subs.save" => {
                #[derive(Deserialize)]
                struct A {
                    media: String,
                    lang: String,
                    cues: Vec<subs::Cue>,
                    detail: String,
                }
                let a: A = arg(v)?;
                let mut c = a.cues;
                c.retain(|c| !c.text.trim().is_empty() && c.end > c.start);
                c.sort_by(|a, b| a.start.total_cmp(&b.start));
                if c.is_empty() {
                    bail!("There are no lines to save.");
                }
                self.link()?.call("sub.put", json!({"media": a.media, "lang": a.lang, "format": "srt", "origin": "edited", "detail": a.detail, "flagged": 0, "cues": c.len(), "body": subs::to_srt(&c)})).await
            }
            "intro.find" => {
                let a: RoomA = arg(v)?;
                self.intro_find(&a.room).await
            }
            m if m.starts_with("subs.find") => self.find_call(m, v).await,
            m if m.starts_with("subs.local")
                || m.starts_with("subs.sync")
                || matches!(m, "subs.import" | "subs.time" | "subs.share" | "subs.peek") =>
            {
                self.share_subs(m, v).await
            }
            "subs.export" => {
                #[derive(Deserialize)]
                struct A {
                    id: String,
                    name: String,
                }
                let a: A = arg(v)?;
                let l = self.link()?;
                let b = l.call("sub.get", json!({"id": a.id})).await?;
                let m: Media = serde_json::from_value(l.call("media.get", json!({"id": b["media"]})).await?)?;
                // Saved with the timing people see, in a new file.
                let body = match m.subs.iter().find(|s| s.id == a.id) {
                    Some(t) => timing::apply(&t.format, b["body"].as_str().unwrap_or(""), &t.pieces, t.shift),
                    None => b["body"].as_str().unwrap_or("").into(),
                };
                let d = self.download_dir();
                std::fs::create_dir_all(&d)?;
                let p = d.join(transfer::safe_name(&format!(
                    "{}.{}.{}",
                    a.name,
                    b["lang"].as_str().unwrap_or(""),
                    subs::format_of(b["format"].as_str().unwrap_or(""))
                )));
                subgen::atomic_write(&p, body.as_bytes())?;
                Ok(json!({"path": p}))
            }
            // A picture or table of someone's own year, saved beside their downloads because they pressed the button.
            "recap.save" => {
                #[derive(Deserialize)]
                struct A {
                    name: String,
                    kind: String,
                    data: String,
                }
                let a: A = arg(v)?;
                let b = B64.decode(a.data).context("That file couldn't be read.")?;
                let right = match a.kind.as_str() {
                    "png" => b.starts_with(b"\x89PNG"),
                    "csv" | "json" => std::str::from_utf8(&b).is_ok(),
                    _ => false,
                };
                if !right || b.len() > 20_000_000 {
                    bail!("That file couldn't be read.");
                }
                let d = self.download_dir();
                std::fs::create_dir_all(&d)?;
                let name = transfer::safe_name(&a.name);
                let p = (1..1000)
                    .map(|n| d.join(if n == 1 { format!("{name}.{}", a.kind) } else { format!("{name} ({n}).{}", a.kind) }))
                    .find(|p| !p.exists())
                    .context("There are too many of these in that folder already.")?;
                subgen::atomic_write(&p, &b)?;
                Ok(json!({"path": p}))
            }
            "ai.status" => Ok(self.ai_status().await),
            "ai.diagnose" => Ok(self.ai_diagnose().await),
            "ai.test" => self.ai_test().await,
            "ai.install" => {
                let a: Id = arg(v)?;
                self.install_model(&a.id)?;
                ok()
            }
            "ai.remove" => {
                let a: Id = arg(v)?;
                self.remove_model(&a.id).await?;
                ok()
            }

            "settings.get" => {
                Ok(json!({"settings": self.store.settings(), "download_dir": self.download_dir(), "data_dir": self.dirs.data}))
            }
            "settings.set" => {
                let mut cur = serde_json::to_value(self.store.settings())?;
                for (k, x) in v.as_object().into_iter().flatten() {
                    cur[k] = x.clone();
                }
                let s: Settings = arg(cur)?;
                if s.host_port < 1024 || s.peer_port < 1024 {
                    bail!("Choose a port above 1023.");
                }
                self.store.save_settings(&s)?;
                self.apply_limits();
                if let Some(h) = &*self.host.lock().await {
                    h.set_addrs(self.advertised(h.addr.port()));
                }
                self.emit(json!({"t":"settings"}));
                ok()
            }
            m if m.starts_with("update.") => self.update_call(m, v).await,
            _ => bail!("Unknown method {method}."),
        }
    }

    /// Loads the chosen track(s) into the player: one, or two merged with separate styling.
    async fn load_subs(self: &Arc<Self>, v: Value) -> Result<Value> {
        #[derive(Deserialize)]
        struct T {
            id: String,
            #[serde(default)]
            rev: u32,
            #[serde(default)]
            pieces: Vec<Piece>,
            #[serde(default)]
            shift: f64,
        }
        #[derive(Deserialize)]
        struct A {
            primary: Option<T>,
            secondary: Option<T>,
            #[serde(default)]
            style: subs::Style,
            #[serde(default)]
            second_style: subs::Style,
            #[serde(default)]
            margin: u32,
        }
        let a: A = arg(v)?;
        // A person's own copy may start a little earlier or later than the room's.
        let own = self.play.s.lock().shift;
        // One at a time and in order, so the last choice is the one that stays.
        let _turn = self.sub_turn.lock().await;
        let now = self.play.player.lock().clone();
        let Some(p) = now else { return Ok(json!({})) };
        let ours = || -> Vec<String> {
            let n = p.num("track-list/count").unwrap_or(0.0) as usize;
            let g = |i: usize, k: &str| p.get(&format!("track-list/{i}/{k}"));
            let mine = |i: &usize| g(*i, "type").as_deref() == Some("sub") && g(*i, "external").as_deref() == Some("yes");
            (0..n).filter(mine).filter_map(|i| g(i, "id")).collect()
        };
        let Some(first) = a.primary else {
            p.set("sid", "no")?;
            for id in ours() {
                let _ = p.cmd(&["sub-remove", &id]);
            }
            return Ok(json!({}));
        };
        let dir = self.dirs.cache.join("active-subs");
        std::fs::create_dir_all(&dir)?;
        let (fmt, body) = self.sub_body(&first.id, first.rev).await?;
        let body = timing::apply(&fmt, &body, &first.pieces, first.shift + own);
        let (ext, text) = match a.secondary {
            Some(s) => {
                let (f2, two) = self.sub_body(&s.id, s.rev).await?;
                let two = timing::apply(&f2, &two, &s.pieces, s.shift + own);
                let both = subs::dual(&subs::parse(&body), &subs::parse(&two), &a.style, &a.second_style, a.margin.max(20));
                ("ass".to_string(), both)
            }
            None => (fmt.clone(), subs::for_player(&fmt, &body)),
        };
        let f = dir.join(format!("{}.{ext}", &blake3::hash(text.as_bytes()).to_hex()[..16]));
        subgen::atomic_write(&f, text.as_bytes())?;
        // The new track goes up before the old one comes down, so a small correction doesn't blink.
        let old = ours();
        p.cmd(&["sub-add", &f.to_string_lossy(), "select"])?;
        for id in old {
            let _ = p.cmd(&["sub-remove", &id]);
        }
        Ok(json!({}))
    }
    pub async fn shutdown(&self) {
        if let Some(p) = self.play.player.lock().take() {
            p.quit();
        }
        if let Some((_, t)) = self.link.lock().take() {
            t.abort();
        }
        if let Some(r) = self.host.lock().await.take() {
            r.stop();
        }
        for t in self.transfers.map.lock().values() {
            let _ = self.store.save_transfer(&t.media.hash, &t.save());
        }
    }
}

/// Compile-time check: requests must be movable between runtime threads (no lock held across await).
#[allow(dead_code)]
fn dispatch_is_send(e: &Arc<Engine>) {
    fn check<T: Send>(_: T) {}
    check(e.dispatch("", Value::Null));
}

impl Engine {
    /// Cuts one member's event connections from the host side, as a network failure would.
    #[doc(hidden)]
    pub async fn host_drop_for_test(&self, user: &str) {
        if let Some(r) = &*self.host.lock().await {
            r.drop_connections(user);
        }
    }
}
