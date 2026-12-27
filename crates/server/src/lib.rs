//! Afterlight coordination server: accounts, rooms, chat, presence, playback authority, signalling.
//! It never stores media. It can relay bytes between two members when they cannot reach each other.
pub mod account;
pub mod admin;
pub mod auth;
pub mod catalog;
pub mod claim;
pub mod db;
pub mod gate;
pub mod library;
pub mod private;
pub mod relay;
pub mod rpc;
pub mod together;
pub mod wrapped;
mod ws;

use afterlight_protocol::*;
use anyhow::Result;
use axum::{
    Json, Router,
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Path as P, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use ed25519_dalek::SigningKey;
use futures_util::StreamExt;
use parking_lot::Mutex;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{collections::HashMap, net::SocketAddr, path::Path, sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot};

pub type Tx = mpsc::Sender<Arc<str>>;

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
impl ApiError {
    pub fn bad(m: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, m.into())
    }
    /// Deliberately identical for "does not exist" and "you are not a member".
    pub fn hidden() -> Self {
        Self(StatusCode::NOT_FOUND, "That room or item isn't available to you.".into())
    }
    pub fn denied(what: &str) -> Self {
        Self(StatusCode::FORBIDDEN, format!("Your role in this room can't {what}."))
    }
}
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
            return Self::hidden();
        }
        tracing::error!("database: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "The host couldn't save that. Its log has the details.".into())
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
pub type R<T> = Result<T, ApiError>;

/// Who is asking, by which session, and from where.
#[derive(Clone)]
pub struct Who {
    pub user: String,
    pub session: String,
    pub from: account::From,
}
pub(crate) struct Conn {
    pub id: u64,
    pub session: String,
    pub from: String,
    pub tx: Tx,
    pub room: Option<String>,
    pub endpoint: Option<Endpoint>,
    pub net: Option<Net>,
    /// Bytes it fetched from others directly and through this PC in its last report.
    pub flow: (u64, u64),
}
#[derive(Default, Clone)]
pub(crate) struct Seat {
    pub ready: Ready,
    pub progress: f64,
    pub voice: bool,
    pub muted: bool,
    pub deafened: bool,
    pub watch: Watching,
    /// Has been ready for the current film. Only then can this person's buffering hold the room.
    pub primed: bool,
}
/// A download as its owner last described it.
#[derive(Clone)]
pub(crate) struct Keeping {
    pub seen: std::time::Instant,
    pub done: f64,
    pub speed: f64,
}
#[derive(Default)]
pub(crate) struct Live {
    pub conns: HashMap<String, Vec<Conn>>,
    pub seats: HashMap<(String, String), Seat>,
    /// People whose connection dropped, and when.
    pub lost: HashMap<(String, String), i64>,
    /// Downloads going on, by media and user.
    pub keeping: HashMap<(String, String), Keeping>,
    pub relays: HashMap<String, (String, oneshot::Sender<Body>)>,
    /// Films passing through this PC now: who receives each, and what ends it when dropped.
    pub flows: HashMap<String, (String, oneshot::Sender<()>, std::time::Instant)>,
    pub next_conn: u64,
}
pub struct Inner {
    pub(crate) db: Mutex<Connection>,
    pub(crate) live: Mutex<Live>,
    pub(crate) limiter: Mutex<auth::Limiter>,
    pub(crate) key: SigningKey,
    /// How many passwords are checked at the same time.
    pub(crate) door: tokio::sync::Semaphore,
    /// The same for people who are signed in, so that a crowd at the door never holds them up.
    pub(crate) inside: tokio::sync::Semaphore,
    pub(crate) wrong: Mutex<account::Wrong>,
    pub gate: gate::Gate,
    /// Locks the secrets of two-step sign-in in the database.
    pub(crate) seal: [u8; 32],
    /// Known only to the app this server runs inside. It shows that a request comes from there, which an address can't.
    pub(crate) here: String,
    pub(crate) setup: Mutex<claim::Setup>,
    /// Runs by itself, away from its owner's PC. Then the owner needs two-step sign-in, and apps have to be recent.
    pub(crate) standalone: bool,
    pub relay: relay::Relay,
    pub catalog: catalog::Catalog,
    /// Where members can reach this host, as far as its owner allows.
    pub addrs: Mutex<Vec<String>>,
    /// Names for this host beside its numbers, such as one from Tailscale.
    pub names: Mutex<Vec<String>>,
}
pub type App = Arc<Inner>;
#[cfg(test)]
pub(crate) fn test_app() -> App {
    Arc::new(Inner {
        door: tokio::sync::Semaphore::new(3),
        inside: tokio::sync::Semaphore::new(3),
        wrong: Default::default(),
        gate: Default::default(),
        seal: [1; 32],
        here: "here".into(),
        addrs: Default::default(),
        db: Mutex::new(db::open(None).unwrap()),
        live: Default::default(),
        limiter: Default::default(),
        key: auth::signing_key(),
        setup: Mutex::new(claim::Setup::fixed("SETUP")),
        standalone: false,
        relay: Default::default(),
        names: Default::default(),
        catalog: Default::default(),
    })
}
#[cfg(test)]
pub(crate) fn test_from() -> account::From {
    account::From { ip: [127, 0, 0, 1].into(), here: false }
}

impl Inner {
    pub(crate) fn send(&self, user: &str, ev: &Value) {
        let s: Arc<str> = ev.to_string().into();
        if let Some(cs) = self.live.lock().conns.get_mut(user) {
            cs.retain(|c| c.tx.try_send(s.clone()).is_ok());
        }
    }
    pub(crate) fn members(&self, room: &str) -> Vec<String> {
        let db = self.db.lock();
        let mut q = db.prepare_cached("SELECT user FROM members WHERE room=?").unwrap();

        q.query_map([room], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default()
    }
    /// A slow client's bounded queue filling up drops that connection; it reconnects and resyncs.
    pub(crate) fn broadcast(&self, room: &str, ev: Value) {
        let users = self.members(room);
        let s: Arc<str> = ev.to_string().into();
        let mut l = self.live.lock();
        for u in users {
            if let Some(cs) = l.conns.get_mut(&u) {
                cs.retain(|c| c.tx.try_send(s.clone()).is_ok());
            }
        }
    }
    pub(crate) fn changed(&self, room: &str, part: &str) {
        self.broadcast(room, json!({"t":"changed","room":room,"part":part}));
    }
    pub(crate) fn online(&self, user: &str) -> bool {
        self.live.lock().conns.get(user).is_some_and(|c| !c.is_empty())
    }
    pub(crate) fn from(&self, h: &HeaderMap, ip: SocketAddr) -> account::From {
        let told = h.get(HERE).map(|v| v.as_bytes()).unwrap_or(b"");
        let here = !self.here.is_empty() && sha256_hex(told) == sha256_hex(self.here.as_bytes());
        account::From { ip: ip.ip(), here: here && ip.ip().to_canonical().is_loopback() }
    }
    pub(crate) fn user_of(self: &Arc<Self>, h: &HeaderMap, ip: SocketAddr) -> R<Who> {
        let who = self.signed_in(h, ip)?;
        account::settled(self, &who.user)?;
        Ok(who)
    }
    /// The same for an owner who still has to turn on two-step sign-in. Only what that takes may use it.
    fn signed_in(self: &Arc<Self>, h: &HeaderMap, ip: SocketAddr) -> R<Who> {
        let t = h
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(ApiError(StatusCode::UNAUTHORIZED, "Sign in first.".into()))?;
        let found = account::session(&self.db.lock(), &auth::token_hash(t), &self.from(h, ip))?;
        match found {
            account::Token::Good(who) => Ok(who),
            account::Token::Copied(id) => account::end_copied(self, &id),
        }
    }
    /// Closes open connections and lets their rooms know. Whoever may, connects again.
    pub(crate) fn hang_up(self: &Arc<Self>, which: impl Fn(&str, &str) -> bool) {
        let mut left = vec![];
        for (u, l) in self.live.lock().conns.iter_mut() {
            l.retain(|c| {
                let go = which(u, &c.session);
                if go {
                    left.push((u.clone(), c.room.clone()));
                }
                !go
            });
        }
        for (u, room) in left {
            if let Some(r) = room {
                rpc::left_room(self, &u, &r, false);
            }
            rpc::presence(self, &u);
        }
    }
    pub(crate) fn connected_from(&self) -> Vec<(String, String)> {
        self.live.lock().conns.iter().flat_map(|(u, l)| l.iter().map(|c| (u.clone(), c.from.clone()))).collect()
    }
}
/// Carries the secret that only the app on the host's own PC has.
pub const HERE: &str = "x-afterlight-here";

/// Says which edition of the rules an app follows, on every request and every answer.
pub const WIRE_HEADER: &str = "x-afterlight-wire";
pub fn wire_of(h: &HeaderMap) -> u32 {
    h.get(WIRE_HEADER).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(1)
}
/// Nothing is served to an app from before these protections, whatever it asks for. An app that lies about its edition
/// gains nothing by it: every rule is still checked here.
pub fn only_current(r: Router) -> Router {
    only_from(r, afterlight_protocol::OLDEST)
}
fn only_from(r: Router, oldest: u32) -> Router {
    let look = move |q: axum::extract::Request, next: axum::middleware::Next| async move {
        let mut a = if wire_of(q.headers()) < oldest {
            // Version 0.5 shows this sentence as it is.
            let t = "This host needs a newer version of Afterlight Cinema. Update the app on this PC, then try again.";
            (StatusCode::UPGRADE_REQUIRED, Json(json!({"error": t}))).into_response()
        } else {
            next.run(q).await
        };
        a.headers_mut().insert(WIRE_HEADER, afterlight_protocol::WIRE.into());
        a
    };
    r.layer(axum::middleware::from_fn(look))
}

async fn api(
    State(app): State<App>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    P(method): P<String>,
    h: HeaderMap,
    body: Body,
) -> R<Json<Value>> {
    use afterlight_protocol::request::{MAX_REQUEST_BYTES, MAX_SIGN_IN_BYTES, parse_params, valid_method};
    if !valid_method(&method) {
        return Err(ApiError::bad("Invalid request."));
    }
    let read = async |body: Body, most: usize, secs: u64| -> R<Value> {
        let b = tokio::time::timeout(Duration::from_secs(secs), axum::body::to_bytes(body, most)).await;
        let b = b.map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "That took too long to arrive.".into()))?;
        let b = b.map_err(|_| ApiError::bad("That's too large to send."))?;
        parse_params(&b, most).ok_or_else(|| ApiError::bad("Invalid request."))
    };
    if matches!(method.as_str(), "register" | "login") {
        // Whoever isn't signed in gets little room, and little of this PC's time.
        let v = read(body, MAX_SIGN_IN_BYTES, 15).await?;
        // Per account when signing in, so guessing one password is slow without locking out a household.
        let (from, net) = (app.from(&h, ip), account::network(ip.ip()));
        let (key, burst) = if method == "login" {
            let name: String = v["username"].as_str().unwrap_or("").to_lowercase().chars().take(40).collect();
            (format!("login:{net}:{name}"), 8.0)
        } else {
            (format!("register:{net}"), 30.0)
        };
        let ok = {
            let mut l = app.limiter.lock();
            // By address first: names are the caller's to invent, and each one is remembered for a while.
            l.allow(&format!("door:{net}"), 60.0, 0.5) && l.allow(&key, burst, 0.1)
        };
        if !ok {
            return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a minute and try again.".into()));
        }
        // Checking a password is slow and takes memory on purpose, so only a few happen at once.
        let _turn = app.door.acquire().await;
        let a = app.clone();
        return tokio::task::spawn_blocking(move || {
            if method == "register" { rpc::register(&a, &from, v) } else { account::login(&a, &from, v) }
        })
        .await
        .unwrap()
        .map(Json);
    }
    let who = if account::before_two(&method) { app.signed_in(&h, ip)? } else { app.user_of(&h, ip)? };
    let user = who.user.clone();
    if !app.limiter.lock().allow(&user, 120.0, 40.0) {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "Slow down a little.".into()));
    }
    let v = read(body, MAX_REQUEST_BYTES, 120).await?;
    // Anything that may ask a film database first is asynchronous; the rest is quick local work.
    if method.starts_with("cat.") || method == "lib.save" {
        return catalog::call(&app, &user, &method, v).await.map(Json);
    }
    let a = app.clone();
    let _turn = if account::slow(&method) { Some(a.inside.acquire().await) } else { None };
    tokio::task::spawn_blocking(move || {
        if account::is_ours(&method) { account::call(&app, &who, &method, v) } else { rpc::call(&app, &user, &method, v) }
    })
    .await
    .unwrap()
    .map(Json)
}

