//! Lower-quality streams for friends with a slow connection.
//!
//! The PC that shared the film re-encodes it in four-second pieces with the bundled FFmpeg, only as far ahead
//! as somebody needs. The friend's player reads one continuous playlist from its own PC, and each piece may
//! have another size, so quality changes without the player noticing. Originals are never touched, and nothing
//! of this runs until someone asks for it.
use crate::Engine;
use crate::tools;
use afterlight_protocol::*;
use anyhow::{Result, anyhow, bail};
use bytes::Bytes;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, sync::Notify};

/// Seconds in a piece.
pub const PIECE: f64 = 4.0;
/// Pieces an encoder may be ahead of the last one asked for.
const LEAD: usize = 6;
/// Added to every timestamp, so that none is ever negative. The session takes it away again.
pub const BASE: f64 = 10.0;
/// Picture height as people name it, and kilobits per second for the picture.
const LADDER: [(u32, u32); 6] = [(2160, 14_000), (1440, 8_000), (1080, 4_500), (720, 2_400), (480, 1_150), (360, 600)];
/// Kilobits per second for each soundtrack.
const SOUND: u32 = 112;
const TRACKS: usize = 4;
/// The most that all pieces kept for reuse may take on disk.
const KEEP: u64 = 2_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rung {
    pub height: u32,
    /// Everything together, in kilobits per second.
    pub kbps: u32,
}
/// What a wide film is called: 1920×800 is still 1080p.
pub fn named_height(i: &MediaInfo) -> u32 {
    i.height.max(i.width * 9 / 16)
}
/// The qualities worth offering for a film. Nothing larger than the original, and nothing that would save little.
pub fn ladder(i: &MediaInfo, size: u64) -> Vec<Rung> {
    // Some Dolby Vision films have no ordinary picture to start from; their colors would come out wrong.
    if i.duration < 1.0 || i.height == 0 || i.hdr.as_deref() == Some("Dolby Vision") {
        return vec![];
    }
    let (own, sound) = ((size as f64 * 8.0 / i.duration / 1000.0) as u32, SOUND * i.audio.len().clamp(1, TRACKS) as u32);
    LADDER
        .iter()
        .filter(|(h, _)| *h <= named_height(i) + 8)
        // Transport and the encoder's own variation add a little.
        .map(|(h, v)| Rung { height: *h, kbps: (v + sound) * 106 / 100 })
        .filter(|r| r.kbps < own * 8 / 10)
        .collect()
}

// ── The PC that has the film ──────────────────────────────────────────────────

/// Encoders in order of preference, by the name FFmpeg gives them, with what to call them.
const KINDS: &[(&str, &str)] = &[
    ("h264_nvenc", "NVIDIA NVENC"),
    ("h264_qsv", "Intel Quick Sync"),
    ("h264_amf", "AMD AMF"),
    #[cfg(windows)]
    ("h264_mf", "Processor"),
    ("libopenh264", "Processor"),
    // Never in the released app, whose FFmpeg has no GPL parts. Development machines have it.
    ("libx264", "Processor"),
];
fn on_gpu(kind: &str) -> bool {
    matches!(kind, "h264_nvenc" | "h264_qsv" | "h264_amf")
}
/// Options that make each encoder put a full picture exactly where it is told, and nowhere it would surprise.
fn tuning(kind: &str) -> &'static [&'static str] {
    match kind {
        "h264_nvenc" => &["-preset", "p4", "-rc", "vbr", "-forced-idr", "1", "-no-scenecut", "1"],
        "h264_qsv" => &["-preset", "veryfast", "-forced_idr", "1"],
        "h264_amf" => &["-quality", "speed", "-rc", "vbr_peak", "-forced_idr", "1"],
        "h264_mf" => &["-hw_encoding", "0", "-rate_control", "pc_vbr", "-scenario", "display_remoting"],
        "libx264" => &["-preset", "veryfast", "-forced-idr", "1", "-sc_threshold", "0"],
        _ => &[],
    }
}

