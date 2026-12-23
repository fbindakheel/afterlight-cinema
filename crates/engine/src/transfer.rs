//! One chunked transfer core serves all three viewing modes. A "stream" fetches ahead of the
//! playhead into a bounded cache; a "download" fetches everything; both can be watched meanwhile
//! through a loopback URL. Every chunk is checked against the BLAKE3 manifest before use.
use crate::{Engine, net::Link, store::Row, tls};
use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use axum::{
    Router,
    body::Body,
    extract::{Path as P, State},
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
    dest: Mutex<PathBuf>,
    part: PathBuf,
    file: Mutex<Option<Arc<File>>>,
    manifest: Vec<[u8; 32]>,
    st: Mutex<St>,
    wake: Notify,
    changed: Notify,
    running: AtomicBool,
    sources: Mutex<Option<(Instant, Value)>>,
    pub created: i64,
    pub priority: AtomicI64,
}
struct St {
    have: Vec<bool>,
    busy: HashSet<usize>,
    wants: BTreeMap<usize, u32>,
    cursor: usize,
    status: Status,
    error: Option<String>,
    route: String,
    bytes: u64,
    meter: (Instant, u64, f64),
    rejected: u32,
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
    pub fn progress(&self) -> f64 {
        let s = self.st.lock();
        s.bytes as f64 / self.media.size as f64
    }
    pub fn nudge(&self) {
        *self.sources.lock() = None;
        self.wake.notify_waiters();
    }
    pub fn save(&self) -> Row {
        self.row()
    }
    fn complete(&self) -> bool {
        self.st.lock().have.iter().all(|x| *x)
    }
    /// Next chunk: something a player is blocked on, then ahead of the playhead, then the rest.
    fn pick(&self) -> Option<usize> {
        let mut s = self.st.lock();
        let free = |s: &St, i: usize| !s.have[i] && !s.busy.contains(&i);
        let n = s.have.len();
        let c = s.cursor.min(n - 1);
        let i = s.wants.keys().copied().find(|i| free(&s, *i)).or_else(|| match *self.kind.lock() {
            Kind::Stream => (c..n.min(c + AHEAD)).find(|i| free(&s, *i)),
            Kind::Download => (c..n).chain(0..c).find(|i| free(&s, *i)),
        })?;
        s.busy.insert(i);
        Some(i)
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
    pub fn view(&self) -> Value {
        let mut s = self.st.lock();
        let dt = s.meter.0.elapsed().as_secs_f64();
        if dt > 0.9 {
            let inst = (s.bytes.saturating_sub(s.meter.1)) as f64 / dt;
            s.meter = (Instant::now(), s.bytes, if s.meter.2 == 0.0 { inst } else { s.meter.2 * 0.6 + inst * 0.4 });
        }
        let speed = if s.status == Status::Active { s.meter.2 } else { 0.0 };
        json!({"hash": self.media.hash, "media": self.media.id, "room": self.media.room, "title": self.media.title, "name": self.media.name, "size": self.media.size, "done": s.bytes, "speed": speed,
            "eta": if speed > 1.0 { Some((self.media.size - s.bytes) as f64 / speed) } else { None }, "status": s.status.s(), "error": s.error, "route": s.route, "rejected": s.rejected,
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
    /// Waits for a chunk, asking for it first. Errors if the transfer stops for good.
    async fn chunk(&self, i: usize) -> Result<()> {
        struct Want<'a>(&'a Transfer, usize);
        impl Drop for Want<'_> {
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
        {
            let mut s = self.st.lock();
            s.cursor = i;
            if s.have[i] {
                return Ok(());
            }
            *s.wants.entry(i).or_default() += 1;
        }
        let _w = Want(self, i);
        loop {
            let n = self.changed.notified();
            tokio::pin!(n);
            n.as_mut().enable();
            {
                let s = self.st.lock();
                if s.have[i] {
                    return Ok(());
                }
                if s.status == Status::Failed {
                    bail!("transfer failed");
                }
            }
            self.wake.notify_waiters();
            let _ = tokio::time::timeout(Duration::from_secs(2), n).await;
        }
    }
}

enum Route {
    Direct(reqwest::Client, String),
    Relay,
}
#[derive(Default)]
pub struct Transfers {
    pub map: Mutex<HashMap<String, Arc<Transfer>>>,
    routes: Mutex<HashMap<String, (Instant, Arc<Route>)>>,
    clients: Mutex<HashMap<String, reqwest::Client>>,
    pub down: Throttle,
    pub up: Throttle,
    pub uploads: Mutex<HashMap<u64, Value>>,
    /// Skips direct routes; used to exercise the relay in tests.
    pub relay_only: AtomicBool,
    next: AtomicU64,
}

pub fn free_space(p: &Path) -> Option<u64> {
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
        if let Some(t) = self.transfers.map.lock().get(&media.hash).cloned() {
            // Asking to keep something that is being streamed upgrades it in place.
            if kind == Kind::Download && *t.kind.lock() == Kind::Stream {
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
        let manifest: Vec<[u8; 32]> = man.chunks_exact(32).map(|c| c.try_into().unwrap()).collect();
        if manifest.len() as u64 != media.size.div_ceil(CHUNK) {
            bail!("The file's integrity data is damaged. Ask the uploader to share it again.");
        }
        let dir = if kind == Kind::Download { self.download_dir() } else { self.dirs.cache.join("media") };
        std::fs::create_dir_all(&dir).context("Can't create the download folder.")?;
        if let Some(free) = free_space(&dir)
            && free < media.size + 512 * 1024 * 1024
        {
            bail!(
                "Not enough disk space. This file needs {:.1} GB and {:.1} GB is free.",
                media.size as f64 / 1e9,
                free as f64 / 1e9
            );
        }
        let dest = if kind == Kind::Download { unique(dir.join(safe_name(&media.name))) } else { dir.join(&media.hash) };
        let t = self.make_transfer(media, link.fp(), kind, dest, manifest, None, Status::Queued, None, 0, now_ms());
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
                status,
                error,
                route: String::new(),
                bytes,
                meter: (Instant::now(), bytes, 0.0),
                rejected: 0,
            }),
            media,
            host,
            kind: Mutex::new(kind),
            dest: Mutex::new(dest),
            part,
            file: Mutex::new(None),
            manifest,
            wake: Notify::new(),
            changed: Notify::new(),
            running: false.into(),
            sources: Mutex::new(None),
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
                r.manifest.chunks_exact(32).map(|c| c.try_into().unwrap()).collect(),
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
                    tracing::warn!("transfer {}: {x:#}", t.media.name);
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
        let serve = self.store.settings().serve_downloads;
        self.store.add_file(&t.media.hash, &t.host, &dest, if kept { "download" } else { "cache" }, serve)?;
        if serve
            && let Ok(l) = self.link()
            && l.fp() == t.host
        {
            let _ = l.call("source.set", json!({"hash": t.media.hash, "on": true})).await;
        }
        t.set(Status::Done, None);
        if !kept {
            self.transfers.map.lock().remove(&t.media.hash);
            let _ = self.store.drop_transfer(&t.media.hash);
            self.trim_cache();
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
            let Some(i) = t.pick() else {
                if t.complete() {
                    return Ok(());
                }
                let _ = tokio::time::timeout(Duration::from_millis(500), t.wake.notified()).await;
                continue;
            };
            let r = self.fetch_chunk(t, i, fails).await;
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

    async fn fetch_chunk(self: &Arc<Self>, t: &Arc<Transfer>, i: usize, fails: u32) -> Result<String> {
        let link = self.link()?;
        if link.fp() != t.host {
            bail!("Sign in to the host this file came from to continue.");
        }
        let cached = t.sources.lock().clone().filter(|c| c.0.elapsed() < Duration::from_secs(5)).map(|c| c.1);
        let v = match cached {
            Some(v) => v,
            None => {
                let v = link.call("source.list", json!({"id": t.media.id})).await?;
                *t.sources.lock() = Some((Instant::now(), v.clone()));
                v
            }
        };
        let sources: Vec<Source> = serde_json::from_value(v["sources"].clone())?;
        if sources.is_empty() {
            *t.sources.lock() = None;
            bail!("Nobody who has this file is online. It will continue when they come back.");
        }
        let s = &sources[(i + fails as usize) % sources.len()];
        let (route, label) = self.route(&link, s).await;
        let (a, n) = (i as u64 * CHUNK, t.len(i));
        self.transfers.down.take(n as usize).await;
        let req = match &*route {
            Route::Direct(c, addr) => c
                .get(format!("https://{addr}/f/{}", t.media.hash))
                .header("x-afterlight-ticket", v["ticket"].as_str().unwrap_or("")),
            Route::Relay => {
                link.http.get(format!("https://{}/relay/{}/{}", link.addr(), t.media.id, s.user)).bearer_auth(&link.token)
            }
        };
        let res =
            async { req.header("range", format!("bytes={a}-{}", a + n - 1)).send().await?.error_for_status()?.bytes().await }
                .await;
        let b = match res {
            Ok(b) => b,
            Err(e) => {
                self.transfers.routes.lock().remove(&s.user);
                *t.sources.lock() = None;
                tracing::debug!("chunk {i}: {e:?}");
                bail!("Lost the connection to the source. Retrying.");
            }
        };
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

    /// Direct if any advertised address answers with the right certificate, else through the host.
    async fn route(&self, link: &Link, s: &Source) -> (Arc<Route>, String) {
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
            let tries: Vec<_> = addrs
                .into_iter()
                .take(14)
                .map(|a| {
                    let c = c.clone();
                    Box::pin(async move {
                        c.get(format!("https://{a}/ping"))
                            .timeout(Duration::from_millis(2500))
                            .send()
                            .await?
                            .error_for_status()
                            .map(|_| a)
                    })
                })
                .collect();
            if !tries.is_empty()
                && let Ok((a, _)) = futures_util::future::select_ok(tries).await
            {
                route = Route::Direct(c, a);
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
        if self.transfers.map.lock().contains_key(hash)
            && let Some(t) = self.transfers.map.lock().get(hash)
        {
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
    /// Path or loopback URL the player should open, starting a stream if needed.
    pub async fn open_media(self: &Arc<Self>, m: &Media) -> Result<String> {
        if let Some(f) = self.store.file(&m.hash) {
            return Ok(f.path.to_string_lossy().into());
        }
        self.transfer_start(&m.id, Kind::Stream).await?;
        Ok(format!("http://127.0.0.1:{}/v/{}/{}", self.loopback_port.load(SeqCst), self.secret, m.hash))
    }

    fn file_stream(
        self: &Arc<Self>,
        f: File,
        a: u64,
        b: u64,
        who: String,
        name: String,
    ) -> impl Stream<Item = std::io::Result<Bytes>> + Send + 'static {
        struct Live(Arc<Engine>, u64);
        impl Drop for Live {
            fn drop(&mut self) {
                self.0.transfers.uploads.lock().remove(&self.1);
            }
        }
        let id = self.transfers.next.fetch_add(1, SeqCst);
        self.transfers.uploads.lock().insert(id, json!({"who": who, "name": name}));
        let (f, live) = (Arc::new(f), Live(self.clone(), id));
        stream::unfold((a, f, live), move |(pos, f, live)| async move {
            if pos > b {
                return None;
            }
            let n = (b - pos + 1).min(256 * 1024) as usize;
            live.0.transfers.up.take(n).await;
            let f2 = f.clone();
            let r = tokio::task::spawn_blocking(move || {
                let mut v = vec![0u8; n];
                read_at(&f2, &mut v, pos).map(|_| Bytes::from(v))
            })
            .await
            .unwrap();
            Some((r, (pos + n as u64, f, live)))
        })
    }
    fn authorize(&self, ticket: &str, hash: &str) -> Option<(crate::store::LocalFile, String)> {
        self.store.hosts().iter().find_map(|h| {
            let t = afterlight_server::auth::verify_ticket(
                &h.ticket_key,
                ticket,
                now_ms() + self.link().map(|l| l.clock.lock().offset() as i64).unwrap_or(0),
            )
            .filter(|t| t.hash == hash)?;
            Some((self.store.servable(hash, &h.fp)?, t.user))
        })
    }
    /// Answers a relay request by pushing the range out through our existing connection to the host.
    pub async fn relay_answer(self: Arc<Self>, v: Value) -> Result<()> {
        let link = self.link()?;
        let (hash, id) = (v["hash"].as_str().unwrap_or(""), v["id"].as_str().unwrap_or(""));
        let (f, who) = self.authorize(v["ticket"].as_str().unwrap_or(""), hash).ok_or_else(|| anyhow!("not shared"))?;
        let (a, b) = parse_range(v["range"].as_str().unwrap_or("bytes=0-"), f.size).ok_or_else(|| anyhow!("bad range"))?;
        let body =
            self.file_stream(File::open(&f.path)?, a, b, who, f.path.file_name().unwrap_or_default().to_string_lossy().into());
        link.http
            .post(format!("https://{}/relay-up/{id}", link.addr()))
            .bearer_auth(&link.token)
            .body(reqwest::Body::wrap_stream(body))
            .send()
            .await?;
        Ok(())
    }
}

/// The only thing other people's computers can reach here: explicitly shared files, by content
/// hash, with a ticket signed by a host we belong to. No paths, no listings.
pub async fn serve_peers(eng: Arc<Engine>, port: u16) -> Result<(u16, String, axum_server::Handle)> {
    #[derive(Clone)]
    struct S(Arc<Engine>, Arc<Semaphore>);
    async fn file(State(S(e, sem)): State<S>, P(hash): P<String>, h: HeaderMap) -> Response {
        let t = h.get("x-afterlight-ticket").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let Some((f, who)) = e.authorize(&t, &hash) else { return StatusCode::NOT_FOUND.into_response() };
        let Ok(permit) = sem.try_acquire_owned() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
        let (partial, (a, b)) = match h.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            Some(r) => match parse_range(r, f.size) {
                Some(x) => (true, x),
                None => {
                    return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{}", f.size))])
                        .into_response();
                }
            },
            None => (false, (0, f.size - 1)),
        };
        let Ok(fh) = File::open(&f.path) else { return StatusCode::GONE.into_response() };
        let s = e.file_stream(fh, a, b, who, f.path.file_name().unwrap_or_default().to_string_lossy().into()).map(move |x| {
            let _ = &permit;
            x
        });
        respond(partial, a, b, f.size, Body::from_stream(s))
    }
    let (cfg, fp) = afterlight_server::identity(Some(&eng.dirs.data), "peer")?;
    let l = std::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
        .or_else(|_| std::net::TcpListener::bind("0.0.0.0:0"))?;
    l.set_nonblocking(true)?;
    let port = l.local_addr()?.port();
    let app = Router::new()
        .route("/ping", get(|| async { "ok" }))
        .route("/f/{hash}", get(file))
        .with_state(S(eng, Arc::new(Semaphore::new(64))));
    let h = axum_server::Handle::new();
    tokio::spawn(
        axum_server::from_tcp_rustls(l, axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(cfg)))
            .handle(h.clone())
            .serve(app.into_make_service()),
    );
    Ok((port, fp, h))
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
        let Some(t) = e.transfers.map.lock().get(&hash).cloned() else {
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
        let Ok(f) = t.handle() else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
        let s = stream::unfold((a, t, f), move |(pos, t, f)| async move {
            if pos > b {
                return None;
            }
            let i = (pos / CHUNK) as usize;
            if let Err(e) = t.chunk(i).await {
                return Some((Err(std::io::Error::other(e.to_string())), (b + 1, t, f)));
            }
            let n = ((i as u64 + 1) * CHUNK - pos).min(b - pos + 1).min(1 << 20) as usize;
            let f2 = f.clone();
            let r = tokio::task::spawn_blocking(move || {
                let mut v = vec![0u8; n];
                read_at(&f2, &mut v, pos).map(|_| Bytes::from(v))
            })
            .await
            .unwrap();
            Some((r, (pos + n as u64, t, f)))
        });
        respond(p, a, b, size, Body::from_stream(s))
    }
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = l.local_addr()?.port();
    let app = Router::new().route("/v/{secret}/{hash}", get(view)).with_state(eng);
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