/// Downloader side of a relay: asks the source to push the requested range, then pipes it through.
async fn relay_down(
    State(app): State<App>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    P((media, source)): P<(String, String)>,
    h: HeaderMap,
) -> R<Response> {
    let who = app.user_of(&h, ip)?;
    let user = who.user;
    let keep = h.get("x-afterlight-keep").and_then(|v| v.to_str().ok()).map(|v| v == "1");
    let need = h.get("x-afterlight-need").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u8>().ok()).unwrap_or(1);
    let (hash, ticket) = rpc::ticket(&app, &user, &media, keep)?.map_err(|h| ApiError(StatusCode::FORBIDDEN, h.note().into()))?;
    let range = h.get(header::RANGE).and_then(|v| v.to_str().ok()).unwrap_or("bytes=0-").to_string();
    if range.len() > 60 {
        return Err(ApiError::bad("Invalid request."));
    }
    // One piece of a lower quality instead of the file's own bytes, such as `720/12`.
    let part = h.get("x-afterlight-part").and_then(|v| v.to_str().ok()).unwrap_or("");
    if part.len() > 20 || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/') {
        return Err(ApiError::bad("Invalid request."));
    }
    let owns: bool = rpc::sources(&app.db.lock(), &media)?.contains(&source);
    if !owns || !app.online(&source) {
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "That source is offline.".into()));
    }
    let ((tx, rx), (stop, stopped)) = (oneshot::channel(), oneshot::channel::<()>());
    let id = auth::random_id();
    {
        let mut l = app.live.lock();
        let mine = l.flows.values().filter(|f| f.0 == user).count();
        if mine >= RELAYS_EACH || l.flows.len() >= RELAYS {
            return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "Too much is being passed on at once. Try again soon.".into()));
        }
        l.flows.insert(id.clone(), (user.clone(), stop, std::time::Instant::now()));
        l.relays.insert(id.clone(), (source.clone(), tx));
    }
    // Gives the place back however this ends, also when the downloader hangs up while waiting.
    let flow = Flow(app.clone(), id.clone());
    app.send(&source, &json!({"t":"relay","id":id,"ticket":ticket,"hash":hash,"range":range,"need":need,"part":part}));
    match tokio::time::timeout(Duration::from_secs(if part.is_empty() { 12 } else { 45 }), rx).await {
        Ok(Ok(body)) => {
            // One piece at a time, and the next is only taken once this one is gone, so a film never piles up here.
            let from = Box::pin(body.into_data_stream().take_until(stopped));
            let s = futures_util::stream::unfold((from, flow, RELAY_MOST), async |(mut from, flow, left)| {
                let end = || std::io::Error::other("the sender stopped");
                let b = match tokio::time::timeout(relay::QUIET, from.next()).await {
                    Ok(Some(Ok(b))) => b,
                    Ok(None) => return None,
                    Ok(Some(Err(_))) | Err(_) => {
                        flow.0.relay.ended.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        return Some((Err(end()), (from, flow, 0)));
                    }
                };
                let left = left.checked_sub(b.len()).filter(|l| *l > 0)?;
                if let Some(t) = flow.0.relay.turn(b.len()) {
                    tokio::time::sleep_until(t.into()).await;
                }
                if let Some(f) = flow.0.live.lock().flows.get_mut(&flow.1) {
                    f.2 = std::time::Instant::now();
                }
                Some((Ok(b), (from, flow, left)))
            });
            Ok((StatusCode::PARTIAL_CONTENT, Body::from_stream(s)).into_response())
        }
        _ => Err(ApiError(StatusCode::GATEWAY_TIMEOUT, "The source didn't answer.".into())),
    }
}
/// Whoever stopped taking what they asked for loses the place, so a few of them can't keep everyone else out.
fn unstick(app: &App) {
    let mut l = app.live.lock();
    let before = l.flows.len();
    l.flows.retain(|_, f| f.2.elapsed() < relay::STUCK);
    app.relay.ended.fetch_add((before - l.flows.len()) as u64, std::sync::atomic::Ordering::Relaxed);
}
/// Apps ask for a film four megabytes at a time, a few pieces at once.
const RELAYS_EACH: usize = 24;
const RELAYS: usize = 128;
/// The most one relayed answer may carry: more than any piece, far less than a film.
const RELAY_MOST: usize = 72 << 20;
struct Flow(App, String);
impl Drop for Flow {
    fn drop(&mut self) {
        let mut l = self.0.live.lock();
        l.flows.remove(&self.1);
        l.relays.remove(&self.1);
    }
}
async fn relay_up(
    State(app): State<App>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    P(id): P<String>,
    h: HeaderMap,
    body: Body,
) -> R<StatusCode> {
    let who = app.user_of(&h, ip)?;
    let user = who.user;
    let tx = {
        let mut l = app.live.lock();
        // Only the member who was asked may answer.
        if l.relays.get(&id).is_none_or(|r| r.0 != user) {
            return Err(ApiError::hidden());
        }
        l.relays.remove(&id).unwrap().1
    };
    let (done_tx, done_rx) = oneshot::channel::<()>();
    let guard = Guard(Some(done_tx));
    let s = body.into_data_stream().map(move |x| {
        let _ = &guard;
        x
    });
    tx.send(Body::from_stream(s)).map_err(|_| ApiError::hidden())?;
    let _ = done_rx.await; // keep the upload open until the downloader has drained or left
    Ok(StatusCode::NO_CONTENT)
}
struct Guard(Option<oneshot::Sender<()>>);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(t) = self.0.take() {
            let _ = t.send(());
        }
    }
}