#[derive(Default)]
pub struct Encoders {
    /// By file and height.
    live: Mutex<HashMap<(String, u32), Arc<Encoder>>>,
    /// Encoders that work on this PC, best first. Tried once, when first needed.
    works: tokio::sync::Mutex<Option<Vec<&'static str>>>,
    /// Turns out not to work after all.
    broken: Mutex<Vec<&'static str>>,
}
struct Encoder {
    dir: PathBuf,
    s: Mutex<Work>,
    /// A piece was finished, or the work stopped.
    changed: Notify,
    /// Somebody wants more. A signal of its own, so that whoever waits for a piece doesn't wake itself.
    asked: Notify,
}
struct Work {
    /// Bytes of each finished piece on disk.
    have: BTreeMap<usize, u64>,
    /// First piece of the present run, and the one being made. None when nothing runs.
    run: Option<(usize, usize)>,
    /// Counts runs, so that an old one can tell it was replaced.
    turn: u64,
    wanted: usize,
    seen: Instant,
    started: Instant,
    kind: &'static str,
    /// Seconds of film made per second.
    speed: f64,
    error: Option<String>,
    task: Option<tokio::task::JoinHandle<()>>,
}
impl Drop for Encoder {
    fn drop(&mut self) {
        if let Some(t) = self.s.lock().task.take() {
            t.abort(); // takes FFmpeg with it
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Finds where pieces begin in a transport stream: at full pictures whose time passes the next multiple of four.
struct Cutter {
    /// The tables a player needs first, repeated at the start of every piece.
    tables: Vec<u8>,
    pmt: u16,
    video: u16,
    at: usize,
    buf: Vec<u8>,
}
impl Cutter {
    fn new(first: usize) -> Self {
        Cutter { tables: vec![], pmt: 0x1fff, video: 0x1fff, at: first, buf: vec![] }
    }
    /// Takes one 188-byte packet. Returns a finished piece when this packet begins the next.
    fn packet(&mut self, p: &[u8]) -> Option<(usize, Vec<u8>)> {
        let pid = u16::from(p[1] & 0x1f) << 8 | u16::from(p[2]);
        let (start, extra) = (p[1] & 0x40 != 0, p[3] & 0x20 != 0);
        let body = if extra { 5 + p[4] as usize } else { 4 };
        if start && (pid == 0 || pid == self.pmt) && self.tables.len() < 376 {
            // Sections start after a pointer byte; the first program's table is all there is.
            let t = p.get(body + 1 + *p.get(body)? as usize..)?;
            if pid == 0 {
                self.pmt = u16::from(*t.get(10)? & 0x1f) << 8 | u16::from(*t.get(11)?);
                self.tables = p.to_vec();
            } else {
                let mut i = 12 + (usize::from(*t.get(10)? & 0x0f) << 8 | usize::from(*t.get(11)?));
                let end = 3 + (usize::from(t[1] & 0x0f) << 8 | usize::from(t[2])) - 4;
                while i + 5 <= end.min(t.len()) {
                    if t[i] == 0x1b {
                        self.video = u16::from(t[i + 1] & 0x1f) << 8 | u16::from(t[i + 2]);
                        break;
                    }
                    i += 5 + (usize::from(t[i + 3] & 0x0f) << 8 | usize::from(t[i + 4]));
                }
                self.tables.extend_from_slice(p);
            }
        }
        let mut done = None;
        if pid == self.video
            && start
            && extra
            && p[4] > 0
            && p[5] & 0x40 != 0
            && let Some(t) = pts(p.get(body..)?)
        {
            let n = ((t - BASE + 0.1) / PIECE).max(0.0) as usize;
            if n > self.at {
                done = Some((self.at, std::mem::replace(&mut self.buf, self.tables.clone())));
                self.at = n;
            }
        }
        self.buf.extend_from_slice(p);
        done
    }
}
/// Presentation time, in seconds, of the packet a PES header introduces.
fn pts(h: &[u8]) -> Option<f64> {
    if h.len() < 14 || h[..3] != [0, 0, 1] || h[7] & 0x80 == 0 {
        return None;
    }
    let b = |i: usize| u64::from(h[i]);
    Some(((b(9) >> 1 & 7) << 30 | b(10) << 22 | (b(11) >> 1) << 15 | b(12) << 7 | b(13) >> 1) as f64 / 90_000.0)
}

impl Engine {
    /// Tries each encoder on a few empty frames. What a graphics card's name promises isn't always so.
    async fn encoders(&self) -> Vec<&'static str> {
        let mut g = self.quality.works.lock().await;
        if g.is_none() {
            let mut ok = vec![];
            for (k, _) in KINDS {
                let Ok(mut c) = tools::no_film(&self.tool("ffmpeg")) else { break };
                c.args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=640x360:r=24:d=0.4",
                    "-pix_fmt",
                    "yuv420p",
                ]);
                c.args(["-c:v", k]).args(tuning(k)).args(["-b:v", "600k", "-f", "null", "-"]);
                if c.run(tools::Trust::Maker, Duration::from_secs(12)).await.is_ok_and(|o| o.status.success()) {
                    ok.push(*k);
                    // One that uses the processor is enough to fall back on.
                    if !on_gpu(k) {
                        break;
                    }
                }
            }
            tracing::info!("video encoders that work here: {ok:?}");
            *g = Some(ok);
        }
        let bad = self.quality.broken.lock().clone();
        g.as_ref().unwrap().iter().copied().filter(|k| !bad.contains(k)).collect()
    }
    /// What this PC offers for a file it shares, for a friend who holds a valid ticket.
    async fn quality_info(&self, f: &Path, size: u64) -> Result<Value> {
        if self.store.settings().max_encoders == 0 {
            return Ok(json!({"rungs": [], "why": "off"}));
        }
        let kinds = self.encoders().await;
        let Some(k) = kinds.first() else { return Ok(json!({"rungs": [], "why": "encoder"})) };
        let i = crate::media::probe(&self.tool("ffprobe"), f).await?;
        Ok(json!({"rungs": ladder(&i, size), "gpu": on_gpu(k)}))
    }
    /// One piece of a file at one height, made now if need be.
    async fn piece(self: &Arc<Self>, hash: &str, src: &Path, size: u64, height: u32, n: usize) -> Result<PathBuf> {
        let key = (hash.to_string(), height);
        let have = self.quality.live.lock().get(&key).cloned();
        let e = match have {
            Some(e) => e,
            None => {
                let info = crate::media::probe(&self.tool("ffprobe"), src).await?;
                if !ladder(&info, size).iter().any(|r| r.height == height) {
                    bail!("not offered");
                }
                let mut l = self.quality.live.lock();
                let max = self.store.settings().max_encoders as usize;
                // A viewer asks for a piece every few seconds, so one not asked for a while was left for another size.
                if l.values().filter(|e| e.s.lock().seen.elapsed().as_secs() < 10).count() >= max {
                    bail!("busy");
                }
                if l.values().filter(|e| e.s.lock().run.is_some()).count() >= max {
                    let mut idle: Vec<_> = l.values().filter(|e| e.s.lock().run.is_some()).cloned().collect();
                    idle.sort_by_key(|e| e.s.lock().seen);
                    idle[0].stop();
                }
                let dir = self.dirs.cache.join("quality").join(format!("{}-{height}", &hash[..16.min(hash.len())]));
                let now = Instant::now();
                l.entry(key.clone())
                    .or_insert_with(|| {
                        let s = Work {
                            have: BTreeMap::new(),
                            run: None,
                            turn: 0,
                            wanted: n,
                            seen: now,
                            started: now,
                            kind: "",
                            speed: 0.0,
                            error: None,
                            task: None,
                        };
                        Arc::new(Encoder { dir, s: Mutex::new(s), changed: Notify::new(), asked: Notify::new() })
                    })
                    .clone()
            }
        };
        self.quality_tidy();
        let until = Instant::now() + Duration::from_secs(40);
        loop {
            let news = e.changed.notified();
            tokio::pin!(news);
            news.as_mut().enable();
            let start = {
                let mut s = e.s.lock();
                (s.seen, s.wanted) = (Instant::now(), n);
                if s.have.contains_key(&n) {
                    e.asked.notify_waiters(); // the encoder may go on
                    return Ok(e.dir.join(format!("{n}.ts")));
                }
                if let Some(x) = s.error.take() {
                    bail!("{x}");
                }
                // Coming up soon, or is it quicker to start again from here?
                let soon = s.run.is_some_and(|(_, at)| (at..=at + LEAD + 2).contains(&n));
                !soon && (s.run.is_none() || s.started.elapsed() > Duration::from_secs(2))
            };
            e.asked.notify_waiters();
            if start {
                self.encode(&e, src, size, height, n).await?;
            }
            if Instant::now() > until {
                bail!("too slow");
            }
            let _ = tokio::time::timeout(Duration::from_secs(1), news).await;
        }
    }
    async fn encode(self: &Arc<Self>, e: &Arc<Encoder>, src: &Path, size: u64, height: u32, first: usize) -> Result<()> {
        let kind = *self.encoders().await.first().ok_or_else(|| anyhow!("no encoder"))?;
        let info = crate::media::probe(&self.tool("ffprobe"), src).await?;
        let kbps = LADDER.iter().find(|x| x.0 == height).map(|x| x.1).ok_or_else(|| anyhow!("not offered"))?;
        let _ = size;
        std::fs::create_dir_all(&e.dir)?;
        let (from, w) = (first as f64 * PIECE, height * 16 / 9);
        let start = crate::media::starts_at(&self.tool("ffprobe"), src).await;
        // Every picture keeps the very time it has in the original. The first counts as zero, because the
        // player finds pieces by their distance from it.
        let mut fit = if first == 0 { "setpts='if(eq(N,0),0,PTS)'," } else { "" }.to_string();
        fit += &format!("scale=w='min(iw,{w})':h='min(ih,{height})':force_original_aspect_ratio=decrease:force_divisible_by=2");
        if info.hdr.is_some() {
            // An HDR film sent as it is would look grey on the ordinary picture this makes.
            fit += ",zscale=t=linear:npl=100,tonemap=hable:desat=0,zscale=p=bt709:t=bt709:m=bt709:r=tv";
        }
        fit += ",format=yuv420p";
        let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).clamp(1, 8).to_string();
        // The film may have been replaced since it was looked at.
        crate::media::own_content(src)?;
        let mut c = tools::film(&self.tool("ffmpeg"), src)?;
        c.args(["-v", "error", "-nostdin", "-threads", &threads]);
        if on_gpu(kind) {
            c.args(["-hwaccel", "auto"]);
        }
        c.args(["-seek_timestamp", "1", "-ss", &format!("{:.3}", from + start)]).input().args(["-map", "0:v:0"]);
        for i in 0..info.audio.len().min(TRACKS) {
            c.args(["-map", &format!("0:a:{i}")]);
        }
        c.args(["-sn", "-dn", "-map_chapters", "-1", "-vf", &fit, "-c:v", kind, "-threads", &threads]).args(tuning(kind));
        c.args(["-b:v", &format!("{kbps}k"), "-maxrate", &format!("{}k", kbps * 5 / 4), "-bufsize", &format!("{}k", kbps * 2)]);
        c.args(["-fps_mode", "passthrough", "-enc_time_base", "1:90000"]);
        c.args(["-bf", "0", "-g", "9999", "-force_key_frames", &format!("expr:gte(t,n_forced*{PIECE})")]);
        c.args(["-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", &format!("{SOUND}k")]);
        c.args(["-avoid_negative_ts", "disabled", "-output_ts_offset", &format!("{:.3}", from + BASE)]);
        c.args(["-muxdelay", "0", "-muxpreload", "0", "-pat_period", "1", "-f", "mpegts", "pipe:1"]);
        let turn = {
            let mut s = e.s.lock();
            if let Some(t) = s.task.take() {
                t.abort();
            }
            s.turn += 1;
            (s.run, s.started, s.kind, s.error) = (Some((first, first)), Instant::now(), kind, None);
            s.turn
        };
        let mut child = c.spawn(None, tools::Trust::Maker)?;
        let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let last = ((info.duration / PIECE).ceil() as usize).max(1) - 1;
        let (me, weak) = (Arc::downgrade(self), Arc::downgrade(e));
        let task = tokio::spawn(async move {
            let said = tokio::spawn(async move {
                // Drain without retaining output, which may contain a private media name or path.
                let _ = tokio::io::copy(&mut err, &mut tokio::io::sink()).await;
            });
            let (mut cut, mut b, mut left) = (Cutter::new(first), vec![0u8; 188 * 700], 0usize);
            let (mut made, mut busy) = (0usize, Instant::now());
            while let Ok(k) = out.read(&mut b[left..]).await {
                let Some(e) = weak.upgrade() else { return };
                if k == 0 {
                    break;
                }
                let have = left + k;
                let whole = have - have % 188;
                for p in b[..whole].as_chunks::<188>().0 {
                    if let Some((n, piece)) = cut.packet(p) {
                        made += 1;
                        if !e.keep(turn, n, piece, busy.elapsed()).await {
                            return;
                        }
                        // Far enough ahead: not reading is what makes FFmpeg wait.
                        if !e.pause(turn, n + 1).await {
                            return;
                        }
                        busy = Instant::now();
                    }
                }
                b.copy_within(whole..have, 0);
                left = have - whole;
            }
            let ok = child.wait().await.is_ok_and(|s| s.success());
            let Some(e) = weak.upgrade() else { return };
            if ok && !cut.buf.is_empty() {
                let n = cut.at;
                // The end of the film may fall short of its stated length; nobody should wait for the rest.
                e.keep(turn, n, std::mem::take(&mut cut.buf), busy.elapsed()).await;
                for n in n + 1..=last {
                    e.keep(turn, n, cut.tables.clone(), Duration::ZERO).await;
                }
            }
            let _ = said.await;
            {
                let mut s = e.s.lock();
                if s.turn != turn {
                    return;
                }
                s.run = None;
                if !ok {
                    tracing::warn!(encoder = %kind, pieces = made, "encoding stopped");
                    if made == 0 {
                        s.error = Some("encoder".into());
                        // A driver that refuses this film: use the next best from here on.
                        if let Some(x) = me.upgrade() {
                            x.quality.broken.lock().push(kind);
                            x.emit(json!({"t":"host"}));
                        }
                    }
                }
            }
            e.changed.notify_waiters();
        });
        e.s.lock().task = Some(task);
        Ok(())
    }
    /// Stops encoders nobody listens to and gives their space back.
    pub fn quality_tidy(&self) {
        let mut l = self.quality.live.lock();
        l.retain(|_, e| {
            let quiet = e.s.lock().seen.elapsed().as_secs();
            if quiet > 45 {
                e.stop();
            }
            quiet < 600
        });
        let mut left = KEEP / l.len().max(1) as u64;
        for e in l.values() {
            let mut s = e.s.lock();
            // What was watched longest ago goes first.
            let (w, mut sum) = (s.wanted, s.have.values().sum::<u64>());
            while sum > left {
                let Some((n, b)) = s.have.iter().find(|(n, _)| **n + 4 < w).map(|(n, b)| (*n, *b)) else { break };
                s.have.remove(&n);
                sum -= b;
                let _ = std::fs::remove_file(e.dir.join(format!("{n}.ts")));
            }
            left = left.max(1);
        }
    }
    /// What this PC is encoding, for the hosting page.
    pub fn encoders_view(&self) -> Vec<Value> {
        self.quality
            .live
            .lock()
            .iter()
            .filter_map(|((hash, h), e)| {
                let s = e.s.lock();
                (s.seen.elapsed().as_secs() < 45).then(|| {
                    json!({"hash": hash, "height": h, "gpu": on_gpu(s.kind), "speed": s.speed, "kbps": s.have.values().sum::<u64>() as f64 * 8.0 / 1000.0 / PIECE / s.have.len().max(1) as f64, "running": s.run.is_some(),
                "method": KINDS.iter().find(|k| k.0 == s.kind).map(|k| k.1)})
                })
            })
            .collect()
    }
    /// Answers for one part of a shared file: `info`, or a height and a piece such as `720/12`.
    /// The caller has checked the ticket.
    pub(crate) async fn quality_part(self: &Arc<Self>, f: &crate::store::LocalFile, part: &str) -> Result<Part> {
        if part == "info" {
            return Ok(Part::Info(self.quality_info(&f.path, f.size).await?));
        }
        let (h, n) =
            part.split_once('/').and_then(|(h, n)| Some((h.parse().ok()?, n.parse().ok()?))).ok_or_else(|| anyhow!("?"))?;
        if n > 100_000 {
            bail!("?");
        }
        Ok(Part::Piece(self.piece(&f.hash, &f.path, f.size, h, n).await?, h))
    }
}
pub(crate) enum Part {
    Info(Value),
    Piece(PathBuf, u32),
}
impl Encoder {
    /// Ends the work and keeps what it made.
    fn stop(&self) {
        let mut s = self.s.lock();
        if let Some(t) = s.task.take() {
            t.abort();
            (s.run, s.turn) = (None, s.turn + 1);
        }
    }
    /// Files a finished piece. False once another run has taken over.
    async fn keep(&self, turn: u64, n: usize, b: Vec<u8>, took: Duration) -> bool {
        let (tmp, to, len) = (self.dir.join(format!("{turn}-{n}.part")), self.dir.join(format!("{n}.ts")), b.len() as u64);
        if self.s.lock().turn != turn {
            return false;
        }
        let r = async {
            tokio::fs::write(&tmp, b).await?;
            tokio::fs::rename(&tmp, &to).await
        };
        if let Err(x) = r.await {
            self.s.lock().error = Some(format!("disk: {x}"));
            self.changed.notify_waiters();
            return false;
        }
        {
            let mut s = self.s.lock();
            if s.turn != turn {
                return false;
            }
            s.have.insert(n, len);
            if let Some(r) = &mut s.run {
                r.1 = n + 1;
            }
            if took > Duration::ZERO {
                let x = PIECE / took.as_secs_f64().max(0.001);
                s.speed = if s.speed == 0.0 { x } else { s.speed * 0.6 + x * 0.4 };
            }
        }
        self.changed.notify_waiters();
        true
    }
    /// Waits while the encoder is far enough ahead.
    async fn pause(&self, turn: u64, next: usize) -> bool {
        loop {
            let n = self.asked.notified();
            tokio::pin!(n);
            n.as_mut().enable();
            {
                let s = self.s.lock();
                if s.turn != turn {
                    return false;
                }
                if next <= s.wanted + LEAD {
                    return true;
                }
            }
            let _ = tokio::time::timeout(Duration::from_secs(5), n).await;
        }
    }
}

