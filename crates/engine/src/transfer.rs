//! One chunked transfer core serves all three viewing modes. A "stream" fetches ahead of the
//! playhead into a bounded cache; a "download" fetches everything; both can be watched meanwhile
//! through a loopback URL. Every chunk is checked against the BLAKE3 manifest before use.
use crate::{Engine, net::Link, store::Row, tls};
use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Path as P, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use bytes::Bytes;
use futures_util::{Stream, StreamExt, stream};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, Semaphore};

const WORKERS: usize = 3;
/// Streaming stays this many chunks (192 MB) ahead of the playhead.
const AHEAD: usize = 48;
/// And this many behind it (64 MB) when the disk can't hold everything.
const BEHIND: usize = 16;
/// Free space needed for that, with room to spare.
const WINDOW: u64 = 1_000_000_000;

#[cfg(unix)]
fn read_at(f: &File, b: &mut [u8], o: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, b, o)
}
#[cfg(unix)]
fn write_at(f: &File, b: &[u8], o: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, b, o)
}
#[cfg(windows)]
fn read_at(f: &File, mut b: &mut [u8], mut o: u64) -> std::io::Result<()> {
    while !b.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, b, o)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        b = &mut b[n..];
        o += n as u64;
    }
    Ok(())
}
#[cfg(windows)]
fn write_at(f: &File, mut b: &[u8], mut o: u64) -> std::io::Result<()> {
    while !b.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, b, o)?;
        b = &b[n..];
        o += n as u64;
    }
    Ok(())
}
/// Without this, NTFS zero-fills the whole gap when a seek writes far into a new file.
fn make_sparse(_f: &File) {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawHandle;
        let mut n = 0u32;
        windows_sys::Win32::System::IO::DeviceIoControl(
            _f.as_raw_handle() as _,
            windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut n,
            std::ptr::null_mut(),
        );
    }
}

/// Gives watched parts of the disk back while a stream moves on. Only ever used on the cache's own files.
fn punch(_f: &File, _from: u64, _len: u64) {
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::fd::AsRawFd;
        libc::fallocate(
            _f.as_raw_fd(),
            libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE,
            _from as libc::off_t,
            _len as libc::off_t,
        );
    }
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawHandle;
        let (range, mut n) = ([_from as i64, (_from + _len) as i64], 0u32);
        windows_sys::Win32::System::IO::DeviceIoControl(
            _f.as_raw_handle() as _,
            windows_sys::Win32::System::Ioctl::FSCTL_SET_ZERO_DATA,
            range.as_ptr() as _,
            16,
            std::ptr::null_mut(),
            0,
            &mut n,
            std::ptr::null_mut(),
        );
    }
}

/// How badly a piece is needed. Sources send lower numbers first.
pub const NOW: usize = 0; // a player is waiting for it
pub const SOON: usize = 1; // it will be on screen within half a minute
pub const LATER: usize = 2; // everything else, downloads included

/// Upload order: while anything urgent is on its way out, the rest slows to a trickle that keeps
/// connections alive without getting in the way.
#[derive(Default)]
pub struct Order {
    busy: [std::sync::atomic::AtomicUsize; 3],
    trickle: tokio::sync::Mutex<()>,
}
const TRICKLE: usize = 64 * 1024;
impl Order {
    fn behind(&self, need: usize) -> bool {
        self.busy[..need].iter().any(|n| n.load(SeqCst) > 0)
    }
    /// Waits for its turn and says how much may be sent.
    async fn turn(&self, need: usize, want: usize) -> usize {
        if !self.behind(need) {
            return want;
        }
        let _one = self.trickle.lock().await;
        for _ in 0..10 {
            if !self.behind(need) {
                return want;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        want.min(TRICKLE)
    }
}
/// What one person is taking from this PC.
pub struct Upload {
    pub name: String,
    /// Picture height, when a lower quality is being sent.
    pub height: Option<u32>,
    pub hash: String,
    pub need: usize,
    pub keep: bool,
    live: usize,
    bytes: u64,
    meter: (Instant, u64, f64),
}

/// Shared byte budget. 0 means unlimited.
#[derive(Default)]
pub struct Throttle {
    kbps: AtomicU64,
    next: Mutex<Option<Instant>>,
    pub total: AtomicU64,
}
impl Throttle {
    pub fn set(&self, kbps: u32) {
        self.kbps.store(kbps as u64, SeqCst);
        *self.next.lock() = None;
    }
    pub async fn take(&self, bytes: usize) {
        self.total.fetch_add(bytes as u64, SeqCst);
        let k = self.kbps.load(SeqCst);
        if k == 0 {
            return;
        }
        let until = {
            let mut n = self.next.lock();
            let now = Instant::now();
            let start = n.unwrap_or(now).max(now);
            *n = Some(start + Duration::from_secs_f64(bytes as f64 * 8.0 / (k as f64 * 1000.0)));
            start
        };
        tokio::time::sleep_until(until.into()).await;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Stream,
    Download,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status {
    Queued,
    Active,
    Waiting,
    Paused,
    Verifying,
    Done,
    Failed,
}
impl Status {
    fn s(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Active => "active",
            Status::Waiting => "waiting",
            Status::Paused => "paused",
            Status::Verifying => "verifying",
            Status::Done => "done",
            Status::Failed => "failed",
        }
    }
}

pub struct Transfer {
    pub media: Media,
    host: String,
    pub kind: Mutex<Kind>,
    /// Too big for the disk or the cache: only the part around the playhead is kept.
    window: AtomicBool,
    dest: Mutex<PathBuf>,
    part: PathBuf,
    file: Mutex<Option<Arc<File>>>,
    manifest: Vec<[u8; 32]>,
    st: Mutex<St>,
    /// Bytes received, finished pieces or not.
    flow: AtomicU64,
    wake: Notify,
    changed: Notify,
    running: AtomicBool,
    sources: Mutex<Option<(Instant, Value)>>,
    /// Permission to stream while the download itself has to wait.
    lent: Mutex<Option<(Instant, Value)>>,
    pub created: i64,
    pub priority: AtomicI64,
}
struct St {
    have: Vec<bool>,
    busy: HashSet<usize>,
    wants: BTreeMap<usize, u32>,
    cursor: usize,
    watched: bool,
    buffered: f64,
    status: Status,
    error: Option<String>,
    route: String,
    /// Why the host isn't handing it out: asked | denied | paused | full | off | update.
    hold: String,
    bytes: u64,
    meter: (Instant, u64, f64),
    rejected: u32,
    /// When a stream that can't keep up last made us look for a better path.
    looked: Option<Instant>,
}

impl Transfer {
    fn len(&self, i: usize) -> u64 {
        (self.media.size - i as u64 * CHUNK).min(CHUNK)
    }
    pub fn status(&self) -> Status {
        self.st.lock().status
    }
    fn set(&self, s: Status, e: Option<String>) {
        {
            let mut st = self.st.lock();
            st.status = s;
            st.error = e;
        }
        self.changed.notify_waiters();
        self.wake.notify_waiters();
    }
    /// Slower than the film itself. True at most once in three minutes.
    fn short(&self) -> bool {
        let mut s = self.st.lock();
        let rate = self.media.size as f64 / self.media.info.duration.max(1.0);
        let yes = s.meter.2 > 0.0 && s.meter.2 < rate && s.looked.is_none_or(|t| t.elapsed().as_secs() > 180);
        if yes {
            s.looked = Some(Instant::now());
        }
        yes
    }
    /// Whether a player is blocked right now.
    fn hungry(&self) -> bool {
        let s = self.st.lock();
        s.wants.keys().any(|i| !s.have[*i] && self.urgency(&s, *i) == NOW)
    }
    pub fn progress(&self) -> f64 {
        let s = self.st.lock();
        s.bytes as f64 / self.media.size as f64
    }
    pub fn nudge(&self) {
        *self.sources.lock() = None;
        *self.lent.lock() = None;
        self.wake.notify_waiters();
    }
    pub fn save(&self) -> Row {
        self.row()
    }
    fn complete(&self) -> bool {
        self.st.lock().have.iter().all(|x| *x)
    }
    /// How soon a chunk will be on screen. A player reads far ahead of the picture, so being asked for isn't
    /// enough to be urgent: what counts is how much it still has in hand.
    fn urgency(&self, s: &St, i: usize) -> usize {
        let wanted = s.wants.contains_key(&i);
        if !wanted && !s.watched && *self.kind.lock() == Kind::Download {
            return LATER;
        }
        let long = CHUNK as f64 / (self.media.size as f64 / self.media.info.duration.max(1.0));
        let left = match i.checked_sub(s.cursor) {
            Some(n) => s.buffered + n as f64 * long,
            None if wanted => 0.0,
            None => return LATER,
        };
        match left {
            x if x < 10.0 && wanted => NOW,
            x if x < 30.0 => SOON,
            _ => LATER,
        }
    }
    /// Told several times a second while someone watches: seconds the player has ready after the picture.
    pub fn buffered(&self, secs: f64) {
        self.st.lock().buffered = secs;
    }
    /// How much of what comes next is already here, in seconds of film.
    pub fn ahead(&self) -> f64 {
        let s = self.st.lock();
        let n = s.have[s.cursor.min(s.have.len() - 1)..].iter().take_while(|x| **x).count();
        n as f64 * CHUNK as f64 / (self.media.size as f64 / self.media.info.duration.max(1.0))
    }
    /// Next chunk: something a player is blocked on, then ahead of the playhead, then the rest.
    fn pick(&self) -> Option<(usize, usize)> {
        let mut s = self.st.lock();
        let free = |s: &St, i: usize| !s.have[i] && !s.busy.contains(&i);
        let n = s.have.len();
        let c = s.cursor.min(n - 1);
        // Most films keep their index at the very end, and players ask for it right after the beginning.
        let index = (s.watched && s.cursor <= 1 && !free(&s, 0) && free(&s, n - 1)).then_some(n - 1);
        let i = index.or_else(|| s.wants.keys().copied().find(|i| free(&s, *i))).or_else(|| match *self.kind.lock() {
            Kind::Stream => (c..n.min(c + AHEAD)).find(|i| free(&s, *i)),
            Kind::Download => (c..n).chain(0..c).find(|i| free(&s, *i)),
        })?;
        s.busy.insert(i);
        let need = if index == Some(i) { NOW } else { self.urgency(&s, i) };
        Some((i, need))
    }
    /// Frees what has been watched when the whole film doesn't fit.
    fn slide(&self) {
        if !self.window.load(SeqCst) || *self.kind.lock() != Kind::Stream {
            return;
        }
        let Ok(f) = self.handle() else { return };
        let mut s = self.st.lock();
        let (c, n) = (s.cursor, s.have.len());
        // The ends hold the index of most films and are wanted again at every seek.
        for i in 2..n.saturating_sub(2) {
            if s.have[i] && !s.wants.contains_key(&i) && !(c.saturating_sub(BEHIND)..c + AHEAD).contains(&i) {
                s.have[i] = false;
                s.bytes -= self.len(i);
                punch(&f, i as u64 * CHUNK, self.len(i));
            }
        }
    }
    fn handle(&self) -> Result<Arc<File>> {
        let mut f = self.file.lock();
        if let Some(f) = &*f {
            return Ok(f.clone());
        }
        if let Some(d) = self.part.parent() {
            std::fs::create_dir_all(d)?;
        }
        let h = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&self.part)?;
        if h.metadata()?.len() != self.media.size {
            make_sparse(&h);
            h.set_len(self.media.size)?;
        }
        Ok(f.insert(Arc::new(h)).clone())
    }
    /// The same for whoever only reads. A complete file is on its way to its place, and opening the partial one again
    /// would make a new, empty one there: the player would get nothing but zeros.
    fn reader(&self) -> Result<Arc<File>> {
        if let Some(f) = &*self.file.lock() {
            return Ok(f.clone());
        }
        if !self.complete() {
            return self.handle();
        }
        let dest = self.dest.lock().clone();
        Ok(Arc::new(File::open(&self.part).or_else(|_| File::open(dest))?))
    }
    fn measure(&self) {
        let (mut s, flow) = (self.st.lock(), self.flow.load(SeqCst));
        let dt = s.meter.0.elapsed().as_secs_f64();
        if dt > 0.9 {
            let now = (flow - s.meter.1) as f64 / dt;
            s.meter = (Instant::now(), flow, if s.meter.2 == 0.0 { now } else { s.meter.2 * 0.6 + now * 0.4 });
        }
    }
    pub fn view(&self) -> Value {
        self.measure();
        let s = self.st.lock();
        let speed = if s.status == Status::Active { s.meter.2 } else { 0.0 };
        json!({"hash": self.media.hash, "media": self.media.id, "room": self.media.room, "title": self.media.title, "name": self.media.name, "size": self.media.size, "done": s.bytes, "speed": speed,
            "eta": if speed > 1.0 { Some((self.media.size - s.bytes) as f64 / speed) } else { None }, "status": s.status.s(), "error": s.error, "route": s.route, "hold": s.hold, "rejected": s.rejected,
            "kind": if *self.kind.lock() == Kind::Stream { "stream" } else { "download" }, "dest": self.dest.lock().to_string_lossy(), "priority": self.priority.load(SeqCst), "created": self.created})
    }
    fn row(&self) -> Row {
        let s = self.st.lock();
        Row {
            host: self.host.clone(),
            media: serde_json::to_string(&self.media).unwrap(),
            kind: if *self.kind.lock() == Kind::Stream { "stream" } else { "download" }.into(),
            dest: self.dest.lock().clone(),
            have: s.have.iter().map(|b| *b as u8).collect(),
            manifest: self.manifest.concat(),
            status: s.status.s().into(),
            error: s.error.clone(),
            priority: self.priority.load(SeqCst),
            created: self.created,
        }
    }
    /// Waits for a chunk, asking for it first. Errors if the transfer stops for good. While the returned
    /// guard lives, the chunk stays on disk.
    async fn chunk(self: &Arc<Self>, i: usize) -> Result<Want> {
        {
            let mut s = self.st.lock();
            s.cursor = i;
            s.watched = true;
            *s.wants.entry(i).or_default() += 1;
        }
        let w = Want(self.clone(), i);
        loop {
            let n = self.changed.notified();
            tokio::pin!(n);
            n.as_mut().enable();
            {
                let s = self.st.lock();
                if s.have[i] {
                    return Ok(w);
                }
                if s.status == Status::Failed {
                    bail!("transfer failed");
                }
            }
            self.wake.notify_waiters();
            let _ = tokio::time::timeout(Duration::from_secs(2), n).await;
        }
    }
    /// The player let go of it.
    pub fn unwatched(&self) {
        let mut s = self.st.lock();
        (s.watched, s.buffered) = (false, 0.0);
    }
}
struct Want(Arc<Transfer>, usize);
impl Drop for Want {
    fn drop(&mut self) {
        let mut s = self.0.st.lock();
        if let Some(n) = s.wants.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                s.wants.remove(&self.1);
            }
        }
    }
}