/// Up to 4 MB of noise for measuring a connection. Members only, and not often.
async fn speed(State(app): State<App>, ConnectInfo(ip): ConnectInfo<SocketAddr>, h: HeaderMap) -> R<Response> {
    let who = app.user_of(&h, ip)?;
    let user = who.user;
    if !app.limiter.lock().allow(&format!("speed:{user}"), 2.0, 0.1) {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "Just measured. Try again in a few seconds.".into()));
    }
    let mut x = now_ms() as u64 | 1;
    let noise: Vec<u8> = (0..32 * 1024)
        .flat_map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x.to_le_bytes()
        })
        .collect();
    let piece = axum::body::Bytes::from(noise);
    let s = futures_util::stream::iter((0..16).map(move |_| Ok::<_, std::io::Error>(piece.clone())));
    Ok(Body::from_stream(s).into_response())
}

pub struct Running {
    /// The first address, which on a person's own PC is the one only that PC can reach.
    pub addr: SocketAddr,
    pub fingerprint: String,
    pub setup_code: String,
    pub app: App,
    pub(crate) dir: std::path::PathBuf,
    doors: gate::Doors,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}
impl Running {
    pub fn stop(&self) {
        self.doors.close();
        for t in &self.tasks {
            t.abort();
        }
        let mut l = self.app.live.lock();
        l.conns.clear();
        l.flows.clear();
        l.relays.clear();
    }
    /// Takes back every session, invitation and ticket, then closes. The next start makes a new signing key.
    pub fn stop_everything(&self, dir: &Path) -> Result<()> {
        // Closed first: nobody slips in while the rest is taken back, and a failure below leaves nothing open.
        self.doors.close();
        let r = account::stop_everything(&self.app).map_err(|e| anyhow::anyhow!(e.1));
        let k = std::fs::remove_file(dir.join("ticket.key"));
        self.stop();
        r?;
        Ok(k?)
    }
    /// Every address it listens on, with the one only this PC can use.
    pub fn doors(&self) -> Vec<SocketAddr> {
        self.doors.list()
    }
    /// Opens and closes addresses until exactly these are open, each only to the networks named with it.
    /// One that can't be opened stays closed and is returned.
    pub fn listen(&self, want: &[(SocketAddr, Vec<gate::Net>)]) -> Vec<(SocketAddr, String)> {
        self.doors.set(self.addr, want)
    }
    /// Resolves once every address closed so far is really shut.
    pub fn gone(&self) -> gate::Gone {
        self.doors.gone()
    }
    /// Whether the host's own account has two-step sign-in. Recommended, since others can reach the sign-in.
    pub fn owner_two(&self) -> bool {
        account::owner_two(&self.app.db.lock())
    }
    /// Whether nobody has an account here yet, so that whoever has the setup code becomes the owner.
    pub fn unclaimed(&self) -> bool {
        self.app.db.lock().query_row("SELECT count(*)=0 FROM users", [], |r| r.get(0)).unwrap_or(false)
    }
    /// Puts everything into the one database file, so that a copy of the folder made after stopping is complete.
    pub fn save(&self) -> Result<()> {
        Ok(self.app.db.lock().query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?)
    }
    /// Keeps the database file as it is while somebody copies it; everything new goes to the file beside it, and a
    /// copy of both is complete at any moment. It ends by itself after a quarter of an hour.
    pub fn still(&self, on: bool) -> Result<()> {
        static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let turn = TURN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        self.app.db.lock().pragma_update(None, "wal_autocheckpoint", 0)?;
        self.save()?;
        if on {
            let app = self.app.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(15 * 60)).await;
                if TURN.load(std::sync::atomic::Ordering::SeqCst) == turn {
                    let _ = app.db.lock().pragma_update(None, "wal_autocheckpoint", 1000);
                }
            });
        } else {
            self.app.db.lock().pragma_update(None, "wal_autocheckpoint", 1000)?;
        }
        Ok(())
    }
    pub fn drop_connections(&self, user: &str) {
        if let Some(v) = self.app.live.lock().conns.get_mut(user) {
            v.clear();
        }
    }
    /// Where this host can be reached. People already connected learn about changes, so an old invitation
    /// keeps working after the host's network changes.
    pub fn set_addrs(&self, addrs: Vec<String>) {
        if *self.app.addrs.lock() == addrs {
            return;
        }
        *self.app.addrs.lock() = addrs.clone();
        let l: Vec<String> = self.connected();
        for u in l {
            self.app.send(&u, &json!({"t":"addrs","addrs":addrs}));
        }
    }
    pub fn connected(&self) -> Vec<String> {
        self.app.live.lock().conns.iter().filter(|c| !c.1.is_empty()).map(|c| c.0.clone()).collect()
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.stop()
    }
}