// ── The friend who watches ────────────────────────────────────────────────────

/// Decides the size of the next piece from what the last ones took to arrive.
#[derive(Default, Debug)]
pub struct Judge {
    /// Bytes per second.
    pub speed: f64,
    pub now: u32,
    /// Seconds the player has in hand.
    pub buffered: f64,
    changed: Option<Instant>,
    /// Heights that couldn't be had in time, and until when to leave them alone.
    barred: Vec<(u32, Instant)>,
}
impl Judge {
    pub fn starting_at(speed: f64) -> Self {
        Judge { speed, ..Default::default() }
    }
    pub fn learn(&mut self, bytes: usize, secs: f64) {
        if bytes < 20_000 {
            return;
        }
        let x = bytes as f64 / secs.max(0.001);
        // Believe bad news sooner than good news.
        let k = if x < self.speed { 0.5 } else { 0.25 };
        self.speed = if self.speed == 0.0 { x } else { self.speed * (1.0 - k) + x * k };
    }
    pub fn bar(&mut self, h: u32) {
        self.barred.push((h, Instant::now() + Duration::from_secs(90)));
        self.changed = None;
    }
    pub fn choose(&mut self, rungs: &[Rung], pick: Option<u32>) -> u32 {
        self.barred.retain(|b| b.1 > Instant::now());
        let open: Vec<Rung> = rungs.iter().copied().filter(|r| !self.barred.iter().any(|b| b.0 == r.height)).collect();
        let l = if open.is_empty() { rungs } else { &open };
        let small = l.last().map_or(0, |r| r.height);
        if let Some(p) = pick.filter(|_| !l.is_empty()) {
            // The one they asked for, or the nearest below it.
            self.now = l.iter().find(|r| r.height <= p).map_or(small, |r| r.height);
            return self.now;
        }
        let kbps = self.speed * 8.0 / 1000.0;
        let fits = |part: f64| l.iter().find(|r| f64::from(r.kbps) <= kbps * part).map_or(small, |r| r.height);
        let settled = self.changed.is_none_or(|t| t.elapsed() > Duration::from_secs(16));
        let known = l.iter().any(|r| r.height == self.now);
        let next = if !known {
            // Modest at first: the film starts sooner, and a better picture follows.
            fits(0.5)
        } else {
            let (down, up) = (fits(0.85), fits(0.65));
            if down < self.now && (settled || self.buffered < 8.0) {
                fits(0.7)
            } else if up > self.now && settled && self.buffered > 10.0 {
                // One step at a time, so a short burst doesn't throw it.
                l.iter().rev().find(|r| r.height > self.now).map_or(self.now, |r| r.height)
            } else {
                self.now
            }
        };
        if next != self.now {
            (self.now, self.changed) = (next, Some(Instant::now()));
        }
        next
    }
}
/// A film this PC is watching at a lower quality.
pub struct Low {
    pub media: Media,
    pub rungs: Vec<Rung>,
    pub pick: Mutex<Option<u32>>,
    pub judge: Mutex<Judge>,
    pub gpu: bool,
}
impl Low {
    pub fn pieces(&self) -> usize {
        ((self.media.info.duration / PIECE).ceil() as usize).max(1)
    }
    pub fn playlist(&self) -> String {
        let (n, dur) = (self.pieces(), self.media.info.duration);
        let mut s = format!(
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:{PIECE}\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MEDIA-SEQUENCE:0\n"
        );
        for i in 0..n {
            let len = if i + 1 == n { (dur - i as f64 * PIECE).max(0.1) } else { PIECE };
            s += &format!("#EXTINF:{len:.3},\n{i}.ts\n");
        }
        s + "#EXT-X-ENDLIST\n"
    }
}