fn file_request(
    route: &Route,
    link: &Link,
    m: &Media,
    s: &Source,
    v: &Value,
    keep: bool,
    need: usize,
) -> reqwest::RequestBuilder {
    match route {
        Route::Direct(c, addr) => {
            c.get(format!("https://{addr}/f/{}", m.hash)).header("x-afterlight-ticket", v["ticket"].as_str().unwrap_or(""))
        }
        Route::Relay => link
            .http
            .get(format!("https://{}/relay/{}/{}", link.addr(), m.id, s.user))
            .bearer_auth(link.token())
            .header("x-afterlight-keep", if keep { "1" } else { "0" }),
    }
    .header("x-afterlight-need", need.to_string())
}

enum Route {
    Direct(reqwest::Client, String),
    Relay,
}
/// What a verified ticket says.
#[derive(Clone)]
pub(crate) struct Pass {
    pub who: String,
    pub host: String,
    pub keep: bool,
    pub iat: i64,
}
/// Apps fetch four megabytes at a time. Nobody gets more in one go, so taking a right back works within seconds.
const MOST: u64 = 16 << 20;
/// Pieces one person may be sent at the same time, so that nobody can take every place.
const EACH: usize = 24;
#[derive(Default)]
pub struct Transfers {
    cuts: Mutex<HashMap<(String, String), (i64, Instant)>>,
    pub map: Mutex<HashMap<String, Arc<Transfer>>>,
    routes: Mutex<HashMap<String, (Instant, Arc<Route>)>>,
    clients: Mutex<HashMap<String, reqwest::Client>>,
    pub down: Throttle,
    pub up: Throttle,
    /// Film bytes fetched since the host was last told: straight from friends, and passed on by the host.
    pub direct: AtomicU64,
    pub relayed: AtomicU64,
    order: Order,
    /// Per person, under the shared limit.
    person: Mutex<HashMap<String, Arc<Throttle>>>,
    person_kbps: AtomicU64,
    /// By person and file.
    pub uploads: Mutex<HashMap<(String, String), Upload>>,
    /// Media ids someone wants to keep once the host says yes, by hash.
    pub asked: Mutex<HashMap<String, String>>,
    /// First piece of a film, timed before anything is chosen, by hash.
    pub probes: Mutex<HashMap<String, Probe>>,
    /// Permission to stream, by hash, for lower qualities.
    tickets: Mutex<HashMap<String, (Instant, Value)>>,
    /// Skips direct routes; used to exercise the relay in tests.
    pub relay_only: AtomicBool,
}
impl Transfers {
    fn count(&self, r: &Route, bytes: usize) {
        let to = if matches!(r, Route::Direct(..)) { &self.direct } else { &self.relayed };
        to.fetch_add(bytes as u64, SeqCst);
    }
    fn is_cut(&self, p: &Pass) -> bool {
        self.cuts.lock().get(&(p.host.clone(), p.who.clone())).is_some_and(|c| p.iat <= c.0)
    }
    fn is_greedy(&self, who: &str) -> bool {
        self.uploads.lock().iter().filter(|(k, _)| k.0 == who).map(|(_, u)| u.live).sum::<usize>() >= EACH
    }
    pub fn forget_sources(&self) {
        self.tickets.lock().clear();
    }
    /// After a network change every path has to prove itself again.
    pub fn forget_routes(&self) {
        self.routes.lock().clear();
        self.clients.lock().clear();
        for t in self.map.lock().values() {
            t.nudge();
        }
    }
}
#[derive(Clone, Default)]
pub struct Probe {
    /// Bytes per second. `None` while measuring, 0 when it couldn't be measured.
    pub speed: Option<f64>,
    pub note: String,
    pub direct: bool,
    chunk: Option<Bytes>,
}
/// The host said "not now", with the reason in words for the person waiting.
#[derive(Debug)]
struct Held(String, String);
impl std::fmt::Display for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Held {}