/// Loads or creates a self-signed identity. Clients authenticate it by fingerprint, not by a public CA.
#[allow(deprecated)] // ring is chosen for a simpler Windows cross-build
pub fn identity(dir: Option<&Path>, name: &str) -> Result<(rustls::ServerConfig, String)> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let load = |d: &Path| -> Option<(Vec<u8>, Vec<u8>)> {
        Some((std::fs::read(d.join(format!("{name}.crt"))).ok()?, std::fs::read(d.join(format!("{name}.key"))).ok()?))
    };
    let (crt, key) = match dir.and_then(load) {
        Some(x) => x,
        None => {
            let c = rcgen::generate_simple_self_signed(vec!["afterlight.local".to_string()])?;
            let pair = (c.cert.der().to_vec(), c.key_pair.serialize_der());
            if let Some(d) = dir {
                std::fs::create_dir_all(d)?;
                std::fs::write(d.join(format!("{name}.crt")), &pair.0)?;
                write_private(&d.join(format!("{name}.key")), &pair.1)?;
            }
            pair
        }
    };
    let fp = sha256_hex(&crt);
    let mut cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![crt.into()], rustls::pki_types::PrivatePkcs8KeyDer::from(key).into())?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok((cfg, fp))
}
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}
/// Readable by this person only, from its first moment. On Windows the profile folder already sees to that.
pub fn write_private(p: &Path, b: &[u8]) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        // Run under an account of its own, the program that looks after it still has to read these for a backup. It
        // then prepares the folder so that nobody else belongs to the group.
        let shared = std::env::var_os("AFTERLIGHT_SHARE").is_some_and(|v| v == "group");
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, if shared { 0o640 } else { 0o600 });
    }
    std::io::Write::write_all(&mut o.open(p)?, b)
}