/// A transport stream from start to end. The player's demuxer guesses what it is given, so nothing else may
/// reach it: a playlist in disguise could make it open other files and addresses.
fn is_video(b: &[u8]) -> bool {
    b.len() >= 376 && b.len().is_multiple_of(188) && b.as_chunks::<188>().0.iter().all(|p| p[0] == 0x47)
}

impl Engine {
    /// Asks the PC that shared the film what it offers. An empty list when it can't, won't, or runs an older version.
    pub async fn quality_offer(self: &Arc<Self>, m: &Media) -> (Vec<Rung>, bool) {
        if let Some((t, r, g)) = self.offers.lock().get(&m.hash)
            && t.elapsed() < Duration::from_secs(if r.is_empty() { 20 } else { 300 })
        {
            return (r.clone(), *g);
        }
        #[derive(Deserialize)]
        struct Offer {
            rungs: Vec<Rung>,
            #[serde(default)]
            gpu: bool,
        }
        let r = tokio::time::timeout(Duration::from_secs(15), self.quality_fetch(m, "info", 0)).await;
        let o = r
            .ok()
            .and_then(Result::ok)
            .and_then(|b| serde_json::from_slice::<Offer>(&b).ok())
            .unwrap_or(Offer { rungs: vec![], gpu: false });
        // Checked against what this film can have, whatever the answer says.
        let good = ladder(&m.info, m.size);
        let rungs: Vec<Rung> = o.rungs.into_iter().filter(|r| good.contains(r)).collect();
        self.offers.lock().insert(m.hash.clone(), (Instant::now(), rungs.clone(), o.gpu));
        (rungs, o.gpu)
    }
    pub(crate) fn low(&self, hash: &str) -> Option<Arc<Low>> {
        self.play.low.lock().clone().filter(|l| l.media.hash == hash)
    }
    /// Gets a piece for the player here, however long that takes. Skipping one would leave a hole in the film.
    pub(crate) async fn low_piece(self: &Arc<Self>, l: &Arc<Low>, n: usize) -> Result<Bytes> {
        let mut fails = 0u32;
        loop {
            if !self.play.low.lock().as_ref().is_some_and(|x| Arc::ptr_eq(x, l)) {
                bail!("stopped");
            }
            let (h, need) = {
                let mut j = l.judge.lock();
                let h = j.choose(&l.rungs, *l.pick.lock());
                (
                    h,
                    match j.buffered {
                        x if x < 10.0 => crate::transfer::NOW,
                        x if x < 30.0 => crate::transfer::SOON,
                        _ => crate::transfer::LATER,
                    },
                )
            };
            let t = Instant::now();
            let r = tokio::time::timeout(
                Duration::from_secs(20 + 10 * u64::from(fails.min(3))),
                self.quality_fetch(&l.media, &format!("{h}/{n}"), need),
            )
            .await;
            match r {
                Ok(Ok(b)) if is_video(&b) => {
                    self.tick.notify_one();
                    return Ok(b);
                }
                r => {
                    fails += 1;
                    let why = match r {
                        Ok(Err(_)) => "request failed",
                        Ok(Ok(_)) => "invalid video",
                        Err(_) => "timed out",
                    };
                    tracing::info!(piece = n, height = h, reason = why, "lower quality piece unavailable");
                    if fails.is_multiple_of(2) || t.elapsed() > Duration::from_secs(15) {
                        l.judge.lock().bar(h);
                    }
                    self.transfers.forget_sources();
                    tokio::time::sleep(Duration::from_millis(300 * u64::from(fails.min(10)))).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn film(w: u32, h: u32) -> MediaInfo {
        MediaInfo { duration: 1000.0, width: w, height: h, audio: vec![TrackInfo::default()], ..Default::default() }
    }
    #[test]
    fn offers_only_what_makes_sense() {
        let hs = |i: &MediaInfo, mbit: u64| ladder(i, mbit * 125_000 * 1000).iter().map(|r| r.height).collect::<Vec<_>>();
        assert_eq!(hs(&film(3840, 2160), 60), [2160, 1440, 1080, 720, 480, 360]);
        assert_eq!(hs(&film(3840, 1600), 60), [2160, 1440, 1080, 720, 480, 360], "a wide film goes by its width");
        assert_eq!(hs(&film(1920, 1080), 10), [1080, 720, 480, 360], "never larger than the original");
        assert_eq!(hs(&film(1920, 1080), 3), [480, 360], "nothing that would hardly save anything");
        assert_eq!(hs(&film(640, 360), 1), [360]);
        assert!(hs(&film(320, 240), 1).is_empty());
        assert!(hs(&MediaInfo { hdr: Some("Dolby Vision".into()), ..film(3840, 2160) }, 60).is_empty());
        assert!(hs(&MediaInfo { duration: 0.0, ..film(1920, 1080) }, 10).is_empty());
    }
    #[test]
    fn quality_follows_the_connection() {
        let r = ladder(&film(1920, 1080), 20 * 125_000 * 1000);
        let mbit = |x: f64| x * 125_000.0;
        let mut j = Judge { speed: mbit(6.0), ..Default::default() };
        assert_eq!(j.choose(&r, None), 720);
        // The line gets worse: at once when little is left, otherwise not in the first seconds after a change.
        j.speed = mbit(1.5);
        j.buffered = 20.0;
        assert_eq!(j.choose(&r, None), 720);
        j.buffered = 5.0;
        assert_eq!(j.choose(&r, None), 360);
        // Better again: one step at a time, and only with something in hand.
        j.speed = mbit(50.0);
        assert_eq!(j.choose(&r, None), 360, "just changed");
        j.changed = Some(Instant::now() - Duration::from_secs(20));
        assert_eq!(j.choose(&r, None), 360, "too little in hand");
        j.buffered = 20.0;
        assert_eq!(j.choose(&r, None), 480);
        // Chosen by hand: that, or the nearest below. A height that couldn't be had is left alone for a while.
        assert_eq!(j.choose(&r, Some(1080)), 1080);
        assert_eq!(j.choose(&r, Some(900)), 720);
        j.bar(1080);
        assert_eq!(j.choose(&r, Some(1080)), 720);
        assert_eq!(j.choose(&[], None), 0);
    }
    #[test]
    fn nothing_but_video_reaches_the_player() {
        let good: Vec<u8> = (0..188 * 4).map(|i| if i % 188 == 0 { 0x47 } else { 1 }).collect();
        assert!(is_video(&good) && !is_video(&good[..700]) && !is_video(b""));
        let mut bad = b"#EXTM3U\n#EXTINF:4,\nfile:///etc/passwd\n".to_vec();
        bad.resize(188 * 4, b'\n');
        assert!(!is_video(&bad));
        bad[0] = 0x47;
        assert!(!is_video(&bad));
    }
    #[test]
    fn bad_news_counts_sooner() {
        let mut j = Judge::default();
        j.learn(1_000_000, 1.0);
        j.learn(100_000, 1.0);
        assert!(j.speed < 600_000.0);
        let low = j.speed;
        j.learn(1_000_000, 1.0);
        assert!(j.speed < low + 200_000.0);
    }
    #[test]
    fn damaged_streams_dont_upset_the_cutter() {
        let mut c = Cutter::new(0);
        let mut x = 7u32;
        for _ in 0..20_000 {
            let mut p = [0u8; 188];
            for b in &mut p {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                *b = (x >> 24) as u8;
            }
            p[0] = 0x47;
            c.packet(&p);
        }
    }
}