/// Pretends the disk has this much room. Tests only.
#[doc(hidden)]
pub static FREE_FOR_TEST: AtomicU64 = AtomicU64::new(u64::MAX);
pub fn free_space(p: &Path) -> Option<u64> {
    let pretend = FREE_FOR_TEST.load(SeqCst);
    if pretend != u64::MAX {
        return Some(pretend);
    }
    let p = p.ancestors().find(|p| p.exists())?.canonicalize().ok()?;
    let d = sysinfo::Disks::new_with_refreshed_list();
    let plain = |x: &Path| PathBuf::from(x.to_string_lossy().trim_start_matches(r"\\?\").to_string());
    let p = plain(&p);
    d.iter()
        .filter(|d| p.starts_with(plain(d.mount_point())))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}
/// Remote names are untrusted: strip separators, control and reserved characters and device names.
pub fn safe_name(n: &str) -> String {
    let base = n.rsplit(['/', '\\']).next().unwrap_or("");
    let mut s: String = base
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*\u{202e}\u{202d}\u{2066}\u{2067}\u{2068}".contains(c) { '_' } else { c })
        .collect();
    s = s.trim_matches([' ', '.']).to_string();
    let stem = s.split('.').next().unwrap_or("").to_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")))
    {
        s.insert(0, '_');
    }
    if s.is_empty() {
        return "file".into();
    }
    if s.len() > 200 {
        let ext = s.rsplit_once('.').map(|x| x.1.to_string()).filter(|e| e.len() < 10);
        let mut k = 180;
        while !s.is_char_boundary(k) {
            k -= 1;
        }
        s.truncate(k);
        if let Some(e) = ext {
            s = format!("{s}.{e}");
        }
    }
    s
}
fn same_disk(a: &Path, b: &Path) -> bool {
    let d = sysinfo::Disks::new_with_refreshed_list();
    let on = |p: &Path| {
        let p = p.ancestors().find(|p| p.exists()).and_then(|p| p.canonicalize().ok())?;
        let p = PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string());
        d.iter().map(|d| d.mount_point().to_path_buf()).filter(|m| p.starts_with(m)).max_by_key(|m| m.as_os_str().len())
    };
    on(a).is_some() && on(a) == on(b)
}
fn unique(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let (stem, ext) = (
        p.file_stem().unwrap_or_default().to_string_lossy().to_string(),
        p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(),
    );
    (2..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap()
}
pub fn parse_range(h: &str, size: u64) -> Option<(u64, u64)> {
    let r = h.strip_prefix("bytes=")?;
    if r.contains(',') {
        return None;
    }
    let (a, b) = r.split_once('-')?;
    let (a, b) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (size.saturating_sub(n), size - 1)
    } else {
        (a.parse().ok()?, if b.is_empty() { size - 1 } else { b.parse::<u64>().ok()?.min(size - 1) })
    };
    (a <= b && a < size).then_some((a, b))
}

impl Engine {
    pub fn download_dir(&self) -> PathBuf {
        self.store.settings().download_dir.unwrap_or_else(|| self.dirs.downloads.clone())
    }

    pub async fn transfer_start(self: &Arc<Self>, media_id: &str, kind: Kind) -> Result<Arc<Transfer>> {
        let link = self.link()?;
        let media: Media = serde_json::from_value(link.call("media.get", json!({"id": media_id})).await?)?;
        let short = |dir: &Path, need: u64| free_space(dir).filter(|f| *f < need + 512 * 1024 * 1024);
        let full = |free: u64| {
            anyhow!(
                "Not enough disk space. This file needs {:.1} GB and {:.1} GB is free.",
                media.size as f64 / 1e9,
                free as f64 / 1e9
            )
        };
        // Taken out first: the list must not stay locked while the transfer is rescheduled below.
        let going = self.transfers.map.lock().get(&media.hash).cloned();
        if let Some(t) = going {
            // Asking to keep something that is being streamed upgrades it in place.
            if kind == Kind::Download && *t.kind.lock() == Kind::Stream {
                // Moving to another drive needs all of it there; staying on this one needs what is still missing.
                let (dir, here) = (self.download_dir(), self.dirs.cache.join("media"));
                std::fs::create_dir_all(&dir).context("Can't create the download folder.")?;
                let left = media.size - t.st.lock().bytes;
                if let Some(free) =
                    short(&here, left).or_else(|| short(&dir, if same_disk(&here, &dir) { 0 } else { media.size }))
                {
                    return Err(full(free));
                }
                t.window.store(false, SeqCst);
                *t.dest.lock() = unique(self.download_dir().join(safe_name(&media.name)));
                *t.kind.lock() = Kind::Download;
            }
            if matches!(t.status(), Status::Paused | Status::Failed | Status::Queued) {
                t.set(Status::Queued, None);
            }
            t.wake.notify_waiters();
            self.store.save_transfer(&media.hash, &t.row())?;
            self.schedule();
            return Ok(t);
        }
        use base64::Engine as _;
        let man = base64::engine::general_purpose::STANDARD
            .decode(link.call("media.manifest", json!({"id": media_id})).await?.as_str().unwrap_or(""))?;
        let manifest: Vec<[u8; 32]> = man.as_chunks::<32>().0.to_vec();
        if manifest.len() as u64 != media.size.div_ceil(CHUNK) {
            bail!("The file's integrity data is damaged. Ask the uploader to share it again.");
        }
        let dir = if kind == Kind::Download { self.download_dir() } else { self.dirs.cache.join("media") };
        std::fs::create_dir_all(&dir).context("Can't create the download folder.")?;
        let tight = short(&dir, media.size);
        if let Some(free) = tight.filter(|f| kind == Kind::Download || *f < WINDOW) {
            return Err(full(free));
        }
        let window =
            kind == Kind::Stream && (tight.is_some() || media.size > self.store.settings().cache_gb as u64 * 1_000_000_000);
        let dest = if kind == Kind::Download { unique(dir.join(safe_name(&media.name))) } else { dir.join(&media.hash) };
        let t = self.make_transfer(media, link.fp(), kind, dest, manifest, None, Status::Queued, None, 0, now_ms());
        t.window.store(window, SeqCst);
        // The piece used to measure the connection counts too.
        let probe = self.transfers.probes.lock().get_mut(&t.media.hash).and_then(|p| p.chunk.take());
        if let Some(b) = probe.filter(|b| b.len() as u64 == t.len(0) && blake3::hash(b).as_bytes() == &t.manifest[0])
            && t.handle().is_ok_and(|f| write_at(&f, &b, 0).is_ok())
        {
            let mut s = t.st.lock();
            s.have[0] = true;
            s.bytes += b.len() as u64;
        }
        self.store.save_transfer(&t.media.hash, &t.row())?;
        self.schedule();
        Ok(t)
    }
    #[allow(clippy::too_many_arguments)]
    fn make_transfer(
        &self,
        media: Media,
        host: String,
        kind: Kind,
        dest: PathBuf,
        manifest: Vec<[u8; 32]>,
        have: Option<Vec<bool>>,
        status: Status,
        error: Option<String>,
        priority: i64,
        created: i64,
    ) -> Arc<Transfer> {
        let part = dest.with_file_name(format!("{}.part", dest.file_name().unwrap_or_default().to_string_lossy()));
        // Bits are only trusted if the partial file is still there.
        let have = have.filter(|_| part.exists()).unwrap_or_else(|| vec![false; manifest.len()]);
        let bytes = have.iter().enumerate().filter(|x| *x.1).map(|(i, _)| (media.size - i as u64 * CHUNK).min(CHUNK)).sum();
        let t = Arc::new(Transfer {
            st: Mutex::new(St {
                have,
                busy: Default::default(),
                wants: Default::default(),
                cursor: 0,
                watched: false,
                buffered: 0.0,
                status,
                error,
                route: String::new(),
                hold: String::new(),
                bytes,
                meter: (Instant::now(), 0, 0.0),
                rejected: 0,
                looked: None,
            }),
            media,
            host,
            kind: Mutex::new(kind),
            window: false.into(),
            dest: Mutex::new(dest),
            part,
            file: Mutex::new(None),
            manifest,
            flow: 0.into(),
            wake: Notify::new(),
            changed: Notify::new(),
            running: false.into(),
            sources: Mutex::new(None),
            lent: Mutex::new(None),
            created,
            priority: priority.into(),
        });
        self.transfers.map.lock().insert(t.media.hash.clone(), t.clone());
        t
    }
    /// After a restart, unfinished downloads resume from their saved chunk map.
    pub fn transfers_restore(self: &Arc<Self>) {
        for (hash, r) in self.store.transfers() {
            let Ok(media) = serde_json::from_str::<Media>(&r.media) else { continue };
            let st = match r.status.as_str() {
                "paused" => Status::Paused,
                "failed" => Status::Failed,
                "done" => Status::Done,
                _ => Status::Queued,
            };
            if r.kind == "stream" {
                let _ = self.store.drop_transfer(&hash);
                let _ = std::fs::remove_file(self.dirs.cache.join("media").join(format!("{hash}.part")));
                continue;
            }
            self.make_transfer(
                media,
                r.host,
                Kind::Download,
                r.dest,
                r.manifest.as_chunks::<32>().0.to_vec(),
                Some(r.have.iter().map(|b| *b == 1).collect()),
                st,
                r.error,
                r.priority,
                r.created,
            );
        }
        self.schedule();
    }
    /// Starts queued transfers. Streams always run, because someone is watching.
    pub fn schedule(self: &Arc<Self>) {
        let max = self.store.settings().parallel_downloads.max(1) as usize;
        let mut all: Vec<_> = self.transfers.map.lock().values().cloned().collect();
        all.sort_by_key(|t| (-t.priority.load(SeqCst), t.created));
        let mut active = all.iter().filter(|t| t.running.load(SeqCst) && *t.kind.lock() == Kind::Download).count();
        for t in all {
            if t.status() != Status::Queued || t.running.load(SeqCst) {
                continue;
            }
            let dl = *t.kind.lock() == Kind::Download;
            if dl && active >= max && self.playing_hash().as_deref() != Some(&t.media.hash) {
                continue;
            }
            if dl {
                active += 1;
            }
            t.running.store(true, SeqCst);
            t.set(Status::Active, None);
            let e = self.clone();
            tokio::spawn(async move {
                let r = e.run_transfer(&t).await;
                t.running.store(false, SeqCst);
                if let Err(x) = r
                    && t.status() != Status::Paused
                {
                    tracing::warn!("transfer failed");
                    t.set(Status::Failed, Some(x.to_string()));
                }
                if e.transfers.map.lock().contains_key(&t.media.hash) {
                    let _ = e.store.save_transfer(&t.media.hash, &t.row());
                }
                e.emit(json!({"t":"transfers"}));
                e.schedule();
            });
        }
        self.emit(json!({"t":"transfers"}));
    }

    async fn run_transfer(self: &Arc<Self>, t: &Arc<Transfer>) -> Result<()> {
        t.handle().context("Can't write to the download folder.")?;
        let stop = || !matches!(t.status(), Status::Active | Status::Waiting);
        let mut tries = 0;
        loop {
            // When one worker gives up, the others are dropped in the middle of theirs.
            t.st.lock().busy.clear();
            let workers = (0..WORKERS).map(|_| self.fetch_loop(t));
            futures_util::future::try_join_all(workers).await?;
            if stop() {
                return Ok(());
            }
            if !t.complete() {
                continue;
            }
            t.set(Status::Verifying, None);
            let (t2, f) = (t.clone(), t.handle()?);
            let bad = tokio::task::spawn_blocking(move || -> Result<Vec<usize>> {
                f.sync_all()?;
                let (mut whole, mut bad, mut buf) = (blake3::Hasher::new(), vec![], vec![0u8; CHUNK as usize]);
                for i in 0..t2.manifest.len() {
                    let b = &mut buf[..t2.len(i) as usize];
                    read_at(&f, b, i as u64 * CHUNK)?;
                    if blake3::hash(b).as_bytes() != &t2.manifest[i] {
                        bad.push(i);
                    }
                    whole.update_rayon(b);
                }
                if bad.is_empty() && whole.finalize().to_hex().as_str() != t2.media.hash {
                    bail!("The finished file doesn't match the original. Ask the uploader to share it again.");
                }
                Ok(bad)
            })
            .await??;
            if bad.is_empty() {
                break;
            }
            tries += 1;
            if tries > 3 {
                bail!("The disk keeps returning damaged data for this file. Check the drive's health.");
            }
            {
                let mut s = t.st.lock();
                for i in bad {
                    s.have[i] = false;
                    s.bytes -= t.len(i);
                }
            }
            t.set(Status::Active, None);
        }
        *t.file.lock() = None;
        let dest = {
            let mut d = t.dest.lock();
            if *t.kind.lock() == Kind::Download
                && t.part != d.with_file_name(format!("{}.part", d.file_name().unwrap_or_default().to_string_lossy()))
            {
                std::fs::create_dir_all(d.parent().unwrap())?;
            }
            if d.exists() && *t.kind.lock() == Kind::Download {
                *d = unique(d.clone());
            }
            d.clone()
        };
        // Same-volume rename is atomic; a stream kept for good may have to cross volumes.
        // On Windows the player may still hold the partial file open, so allow it a moment.
        let mut moved = Err(std::io::ErrorKind::Other.into());
        for _ in 0..20 {
            moved = std::fs::rename(&t.part, &dest);
            if moved.is_ok() {
                break;
            }
            if t.part.parent() != dest.parent() {
                let tmp = dest.with_extension("moving");
                moved = std::fs::copy(&t.part, &tmp).and_then(|_| std::fs::rename(&tmp, &dest));
                if moved.is_ok() {
                    let _ = std::fs::remove_file(&t.part);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        moved.context("The file finished downloading but couldn't be moved into place.")?;
        let kept = *t.kind.lock() == Kind::Download;
        if kept {
            crate::media::from_elsewhere(&dest);
        }
        let serve = self.store.settings().serve_downloads;
        self.store.add_file(&t.media.hash, &t.host, &dest, if kept { "download" } else { "cache" }, serve && kept)?;
        self.doors_soon();
        if serve
            && kept
            && let Ok(l) = self.link()
            && l.fp() == t.host
        {
            let _ = l.call("source.set", json!({"hash": t.media.hash, "on": true, "media": t.media.id})).await;
        }
        t.set(Status::Done, None);
        self.tick.notify_one();
        if kept {
            self.kept(t.media.clone());
        } else {
            self.transfers.map.lock().remove(&t.media.hash);
            let _ = self.store.drop_transfer(&t.media.hash);
            self.trim_cache();
            // Someone asked to keep it while it was still streaming.
            let ask = self.transfers.asked.lock().get(&t.media.hash).cloned();
            if let Some(id) = ask {
                let _ = self.keep(&id, How::Progressive).await;
            }
        }
        Ok(())
    }

    async fn fetch_loop(self: &Arc<Self>, t: &Arc<Transfer>) -> Result<()> {
        let mut fails = 0u32;
        let mut saved = Instant::now();
        loop {
            if !matches!(t.status(), Status::Active | Status::Waiting) {
                return Ok(());
            }
            // Another film is being watched and is waiting for data: this one can wait.
            let mine = t.st.lock().watched;
            if !mine {
                let all: Vec<_> = self.transfers.map.lock().values().cloned().collect();
                if all.iter().any(|o| !Arc::ptr_eq(o, t) && o.status() == Status::Active && o.hungry()) {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    continue;
                }
            }
            t.slide();
            let Some((i, need)) = t.pick() else {
                if t.complete() {
                    return Ok(());
                }
                let _ = tokio::time::timeout(Duration::from_millis(500), t.wake.notified()).await;
                continue;
            };
            // On a slow connection the piece the player is waiting for gets all of it, instead of a third.
            if need != NOW && t.hungry() && t.st.lock().meter.2 < 3e6 {
                t.st.lock().busy.remove(&i);
                let _ = tokio::time::timeout(Duration::from_millis(300), t.changed.notified()).await;
                continue;
            }
            let r = self.fetch_chunk(t, i, need, fails).await;
            t.st.lock().busy.remove(&i);
            match r {
                Ok(route) => {
                    fails = 0;
                    {
                        let mut s = t.st.lock();
                        if !s.have[i] {
                            s.have[i] = true;
                            s.bytes += t.len(i);
                        }
                        s.route = route;
                        if s.status == Status::Waiting {
                            s.status = Status::Active;
                            s.error = None;
                        }
                    }
                    t.changed.notify_waiters();
                    t.measure();
                    // Watching, waiting, and too slow for this film: see whether another path does better.
                    if need == NOW && t.short() {
                        self.transfers.routes.lock().clear();
                    }
                    // The map is saved after the data it describes, so a crash can only under-report.
                    if saved.elapsed() > Duration::from_secs(3) {
                        saved = Instant::now();
                        if let Ok(f) = t.handle() {
                            let _ = tokio::task::spawn_blocking(move || f.sync_data()).await;
                        }
                        let _ = self.store.save_transfer(&t.media.hash, &t.row());
                    }
                }
                Err(e) if e.downcast_ref::<std::io::Error>().is_some() => {
                    return Err(e.context("Couldn't write to disk. It may be full or disconnected."));
                }
                Err(e) if e.downcast_ref::<Held>().is_some_and(|h| h.0 == "denied" || h.0 == "off" || h.0 == "update") => {
                    // Someone is in the middle of watching it: nothing will be kept, but the film goes on as a stream.
                    if *t.kind.lock() == Kind::Download && t.st.lock().watched {
                        *t.dest.lock() = self.dirs.cache.join("media").join(&t.media.hash);
                        *t.kind.lock() = Kind::Stream;
                        t.nudge();
                        continue;
                    }
                    // Another worker may have asked just before that change. Only a second no is an answer.
                    fails += 1;
                    if fails < 2 {
                        continue;
                    }
                    t.st.lock().hold = e.downcast_ref::<Held>().map(|h| h.0.clone()).unwrap_or_default();
                    return Err(e);
                }
                Err(e) if e.downcast_ref::<Held>().is_some() => {
                    let h = e.downcast_ref::<Held>().unwrap();
                    t.st.lock().hold = h.0.clone();
                    if matches!(t.status(), Status::Active | Status::Waiting) {
                        t.set(Status::Waiting, Some(h.1.clone()));
                    }
                    let _ = tokio::time::timeout(Duration::from_secs(8), t.wake.notified()).await;
                }
                Err(e) => {
                    fails += 1;
                    if t.status() == Status::Active {
                        t.set(Status::Waiting, Some(e.to_string()));
                        self.emit(json!({"t":"transfers"}));
                    }
                    let _ =
                        tokio::time::timeout(Duration::from_millis((400u64 << fails.min(4)).min(5000)), t.wake.notified()).await;
                }
            }
        }
    }

    async fn fetch_chunk(self: &Arc<Self>, t: &Arc<Transfer>, i: usize, need: usize, fails: u32) -> Result<String> {
        let link = self.link()?;
        if link.fp() != t.host {
            bail!("Sign in to the host this file came from to continue.");
        }
        let kept = *t.kind.lock() == Kind::Download;
        let fresh = |c: &Mutex<Option<(Instant, Value)>>| {
            c.lock().clone().filter(|c| c.0.elapsed() < Duration::from_secs(5)).map(|c| c.1)
        };
        // In line for a download, or paused by the host: what is about to be on screen may still be streamed.
        let lent = if kept && need != LATER { fresh(&t.lent) } else { None };
        let (v, keep) = match (lent, fresh(&t.sources)) {
            (Some(v), _) => (v, false),
            (None, Some(v)) => (v, kept),
            _ => {
                let (done, speed) = (t.progress(), t.st.lock().meter.2);
                let ask =
                    |keep: bool| link.call("source.list", json!({"id": t.media.id, "keep": keep, "done": done, "speed": speed}));
                let v = ask(kept).await?;
                match v["hold"].as_str() {
                    None => {
                        t.st.lock().hold.clear();
                        *t.sources.lock() = Some((Instant::now(), v.clone()));
                        (v, kept)
                    }
                    Some(h) => {
                        let held = Held(h.into(), v["note"].as_str().unwrap_or("Waiting for the host.").into());
                        let v = if kept && need != LATER && matches!(h, "full" | "paused") { ask(false).await? } else { v };
                        if !v["hold"].is_null() {
                            return Err(held.into());
                        }
                        t.st.lock().hold = held.0;
                        *t.lent.lock() = Some((Instant::now(), v.clone()));
                        (v, false)
                    }
                }
            }
        };
        let sources: Vec<Source> = serde_json::from_value(v["sources"].clone())?;
        if sources.is_empty() {
            *t.sources.lock() = None;
            bail!("Nobody who has this file is online. It will continue when they come back.");
        }
        let s = &sources[(i + fails as usize) % sources.len()];
        let (route, label) = self.route(&link, s, &t.media, &v).await;
        let (a, n) = (i as u64 * CHUNK, t.len(i));
        let res = async {
            let mut got = bytes::BytesMut::with_capacity(n as usize);
            let mut need = need;
            'ask: loop {
                let mut body = file_request(&route, &link, &t.media, s, &v, keep, need)
                    .header("range", format!("bytes={}-{}", a + got.len() as u64, a + n - 1))
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes_stream();
                loop {
                    let next = tokio::time::timeout(Duration::from_millis(400), body.next()).await;
                    // It became more urgent on the way. Ask for the rest of it as such; what is here already stays.
                    let now = if need == NOW { NOW } else { t.urgency(&t.st.lock(), i) };
                    if now < need && n - got.len() as u64 > 1 << 18 {
                        if let Ok(Some(b)) = next {
                            t.flow.fetch_add(b.as_ref().map_or(0, |b| b.len()) as u64, SeqCst);
                            got.extend_from_slice(&b?);
                        }
                        need = now;
                        continue 'ask;
                    }
                    let Ok(b) = next else { continue };
                    let Some(b) = b else { break 'ask };
                    let b = b?;
                    // Piece by piece, so a changed limit takes effect at once.
                    self.transfers.down.take(b.len()).await;
                    t.flow.fetch_add(b.len() as u64, SeqCst);
                    got.extend_from_slice(&b);
                    // More than was asked for, or no longer allowed: the check below throws it out.
                    if got.len() as u64 > n || (keep && !t.st.lock().hold.is_empty()) {
                        break 'ask;
                    }
                }
            }
            Ok::<_, reqwest::Error>(got.freeze())
        }
        .await;
        let b = match res {
            Ok(b) => b,
            Err(e) => {
                self.transfers.routes.lock().remove(&s.user);
                if let Route::Direct(_, a) = &*route {
                    self.learn(a, |p| p.fails += 1);
                }
                *t.sources.lock() = None;
                tracing::debug!(chunk = i, timeout = e.is_timeout(), connect = e.is_connect(), "source request failed");
                bail!("Lost the connection to the source. Retrying.");
            }
        };
        self.transfers.count(&route, b.len());
        let hold = t.st.lock().hold.clone();
        if keep && !hold.is_empty() && b.len() as u64 != n {
            *t.sources.lock() = None;
            return Err(Held(hold.clone(), crate::session::asked_note(&hold).unwrap_or_default()).into());
        }
        let (t2, f) = (t.clone(), t.handle()?);
        tokio::task::spawn_blocking(move || -> Result<()> {
            if b.len() as u64 != n || blake3::hash(&b).as_bytes() != &t2.manifest[i] {
                t2.st.lock().rejected += 1;
                bail!("A source sent damaged data. It was discarded and will be fetched again.");
            }
            write_at(&f, &b, a)?;
            Ok(())
        })
        .await??;
        Ok(label)
    }

    /// A megabyte at most, two seconds at most.
    async fn try_path(&self, c: &reqwest::Client, addr: &str, m: &Media, v: &Value) -> Option<f64> {
        let n = m.size.min(1 << 20);
        if n < 1 << 18 {
            return None;
        }
        let res = c
            .get(format!("https://{addr}/f/{}", m.hash))
            .header("x-afterlight-ticket", v["ticket"].as_str().unwrap_or(""))
            .header("x-afterlight-need", SOON.to_string())
            .header("range", format!("bytes=0-{}", n - 1))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let (mut s, mut got, t) = (res.bytes_stream(), 0usize, Instant::now());
        let stop = tokio::time::Instant::now() + Duration::from_secs(2);
        while let Ok(Some(Ok(b))) = tokio::time::timeout_at(stop, s.next()).await {
            got += b.len();
        }
        (got > 64 * 1024).then(|| got as f64 / t.elapsed().as_secs_f64().max(0.001))
    }
    /// Direct if any advertised address answers with the right certificate, else through the host.
    async fn route(&self, link: &Link, s: &Source, m: &Media, v: &Value) -> (Arc<Route>, String) {
        let label = |r: &Route| match r {
            Route::Direct(_, a) => format!("direct · {a}"),
            Route::Relay => "relayed through the host's PC".into(),
        };
        if let Some((at, r)) = self.transfers.routes.lock().get(&s.user)
            && at.elapsed() < Duration::from_secs(if matches!(**r, Route::Relay) { 60 } else { 600 })
        {
            return (r.clone(), label(r));
        }
        let mut route = Route::Relay;
        if let Some(e) = s.endpoint.as_ref().filter(|_| !self.transfers.relay_only.load(SeqCst)) {
            let c = self.transfers.clients.lock().entry(e.fp.clone()).or_insert_with(|| tls::client(&e.fp)).clone();
            let mut addrs = e.addrs.clone();
            // The source may sit on the host's own machine, which we already know how to reach.
            if let (Some(h), Some(p)) = (
                link.addr().rsplit_once(':').map(|x| x.0.to_string()),
                addrs.first().and_then(|a| a.rsplit_once(':')).map(|x| x.1.to_string()),
            ) {
                let a = format!("{h}:{p}");
                if !addrs.contains(&a) {
                    addrs.push(a);
                }
            }
            let mut found = self.best(&c, &addrs, "/ping", None).await;
            // Two ways across the internet and no idea which is faster: a short transfer over each settles it.
            let far = |a: &crate::paths::Answer| !matches!(a.kind, "loopback" | "lan");
            if found.len() > 1 && far(&found[0]) && found[0].kind != found[1].kind {
                for a in found.iter().take(2) {
                    if self.path_speed(&a.addr).is_none()
                        && let Some(x) = self.try_path(&c, &a.addr, m, v).await
                    {
                        self.learn(&a.addr, |p| p.speed = x);
                    }
                }
                found = self.ranked(found);
            }
            if let Some(a) = found.first() {
                route = Route::Direct(c, a.addr.clone());
            }
        }
        let r = Arc::new(route);
        self.transfers.routes.lock().insert(s.user.clone(), (Instant::now(), r.clone()));
        let l = label(&r);
        (r, l)
    }

    pub fn transfer_control(self: &Arc<Self>, hash: &str, action: &str) -> Result<()> {
        let t = self.transfers.map.lock().get(hash).cloned().ok_or_else(|| anyhow!("That transfer is gone."))?;
        match action {
            "pause" => t.set(Status::Paused, None),
            "resume" | "retry" => {
                if t.status() != Status::Done {
                    t.set(Status::Queued, None);
                    let e = self.clone();
                    tokio::spawn(async move {
                        for _ in 0..40 {
                            if !t.running.load(SeqCst) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        e.schedule();
                    });
                    return Ok(());
                }
            }
            "first" => t.priority.store(now_ms(), SeqCst),
            "cancel" => {
                t.set(Status::Paused, None);
                self.transfers.asked.lock().remove(hash);
                self.tell_end(&t.media.id, false);
                self.transfers.map.lock().remove(hash);
                self.store.drop_transfer(hash)?;
                *t.file.lock() = None;
                let p = t.part.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let _ = std::fs::remove_file(p);
                });
            }
            // Clears the entry only. Completed files are never deleted.
            "clear" => {
                if t.status() == Status::Done {
                    self.transfers.map.lock().remove(hash);
                    self.store.drop_transfer(hash)?;
                    return Ok(());
                }
            }
            _ => bail!("Unknown action."),
        }
        let left = self.transfers.map.lock().get(hash).cloned();
        if let Some(t) = left {
            self.store.save_transfer(hash, &t.row())?;
        }
        self.schedule();
        Ok(())
    }
    /// Evicts least recently used streamed copies. Never touches downloads or shared originals.
    pub fn trim_cache(&self) {
        let mut left = self.store.settings().cache_gb as u64 * 1_000_000_000;
        let playing = self.playing_hash();
        let mut seen = HashSet::new();
        for f in self.store.files().into_iter().filter(|f| f.origin == "cache") {
            if !seen.insert(f.hash.clone()) || playing.as_deref() == Some(&f.hash) {
                continue;
            }
            if f.size <= left {
                left -= f.size;
            } else {
                let _ = std::fs::remove_file(&f.path);
                let _ = self.store.drop_file(&f.hash);
            }
        }
    }
    /// Where the player reads a film that is still arriving.
    pub fn loopback(&self, hash: &str) -> String {
        format!("http://127.0.0.1:{}/v/{}/{hash}", self.loopback_port.load(SeqCst), self.secret)
    }
    /// Stops streams nobody here is watching any more. What they fetched stays for a while, in case of a return.
    pub fn idle_streams(self: &Arc<Self>, except: Option<&str>) {
        let l: Vec<_> = self.transfers.map.lock().values().cloned().collect();
        for t in l.into_iter().filter(|t| Some(t.media.hash.as_str()) != except) {
            t.unwatched();
            if *t.kind.lock() == Kind::Stream && matches!(t.status(), Status::Active | Status::Waiting | Status::Queued) {
                t.set(Status::Paused, None);
            }
        }
    }
    fn tell_end(self: &Arc<Self>, media: &str, done: bool) {
        if let Ok(l) = self.link() {
            let id = media.to_string();
            tokio::spawn(async move { l.call("dl.end", json!({"media": id, "done": done})).await });
        }
    }
    /// Keeps a film for good. The host may need to say yes first; until then nothing is kept, but a stream
    /// carries on. Returns granted | asked | denied | paused | have.
    pub async fn keep(self: &Arc<Self>, media_id: &str, how: How) -> Result<&'static str> {
        let link = self.link()?;
        let m: Media = serde_json::from_value(link.call("media.get", json!({"id": media_id})).await?)?;
        let held = self.store.file(&m.hash);
        if held.as_ref().is_some_and(|f| f.origin != "cache") {
            return Ok("have");
        }
        // Hosts from before 0.4 have no such question: anyone who may download, may.
        let state = match link.call("dl.ask", json!({"media": m.id, "how": how})).await {
            Ok(v) => v["state"].as_str().unwrap_or("asked").to_string(),
            Err(e) if e.to_string().starts_with("Unknown method") => "granted".into(),
            Err(e) => return Err(e),
        };
        let state = match state.as_str() {
            "granted" => "granted",
            "denied" => "denied",
            "paused" => "paused",
            _ => "asked",
        };
        if state != "granted" {
            self.transfers.asked.lock().insert(m.hash.clone(), m.id.clone());
            let streaming = self.transfers.map.lock().get(&m.hash).is_some_and(|t| *t.kind.lock() == Kind::Stream);
            if how == How::Download && held.is_none() && !streaming && state == "asked" {
                self.transfer_start(media_id, Kind::Download).await?;
            }
            return Ok(state);
        }
        self.transfers.asked.lock().remove(&m.hash);
        let Some(f) = held else {
            self.transfer_start(media_id, Kind::Download).await?;
            return Ok(state);
        };
        // It was streamed to the end earlier. Every byte is here and checked, so it only has to move.
        let dir = self.download_dir();
        std::fs::create_dir_all(&dir).context("Can't create the download folder.")?;
        let dest = unique(dir.join(safe_name(&m.name)));
        let (from, to) = (f.path.clone(), dest.clone());
        let moved = tokio::task::spawn_blocking(move || {
            std::fs::rename(&from, &to).or_else(|_| {
                let tmp = to.with_extension("moving");
                std::fs::copy(&from, &tmp).and_then(|_| std::fs::rename(&tmp, &to))
            })
        })
        .await?;
        moved.context("Couldn't put the film in the download folder.")?;
        crate::media::from_elsewhere(&dest);
        let serve = self.store.settings().serve_downloads;
        self.store.add_file(&m.hash, &link.fp(), &dest, "download", serve)?;
        self.doors_soon();
        if f.path.exists() {
            let _ = std::fs::remove_file(&f.path);
        }
        if serve {
            let _ = link.call("source.set", json!({"hash": m.hash, "on": true, "media": m.id})).await;
        }
        let t = self.make_transfer(
            m.clone(),
            link.fp(),
            Kind::Download,
            dest,
            vec![[0; 32]; m.size.div_ceil(CHUNK) as usize],
            None,
            Status::Done,
            None,
            0,
            now_ms(),
        );
        {
            let mut s = t.st.lock();
            s.have.fill(true);
            s.bytes = m.size;
        }
        self.store.save_transfer(&m.hash, &t.row())?;
        self.kept(m);
        self.emit(json!({"t":"transfers"}));
        Ok("granted")
    }
    /// The host answered, or changed their mind.
    pub fn on_grant(self: &Arc<Self>, media: &str, state: &str) {
        let hash = self.transfers.asked.lock().iter().find(|x| x.1 == media).map(|x| x.0.clone());
        let l: Vec<_> = self.transfers.map.lock().values().filter(|t| t.media.id == media).cloned().collect();
        for t in l {
            if state != "granted" && *t.kind.lock() == Kind::Download && matches!(t.status(), Status::Active | Status::Waiting) {
                // Takes effect now, not when the pieces on their way have arrived.
                t.st.lock().hold = state.into();
                t.set(Status::Waiting, crate::session::asked_note(state));
            } else if state == "granted" {
                t.st.lock().hold.clear();
            }
            t.nudge();
        }
        self.emit(json!({"t":"transfers"}));
        if state == "granted" && hash.is_some() {
            let (e, id) = (self.clone(), media.to_string());
            tokio::spawn(async move {
                if let Err(x) = e.keep(&id, How::Progressive).await {
                    e.emit(json!({"t":"toast","text":x.to_string()}));
                }
                e.tick.notify_one();
            });
        }
        if state == "denied"
            && let Some(h) = hash
        {
            self.transfers.asked.lock().remove(&h);
        }
        self.tick.notify_one();
    }
    /// Remembers what is needed to watch it alone later, with the host away.
    fn kept(self: &Arc<Self>, m: Media) {
        self.tell_end(&m.id, true);
        let e = self.clone();
        tokio::spawn(async move { e.shelve(m).await });
    }
    pub async fn shelve(self: &Arc<Self>, m: Media) {
        let Ok(l) = self.link() else { return };
        use base64::Engine as _;
        let thumb = l
            .call("media.thumb", json!({"id": m.id}))
            .await
            .ok()
            .and_then(|v| base64::engine::general_purpose::STANDARD.decode(v.as_str()?.split_once("base64,")?.1).ok());
        // As it is now: subtitles may have been added while it was coming in.
        let m = match l.call("media.get", json!({"id": m.id})).await.ok().and_then(|v| serde_json::from_value::<Media>(v).ok()) {
            Some(x) => x,
            None => m,
        };
        let mut subs = vec![];
        for s in m.subs.iter().take(24) {
            if let Ok((format, body)) = self.sub_body(&s.id, s.rev).await {
                subs.push(json!({"id": s.id, "rev": s.rev, "format": format, "body": body}));
            }
        }
        let _ = self.store.shelve(
            &m.hash,
            &l.fp(),
            &serde_json::to_string(&m).unwrap_or_default(),
            thumb.as_deref(),
            &json!(subs).to_string(),
        );
        self.emit(json!({"t":"library"}));
    }
    /// Times the first piece of a film on its way here. The piece is kept, so nothing is fetched twice.
    pub fn probe(self: &Arc<Self>, m: &Media, keep: bool) {
        {
            let mut p = self.transfers.probes.lock();
            if p.contains_key(&m.hash) {
                return;
            }
            // At most a few megabytes each, and only for films on screen now.
            p.clear();
            p.insert(m.hash.clone(), Probe::default());
        }
        let (e, m) = (self.clone(), m.clone());
        tokio::spawn(async move {
            let r = tokio::time::timeout(Duration::from_secs(40), e.probe_run(&m, keep)).await;
            let note = match r {
                Ok(Ok(())) => String::new(),
                Ok(Err(x)) => x.to_string(),
                Err(_) => "The connection was too slow to measure.".into(),
            };
            if let Some(p) = e.transfers.probes.lock().get_mut(&m.hash) {
                p.speed.get_or_insert(0.0);
                p.note = note;
            }
            e.emit(json!({"t":"watch.probe"}));
        });
    }
    async fn probe_run(self: &Arc<Self>, m: &Media, keep: bool) -> Result<()> {
        let link = self.link()?;
        let v = link.call("source.list", json!({"id": m.id, "keep": keep})).await?;
        if let Some(n) = v["note"].as_str() {
            bail!("{n}");
        }
        let sources: Vec<Source> = serde_json::from_value(v["sources"].clone())?;
        let s = sources.first().ok_or_else(|| anyhow!("Nobody who has this file is online."))?;
        let (route, _) = self.route(&link, s, m, &v).await;
        let n = m.size.min(CHUNK);
        let res = file_request(&route, &link, m, s, &v, keep, SOON)
            .header("range", format!("bytes=0-{}", n - 1))
            .send()
            .await?
            .error_for_status()?;
        let (mut body, mut got) = (res.bytes_stream(), bytes::BytesMut::with_capacity(n as usize));
        // The first quarter megabyte says more about distance than about speed.
        let (mut from, mut told) = (None, false);
        while let Some(b) = body.next().await {
            got.extend_from_slice(&b?);
            let now = Instant::now();
            let (t0, b0) = *from.get_or_insert_with(|| (now, got.len()));
            if got.len() < 256 * 1024 {
                from = Some((now, got.len()));
                continue;
            }
            let dt = now.duration_since(t0).as_secs_f64();
            if (dt > 2.5 && !told) || got.len() as u64 >= n {
                told = true;
                let speed = (got.len() - b0) as f64 / dt.max(0.001);
                if let Some(p) = self.transfers.probes.lock().get_mut(&m.hash) {
                    p.speed = Some(speed);
                    p.direct = matches!(*route, Route::Direct(..));
                }
                self.emit(json!({"t":"watch.probe"}));
            }
        }
        let speed = {
            let mut l = self.transfers.probes.lock();
            let p = l.get_mut(&m.hash);
            p.and_then(|p| {
                p.chunk = Some(got.freeze());
                p.speed
            })
        };
        if let Some(x) = speed {
            self.learn(&format!("host:{}", link.fp()), |p| p.speed = x);
            if let Route::Direct(_, a) = &*route {
                self.learn(a, |p| p.speed = x);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn file_stream(
        self: &Arc<Self>,
        f: File,
        a: u64,
        b: u64,
        pass: Pass,
        name: String,
        hash: String,
        need: usize,
        home: bool,
        height: Option<u32>,
    ) -> impl Stream<Item = std::io::Result<Bytes>> + Send + 'static {
        let (who, keep) = (pass.who.clone(), pass.keep && height.is_none());
        // The home network has room of its own. Limits and turns are for the line to the internet.
        struct Live(Arc<Engine>, (String, String), Option<usize>);
        impl Drop for Live {
            fn drop(&mut self) {
                let t = &self.0.transfers;
                if let Some(n) = self.2 {
                    t.order.busy[n].fetch_sub(1, SeqCst);
                }
                if let Some(u) = t.uploads.lock().get_mut(&self.1) {
                    u.live = u.live.saturating_sub(1);
                }
            }
        }
        let part = height.map_or(hash.clone(), |h| format!("{hash}@{h}"));
        let (need, key, t) = (need.min(LATER), (who.clone(), part), &self.transfers);
        if !home {
            t.order.busy[need].fetch_add(1, SeqCst);
        }
        {
            let mut l = t.uploads.lock();
            l.retain(|_, u| u.live > 0 || u.meter.0.elapsed().as_secs() < 12);
            let u = l.entry(key.clone()).or_insert_with(|| Upload {
                name,
                height,
                hash,
                need,
                keep,
                live: 0,
                bytes: 0,
                meter: (Instant::now(), 0, 0.0),
            });
            (u.live, u.need, u.keep) = (u.live + 1, need, keep);
        }
        let mine = {
            let mut p = t.person.lock();
            p.retain(|_, x| Arc::strong_count(x) > 1);
            p.entry(who)
                .or_insert_with(|| {
                    let x = Throttle::default();
                    x.set(t.person_kbps.load(SeqCst) as u32);
                    Arc::new(x)
                })
                .clone()
        };
        let (f, live) = (Arc::new(f), Live(self.clone(), key, (!home).then_some(need)));
        stream::unfold((a, f, live, mine, pass), move |(pos, f, live, mine, pass)| async move {
            let t = &live.0.transfers;
            if pos > b || t.is_cut(&pass) {
                return None;
            }
            let mut n = (b - pos + 1).min(256 * 1024) as usize;
            if home {
                t.up.total.fetch_add(n as u64, SeqCst);
            } else {
                n = t.order.turn(need, n).await;
                mine.take(n).await;
                t.up.take(n).await;
            }
            let f2 = f.clone();
            let r = tokio::task::spawn_blocking(move || {
                let mut v = vec![0u8; n];
                read_at(&f2, &mut v, pos).map(|_| Bytes::from(v))
            })
            .await
            .unwrap();
            if let Some(u) = live.0.transfers.uploads.lock().get_mut(&live.1) {
                u.bytes += n as u64;
            }
            Some((r, (pos + n as u64, f, live, mine, pass)))
        })
    }
    /// Fetches `info` or a piece of a lower quality from the PC that shared the film. Only that one is asked: what
    /// it makes can't be checked against the original's hash, so it has to come from whoever is trusted for it.
    pub(crate) async fn quality_fetch(self: &Arc<Self>, m: &Media, part: &str, need: usize) -> Result<Bytes> {
        let link = self.link()?;
        let kept = self.transfers.tickets.lock().get(&m.hash).filter(|x| x.0.elapsed().as_secs() < 20).map(|x| x.1.clone());
        let v = match kept {
            Some(v) => v,
            None => {
                let v = link.call("source.list", json!({"id": m.id, "keep": false})).await?;
                if let Some(n) = v["note"].as_str() {
                    bail!("{n}");
                }
                self.transfers.tickets.lock().insert(m.hash.clone(), (Instant::now(), v.clone()));
                v
            }
        };
        let sources: Vec<Source> = serde_json::from_value(v["sources"].clone())?;
        let s = sources.iter().find(|s| s.user == m.uploader).ok_or_else(|| anyhow!("Whoever shared this film is offline."))?;
        let (route, _) = self.route(&link, s, m, &v).await;
        let r = match &*route {
            Route::Direct(c, addr) => c
                .get(format!("https://{addr}/q/{}/{part}", m.hash))
                .header("x-afterlight-ticket", v["ticket"].as_str().unwrap_or("")),
            Route::Relay => link
                .http
                .get(format!("https://{}/relay/{}/{}", link.addr(), m.id, s.user))
                .bearer_auth(link.token())
                .header("x-afterlight-keep", "0")
                // An older version knows nothing of parts and would send the film itself: let it send little.
                .header("range", "bytes=0-0")
                .header("x-afterlight-part", part),
        }
        .header("x-afterlight-need", need.to_string())
        .send()
        .await;
        let r = r.and_then(|r| r.error_for_status()).inspect_err(|e| {
            if e.is_connect() || e.is_timeout() {
                self.transfers.routes.lock().remove(&s.user);
            }
        })?;
        let (mut body, mut got, t) = (r.bytes_stream(), bytes::BytesMut::new(), Instant::now());
        while let Some(b) = body.next().await {
            let b = b?;
            self.transfers.down.take(b.len()).await;
            got.extend_from_slice(&b);
            if got.len() > 64 << 20 {
                bail!("too much");
            }
        }
        self.transfers.count(&route, got.len());
        if let Some(l) = self.low(&m.hash) {
            l.judge.lock().learn(got.len(), t.elapsed().as_secs_f64());
        }
        Ok(got.freeze())
    }
    pub fn person_limit(&self, kbps: u32) {
        self.transfers.person_kbps.store(kbps as u64, SeqCst);
        for t in self.transfers.person.lock().values() {
            t.set(kbps);
        }
    }
    /// Who is taking what from this PC right now.
    pub fn uploads_view(&self) -> Vec<Value> {
        let mut l = self.transfers.uploads.lock();
        l.retain(|_, u| u.live > 0 || u.meter.0.elapsed().as_secs() < 12);
        l.iter_mut()
            .map(|(k, u)| {
                let dt = u.meter.0.elapsed().as_secs_f64();
                if dt > 0.9 && (u.live > 0 || u.bytes > u.meter.1) {
                    let now = (u.bytes - u.meter.1) as f64 / dt;
                    u.meter = (Instant::now(), u.bytes, if u.meter.2 == 0.0 { now } else { u.meter.2 * 0.5 + now * 0.5 });
                }
                let speed = if dt > 4.0 && u.live == 0 { 0.0 } else { u.meter.2 };
                json!({"who": k.0, "name": u.name, "hash": u.hash, "height": u.height, "keep": u.keep, "speed": speed, "sent": u.bytes, "urgent": u.need < LATER})
            })
            .collect()
    }
    /// Who may have which file, by a host's signature. A ticket is only good for the PCs named in it, so someone with a
    /// right to the same file in one room can't fetch it from the members of another.
    fn authorize(&self, ticket: &str, hash: &str) -> Option<(crate::store::LocalFile, Pass)> {
        self.store.hosts().iter().find_map(|h| {
            let t = afterlight_server::auth::verify_ticket(
                &h.ticket_key,
                ticket,
                now_ms() + self.link().map(|l| l.clock.lock().offset() as i64).unwrap_or(0),
            )
            .filter(|t| t.hash == hash && t.from.as_ref().is_some_and(|l| l.contains(&h.user)))?;
            let pass = Pass { who: t.user, host: h.fp.clone(), keep: t.keep, iat: t.iat };
            if self.transfers.is_cut(&pass) {
                return None;
            }
            Some((self.store.servable(hash, &h.fp)?, pass))
        })
    }
    /// The host took something back from this person: what is being sent to them stops, and older tickets are void.
    pub fn cut(&self, host: &str, user: &str, at: i64) {
        let mut l = self.transfers.cuts.lock();
        l.retain(|_, x| x.1.elapsed().as_secs() < 900);
        l.insert((host.into(), user.into()), (at, Instant::now()));
    }
    /// Answers a relay request by pushing the range out through our existing connection to the host.
    pub async fn relay_answer(self: Arc<Self>, v: Value) -> Result<()> {
        let link = self.link()?;
        let (hash, id) = (v["hash"].as_str().unwrap_or(""), v["id"].as_str().unwrap_or(""));
        let (f, t) = self.authorize(v["ticket"].as_str().unwrap_or(""), hash).ok_or_else(|| anyhow!("not shared"))?;
        let (a, b) = parse_range(v["range"].as_str().unwrap_or("bytes=0-"), f.size).ok_or_else(|| anyhow!("bad range"))?;
        if let Some(part) = v["part"].as_str().filter(|p| !p.is_empty()) {
            let send = |b: reqwest::Body| {
                link.http.post(format!("https://{}/relay-up/{id}", link.addr())).bearer_auth(link.token()).body(b).send()
            };
            let need = v["need"].as_u64().unwrap_or(1) as usize;
            match self.quality_part(&f, part).await {
                Ok(crate::quality::Part::Info(v)) => send(v.to_string().into()).await?,
                Ok(crate::quality::Part::Piece(p, h)) => {
                    let (fh, n) = (File::open(&p)?, std::fs::metadata(&p)?.len());
                    let name = f.path.file_name().unwrap_or_default().to_string_lossy().into();
                    let s = self.file_stream(fh, 0, n - 1, t, name, hash.into(), need, false, Some(h));
                    send(reqwest::Body::wrap_stream(s)).await?
                }
                // An empty answer says no at once, instead of leaving the friend to wait.
                Err(_) => send("".into()).await?,
            };
            return Ok(());
        }
        let body = self.file_stream(
            File::open(&f.path)?,
            a,
            b.min(a + MOST - 1),
            t,
            f.path.file_name().unwrap_or_default().to_string_lossy().into(),
            hash.into(),
            v["need"].as_u64().unwrap_or(1) as usize,
            false,
            None,
        );
        link.http
            .post(format!("https://{}/relay-up/{id}", link.addr()))
            .bearer_auth(link.token())
            .body(reqwest::Body::wrap_stream(body))
            .send()
            .await?;
        Ok(())
    }
}

pub struct Peers {
    /// The door only this PC can use. The port is the same at all of them.
    pub at: SocketAddr,
    pub fp: String,
    pub doors: afterlight_server::gate::Doors,
}
/// The only thing other people's computers can reach here: explicitly shared files, by content
/// hash, with a ticket signed by a host we belong to. No paths, no listings.
pub fn serve_peers(eng: Arc<Engine>, port: u16) -> Result<Peers> {
    #[derive(Clone)]
    struct S(Arc<Engine>, Arc<Semaphore>);
    async fn file(
        State(S(e, sem)): State<S>,
        P(hash): P<String>,
        ConnectInfo(from): ConnectInfo<SocketAddr>,
        h: HeaderMap,
    ) -> Response {
        let t = h.get("x-afterlight-ticket").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let Some((f, t)) = e.authorize(&t, &hash) else { return StatusCode::NOT_FOUND.into_response() };
        if e.transfers.is_greedy(&t.who) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let Ok(permit) = sem.try_acquire_owned() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
        let r = h.get(header::RANGE).and_then(|v| v.to_str().ok()).unwrap_or("bytes=0-");
        let Some((a, b)) = parse_range(r, f.size) else {
            return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{}", f.size))]).into_response();
        };
        let b = b.min(a + MOST - 1);
        let Ok(fh) = File::open(&f.path) else { return StatusCode::GONE.into_response() };
        let need = h.get("x-afterlight-need").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(SOON);
        let name = f.path.file_name().unwrap_or_default().to_string_lossy().into();
        let s = e.file_stream(fh, a, b, t, name, hash, need, crate::address_kind(from.ip()) == "lan", None).map(move |x| {
            let _ = &permit;
            x
        });
        respond(true, a, b, f.size, Body::from_stream(s))
    }
    /// The same film at a lower quality, piece by piece.
    async fn part(
        State(S(e, sem)): State<S>,
        P((hash, part)): P<(String, String)>,
        ConnectInfo(from): ConnectInfo<SocketAddr>,
        h: HeaderMap,
    ) -> Response {
        let head = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
        let Some((f, t)) = e.authorize(head("x-afterlight-ticket"), &hash) else { return StatusCode::NOT_FOUND.into_response() };
        if e.transfers.is_greedy(&t.who) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let Ok(permit) = sem.try_acquire_owned() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
        match e.quality_part(&f, &part).await {
            Ok(crate::quality::Part::Info(v)) => axum::Json(v).into_response(),
            Ok(crate::quality::Part::Piece(p, height)) => {
                let Ok(fh) = File::open(&p) else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
                let n = fh.metadata().map_or(0, |m| m.len());
                if n == 0 {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                let (need, name) = (head("x-afterlight-need").parse().unwrap_or(SOON), f.path.file_name().unwrap_or_default());
                let home = crate::address_kind(from.ip()) == "lan";
                let name = name.to_string_lossy().into();
                let s = e.file_stream(fh, 0, n - 1, t, name, hash, need, home, Some(height)).map(move |x| {
                    let _ = &permit;
                    x
                });
                respond(false, 0, n - 1, n, Body::from_stream(s))
            }
            Err(_) => {
                tracing::info!("couldn't serve a lower quality piece");
                StatusCode::SERVICE_UNAVAILABLE.into_response()
            }
        }
    }
    let (cfg, fp) = afterlight_server::identity(Some(&eng.dirs.data), "peer")?;
    let app = Router::new()
        .route("/ping", get(|| async { "ok" }))
        .route("/f/{hash}", get(file))
        .route("/q/{hash}/{*part}", get(part))
        .with_state(S(eng, Arc::new(Semaphore::new(64))));
    let doors = afterlight_server::gate::Doors::new(cfg, Default::default(), afterlight_server::only_current(app));
    let here = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let at = doors.first(here(port)).or_else(|_| doors.first(here(0)))?;
    Ok(Peers { at, fp, doors })
}
fn respond(partial: bool, a: u64, b: u64, size: u64, body: Body) -> Response {
    let mut r = Response::builder()
        .status(if partial { 206 } else { 200 })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, b - a + 1);
    if partial {
        r = r.header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}"));
    }
    r.body(body).unwrap()
}
/// Loopback-only bridge between the player and a transfer in progress. The path holds a random secret.
pub async fn serve_loopback(eng: Arc<Engine>) -> Result<u16> {
    async fn view(State(e): State<Arc<Engine>>, P((secret, hash)): P<(String, String)>, h: HeaderMap) -> Response {
        if secret != e.secret {
            return StatusCode::NOT_FOUND.into_response();
        }
        let going = e.transfers.map.lock().get(&hash).filter(|t| t.status() != Status::Done).cloned();
        let Some(t) = going else {
            // The stream finished and was moved to the cache while the player still used this URL.
            let Some(f) = e.store.file(&hash) else { return StatusCode::NOT_FOUND.into_response() };
            let (p, (a, b)) = match h.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|r| parse_range(r, f.size)) {
                Some(x) => (true, x),
                None => (false, (0, f.size - 1)),
            };
            let Ok(fh) = File::open(&f.path).map(Arc::new) else { return StatusCode::GONE.into_response() };
            let s = stream::unfold(a, move |pos| {
                let fh = fh.clone();
                async move {
                    if pos > b {
                        return None;
                    }
                    let n = (b - pos + 1).min(1 << 20) as usize;
                    let r = tokio::task::spawn_blocking(move || {
                        let mut v = vec![0u8; n];
                        read_at(&fh, &mut v, pos).map(|_| Bytes::from(v))
                    })
                    .await
                    .unwrap();
                    Some((r, pos + n as u64))
                }
            });
            return respond(p, a, b, f.size, Body::from_stream(s));
        };
        let size = t.media.size;
        let (p, (a, b)) = match h.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|r| parse_range(r, size)) {
            Some(x) => (true, x),
            None => (false, (0, size - 1)),
        };
        let Ok(f) = t.reader() else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
        let s = stream::unfold((a, t, f), move |(pos, t, f)| async move {
            if pos > b {
                return None;
            }
            let i = (pos / CHUNK) as usize;
            let hold = match t.chunk(i).await {
                Ok(w) => w,
                Err(e) => return Some((Err(std::io::Error::other(e.to_string())), (b + 1, t, f))),
            };
            let n = ((i as u64 + 1) * CHUNK - pos).min(b - pos + 1).min(1 << 20) as usize;
            let f2 = f.clone();
            let r = tokio::task::spawn_blocking(move || {
                let mut v = vec![0u8; n];
                read_at(&f2, &mut v, pos).map(|_| Bytes::from(v))
            })
            .await
            .unwrap();
            drop(hold);
            Some((r, (pos + n as u64, t, f)))
        });
        respond(p, a, b, size, Body::from_stream(s))
    }
    /// The playlist of a film watched at a lower quality, and its pieces.
    async fn low(State(e): State<Arc<Engine>>, P((secret, hash, file)): P<(String, String, String)>) -> Response {
        let Some(l) = e.low(&hash).filter(|_| secret == e.secret) else { return StatusCode::NOT_FOUND.into_response() };
        if file == "film.m3u8" {
            return ([(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")], l.playlist()).into_response();
        }
        let Some(n) = file.strip_suffix(".ts").and_then(|n| n.parse().ok()).filter(|n| *n < l.pieces()) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        match e.low_piece(&l, n).await {
            Ok(b) => ([(header::CONTENT_TYPE, "video/mp2t")], b).into_response(),
            Err(_) => StatusCode::GONE.into_response(),
        }
    }
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = l.local_addr()?.port();
    let app = Router::new().route("/v/{secret}/{hash}", get(view)).route("/q/{secret}/{hash}/{file}", get(low)).with_state(eng);
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(parse_range("bytes=2-4", 10), Some((2, 4)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(parse_range("bytes=5-99", 10), Some((5, 9)));
        for bad in ["bytes=10-", "bytes=4-2", "bytes=0-1,3-4", "items=0-1", "bytes=a-b"] {
            assert_eq!(parse_range(bad, 10), None, "{bad}");
        }
    }
    #[test]
    fn hostile_names() {
        assert_eq!(safe_name("../../Windows/System32/evil.exe"), "evil.exe");
        assert_eq!(safe_name(r"C:\Users\x\..\a.mkv"), "a.mkv");
        assert_eq!(safe_name("CON.mkv"), "_CON.mkv");
        assert_eq!(safe_name("a:stream?.mkv"), "a_stream_.mkv");
        assert_eq!(safe_name(".. "), "file");
        assert_eq!(safe_name("movie\u{202e}vkm.exe"), "movie_vkm.exe", "no right-to-left spoofing");
        assert!(safe_name(&("ش".repeat(300) + ".mkv")).ends_with(".mkv"));
    }
    #[tokio::test]
    async fn throttle_paces() {
        let t = Throttle::default();
        t.set(8000); // 1 MB/s
        let s = Instant::now();
        for _ in 0..5 {
            t.take(100_000).await;
        }
        assert!(s.elapsed() >= Duration::from_millis(380), "{:?}", s.elapsed());
    }
}