/// Closes connections that never finish asking. Longer than our own apps keep an idle one.
/// Our apps only speak HTTP/1.1, so nothing else is understood here.
pub fn hang_up_on_silence(b: &mut hyper_util::server::conn::auto::Builder<hyper_util::rt::TokioExecutor>) {
    *b = hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new()).http1_only();
    b.http1().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(Duration::from_secs(120));
}

#[derive(Default)]
pub struct Options {
    /// Known only to the program that starts the server. Without one, nobody counts as being on the host's own PC.
    pub here: String,
    /// Locks secrets in the database. Without one, a key file beside it does.
    pub seal: Option<[u8; 32]>,
    /// It runs by itself: see `Inner::standalone`.
    pub standalone: bool,
    /// Listens nowhere until `Running::listen` says where. The address only names the port.
    pub closed: bool,
}
/// Who may reach a standalone server is decided by the address it is given.
pub async fn start(dir: Option<&Path>, addr: SocketAddr) -> Result<Running> {
    let r = start_with(dir, addr, Options { standalone: true, ..Default::default() }).await?;
    r.app.gate.allow_any(gate::everyone());
    Ok(r)
}
fn private_key(at: Option<std::path::PathBuf>) -> Result<[u8; 32]> {
    if let Some(p) = at.as_ref().filter(|p| p.exists()) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        return std::fs::read(p)?.try_into().map_err(|_| anyhow::anyhow!("{name} is damaged"));
    }
    let k = auth::signing_key().to_bytes();
    if let Some(p) = at {
        write_private(&p, &k)?;
    }
    Ok(k)
}
pub async fn start_with(dir: Option<&Path>, addr: SocketAddr, o: Options) -> Result<Running> {
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    let (tls, fingerprint) = identity(dir, "server")?;
    let key = SigningKey::from_bytes(&private_key(dir.map(|d| d.join("ticket.key")))?);
    let seal = match o.seal {
        Some(k) => k,
        None => private_key(dir.map(|d| d.join("seal.key")))?,
    };
    let db = db::open(dir.map(|d| d.join("server.db")).as_deref())?;
    if o.standalone {
        // Better to stop here than to go on writing into it, and to copy the damage into every backup.
        let sound: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        anyhow::ensure!(sound == "ok", "the database is damaged ({sound}). Restore a backup of the data folder");
    }
    let app: App = Arc::new(Inner {
        db: Mutex::new(db),
        live: Default::default(),
        limiter: Default::default(),
        key,
        door: tokio::sync::Semaphore::new(3),
        inside: tokio::sync::Semaphore::new(3),
        wrong: Default::default(),
        gate: Default::default(),
        seal,
        here: o.here,
        setup: Mutex::new(claim::Setup::new(o.standalone.then_some(claim::LIFE))),
        standalone: o.standalone,
        relay: Default::default(),
        names: Default::default(),
        catalog: Default::default(),
        addrs: Default::default(),
    });
    let router = Router::new()
        .route("/api/{method}", post(api))
        .route("/speed", get(speed))
        .route("/ws", get(ws::upgrade))
        .route("/relay/{media}/{source}", get(relay_down))
        .route("/relay-up/{id}", post(relay_up).layer(DefaultBodyLimit::disable()))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(app.clone());
    let doors = gate::Doors::new(
        tls,
        app.gate.clone(),
        if o.standalone { only_from(router, afterlight_protocol::WIRE) } else { only_current(router) },
    );
    let addr = if o.closed { addr } else { doors.first(addr)? };
    let a = app.clone();
    let t2 = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(600)).await;
            rpc::cleanup(&a);
            account::cleanup(&a.db.lock());
            catalog::cleanup(&a);
        }
    });
    let a = app.clone();
    let t3 = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            unstick(&a);
        }
    });
    let setup_code = app.setup.lock().view().map(|x| x.0.to_string()).unwrap_or_default();
    let dir = dir.map(Path::to_path_buf).unwrap_or_default();
    Ok(Running { addr, fingerprint, setup_code, app, dir, doors, tasks: vec![t2, t3] })
}
