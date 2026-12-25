//! Is someone's own file the same film? The same size is compared piece by piece. Anything else is
//! compared by ear: short excerpts of the soundtrack, reduced to a sketch that survives re-encoding,
//! must all sit at one constant distance from each other. A longer cut, another episode or a
//! different speed can't pass, whatever the file is called.
use crate::media::{self, command};
use crate::{Engine, store::stat};
use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

const RATE: usize = 8000;
const HOP: usize = 256; // 32 ms
const FRAME: usize = 2048;
pub(crate) const STEP: f64 = HOP as f64 / RATE as f64;
const EXCERPTS: usize = 24;
const LONG: f64 = 8.0;
/// Share of differing bits below which two excerpts are the same sound. Unrelated sound sits near a half.
const SAME: f32 = 0.30;

/// In-place radix-2 FFT, only ever used for one fixed small size.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f32::consts::TAU / len as f32;
        for k in 0..len / 2 {
            let (s, c) = (a * k as f32).sin_cos();
            for i in (k..n).step_by(len) {
                let (p, q) = (i, i + len / 2);
                let (r, m) = (re[q] * c - im[q] * s, re[q] * s + im[q] * c);
                (re[q], im[q]) = (re[p] - r, im[p] - m);
                (re[p], im[p]) = (re[p] + r, im[p] + m);
            }
        }
        len *= 2;
    }
}
/// 32 bits per 32 ms: whether each band grows or fades against its neighbour. Loudness and codecs hardly
/// touch that.
pub fn sketch(pcm: &[i16]) -> Vec<u32> {
    let edges: Vec<usize> = (0..=33)
        .map(|i| (300.0 * (2600f64 / 300.0).powf(i as f64 / 33.0) * FRAME as f64 / RATE as f64).round() as usize)
        .collect();
    let window: Vec<f32> = (0..FRAME).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FRAME as f32).cos()).collect();
    let (mut re, mut im) = (vec![0f32; FRAME], vec![0f32; FRAME]);
    let (mut last, mut out): (Option<[f32; 33]>, _) = (None, vec![]);
    for at in (0..(pcm.len() + 1).saturating_sub(FRAME)).step_by(HOP) {
        for i in 0..FRAME {
            re[i] = pcm[at + i] as f32 * window[i];
        }
        im.fill(0.0);
        fft(&mut re, &mut im);
        let mut e = [0f32; 33];
        for b in 0..33 {
            e[b] = (edges[b]..edges[b + 1].max(edges[b] + 1)).map(|k| re[k] * re[k] + im[k] * im[k]).sum();
        }
        if let Some(l) = last {
            out.push((0..32).fold(0, |x, b| x | (u32::from(e[b] - e[b + 1] - (l[b] - l[b + 1]) > 0.0) << b)));
        }
        last = Some(e);
    }
    out
}
/// Whether `n` steps with this many differing bits are different sounds.
pub(crate) fn sketch_differs(bits: u32, n: usize) -> bool {
    bits as f32 / (n * 32) as f32 > SAME
}
/// Silence and steady tones look alike everywhere, so they say nothing.
fn telling(s: &[u32]) -> bool {
    s.len() > 60 && s.iter().collect::<HashSet<_>>().len() * 2 > s.len()
}
/// Where `a` fits best inside `b`: position in steps and the share of differing bits.
fn place(a: &[u32], b: &[u32]) -> Option<(usize, f32)> {
    (0..(b.len() + 1).checked_sub(a.len())?)
        .map(|o| (o, a.iter().zip(&b[o..]).map(|(x, y)| (x ^ y).count_ones()).sum::<u32>()))
        .min_by_key(|x| x.1)
        .map(|(o, n)| (o, n as f32 / (a.len() * 32) as f32))
}

/// The sketch of a whole film: for up to four soundtracks, excerpts spread from start to end.
#[derive(Debug, Clone, PartialEq)]
pub struct Print {
    pub long: f32,
    /// `[track][excerpt] = (seconds, bits)`
    pub tracks: Vec<Vec<(f32, Vec<u32>)>>,
}
impl Print {
    pub fn pack(&self) -> Vec<u8> {
        let mut o = vec![b'A', b'P', 1, self.tracks.len() as u8];
        o.extend(self.long.to_le_bytes());
        for t in &self.tracks {
            o.push(t.len() as u8);
            for (at, b) in t {
                o.extend(at.to_le_bytes());
                o.extend((b.len() as u16).to_le_bytes());
                b.iter().for_each(|x| o.extend(x.to_le_bytes()));
            }
        }
        o
    }
    /// Comes from someone else's PC, so nothing about it is taken for granted.
    pub fn unpack(mut b: &[u8]) -> Option<Print> {
        fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (x, r) = b.split_at_checked(n)?;
            *b = r;
            Some(x)
        }
        let f = |x: &[u8]| Some(f32::from_le_bytes(x.try_into().ok()?)).filter(|x| x.is_finite() && *x >= 0.0);
        let h = take(&mut b, 4)?;
        if h[..3] != [b'A', b'P', 1] || h[3] > 8 {
            return None;
        }
        let long = f(take(&mut b, 4)?)?;
        let mut tracks = vec![];
        for _ in 0..h[3] {
            let mut t = vec![];
            for _ in 0..take(&mut b, 1)?[0] {
                let at = f(take(&mut b, 4)?)?;
                let n = u16::from_le_bytes(take(&mut b, 2)?.try_into().ok()?) as usize;
                t.push((at, take(&mut b, n * 4)?.as_chunks::<4>().0.iter().map(|x| u32::from_le_bytes(*x)).collect()));
            }
            tracks.push(t);
        }
        Some(Print { long, tracks })
    }
}

pub(crate) async fn hear(tool: &Path, p: &Path, track: usize, from: f64, long: f64) -> Result<Vec<u32>> {
    crate::media::own_content(p)?;
    let o = tokio::time::timeout(
        Duration::from_secs(120),
        command(tool)
            .args(["-v", "error", "-ss", &format!("{:.3}", from.max(0.0)), "-t", &format!("{long:.3}"), "-i"])
            .arg(p)
            .args(["-map", &format!("0:a:{track}"), "-vn", "-sn", "-dn", "-ac", "1"])
            .args(["-ar", &RATE.to_string(), "-f", "s16le", "pipe:1"])
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .context("Reading the sound took too long.")??;
    let pcm: Vec<i16> = o.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    Ok(tokio::task::spawn_blocking(move || sketch(&pcm)).await?)
}
pub async fn print(tool: &Path, p: &Path, info: &MediaInfo) -> Result<Print> {
    let (long, n) = (info.duration, info.audio.len().min(4));
    if n == 0 || long < 20.0 {
        bail!("There is no sound to compare.");
    }
    let mut tracks = vec![];
    for t in 0..n {
        let mut l = vec![];
        for i in 0..EXCERPTS {
            let at = (long - LONG) * (0.04 + 0.9 * i as f64 / (EXCERPTS - 1) as f64);
            let s = hear(tool, p, t, at, LONG).await?;
            if telling(&s) {
                l.push((at as f32, s));
            }
        }
        tracks.push(l);
    }
    Ok(Print { long: long as f32, tracks })
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Same film, with the person's copy this many seconds later than the room's.
    Same(f64),
    Different(String),
}
fn clock(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}
/// Compares someone's file with a sketch of the room's film.
pub async fn compare(tool: &Path, p: &Path, mine: &MediaInfo, theirs: &Print, mut say: impl FnMut(f64)) -> Result<Verdict> {
    let different = |s: &str| Ok(Verdict::Different(s.into()));
    let (a, b) = (theirs.long as f64, mine.duration);
    if mine.audio.is_empty() {
        return different("Your file has no sound to compare, so it can't be checked against the room's film.");
    }
    if (a - b).abs() > (a * 0.1).max(30.0) {
        return Ok(Verdict::Different(format!(
            "Your file is {} long and the room's film is {}. It's another cut, another episode or another film.",
            clock(b),
            clock(a)
        )));
    }
    // First find out how far apart they are, listening widely around a few places.
    let wide = (a - b).abs().max(30.0) + 60.0;
    let (mut pair, mut near) = (None, 0.0);
    'find: for mt in 0..mine.audio.len().min(4) {
        let most = theirs.tracks.iter().map(Vec::len).max().unwrap_or(0);
        for k in [most / 2, most / 4, most * 3 / 4] {
            let mut heard: Option<(f64, Vec<u32>)> = None;
            for (tt, t) in theirs.tracks.iter().enumerate() {
                let Some((at, s)) = t.get(k) else { continue };
                let from = (*at as f64 - wide).max(0.0);
                // Tracks are sampled at the same places, so one listen serves them all.
                if heard.as_ref().is_none_or(|h| (h.0 - from).abs() > 0.5) {
                    heard = Some((from, hear(tool, p, mt, from, *at as f64 + wide - from + LONG).await?));
                }
                let (h0, h) = heard.as_ref().unwrap();
                if let Some((o, e)) = place(s, h).filter(|x| x.1 < SAME) {
                    let _ = e;
                    near = h0 + o as f64 * STEP - *at as f64;
                    pair = Some((mt, tt));
                    break 'find;
                }
            }
            say(0.1);
        }
    }
    let Some((mt, tt)) = pair else {
        return different("The sound doesn't match. This is another film or episode, or it only has other languages.");
    };
    // Then every excerpt must sit at that same distance.
    let list = &theirs.tracks[tt];
    let (mut at, mut lost) = (vec![], vec![]);
    for (i, (t, s)) in list.iter().enumerate() {
        say(0.15 + 0.85 * i as f64 / list.len() as f64);
        let t = *t as f64;
        let from = (t + near - 4.0).max(0.0);
        let h = hear(tool, p, mt, from, LONG + 8.0).await?;
        match place(s, &h).filter(|x| x.1 < SAME) {
            Some((o, _)) => at.push((t, from + o as f64 * STEP - t)),
            None => lost.push(t),
        }
    }
    if at.len() < 4 {
        return different("There isn't enough matching sound to be sure this is the same film.");
    }
    let (lo, hi) = at.iter().fold((f64::MAX, f64::MIN), |x, o| (x.0.min(o.1), x.1.max(o.1)));
    if hi - lo > 0.15 {
        let ((t0, o0), (t1, o1)) = (at[0], at[at.len() - 1]);
        // A steady slide means the whole film runs at another speed.
        let slide = (o1 - o0) / (t1 - t0);
        return if at.iter().all(|(t, o)| (o - (o0 + slide * (t - t0))).abs() < 0.12) {
            different("Your copy runs at a slightly different speed, so it would drift away from everyone else.")
        } else {
            different("Your copy is a different cut: scenes are missing or added along the way.")
        };
    }
    if lost.len() * 5 > list.len() {
        return Ok(Verdict::Different(format!(
            "Your copy differs from the room's film around {}. It looks like a different cut.",
            clock(lost[0])
        )));
    }
    let mut o: Vec<f64> = at.iter().map(|x| x.1).collect();
    o.sort_by(f64::total_cmp);
    let m = o[o.len() / 2];
    // Less than the ear can tell, and below what the measurement itself can.
    Ok(Verdict::Same(if m.abs() < 0.04 { 0.0 } else { m }))
}

/// Compares 24 pieces across a file of the same size with the original's checksums.
pub fn same_bytes(p: &Path, man: &[u8]) -> Result<bool> {
    let man = man.as_chunks::<32>().0;
    let (mut f, n) = (std::fs::File::open(p)?, man.len());
    let size = f.metadata()?.len();
    if size.div_ceil(CHUNK) != n as u64 {
        return Ok(false);
    }
    let mut buf = vec![0u8; CHUNK as usize];
    let mut last = usize::MAX;
    for k in 0..EXCERPTS.min(n) {
        let i = if n <= EXCERPTS { k } else { k * (n - 1) / (EXCERPTS - 1) };
        if i == last {
            continue;
        }
        last = i;
        let at = i as u64 * CHUNK;
        let b = &mut buf[..(size - at).min(CHUNK) as usize];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(b)?;
        if blake3::hash(b).as_bytes() != &man[i] {
            return Ok(false);
        }
    }
    Ok(true)
}

impl Engine {
    async fn manifest(&self, id: &str) -> Result<Vec<u8>> {
        Ok(B64.decode(self.link()?.call("media.manifest", json!({"id": id})).await?.as_str().unwrap_or(""))?)
    }
    /// Someone in the room needs the sketch of a film that this PC holds.
    pub async fn print_answer(self: Arc<Self>, media: String, hash: String) -> Result<()> {
        let key = format!("printing:{hash}");
        if !self.busy.lock().insert(key.clone()) {
            return Ok(());
        }
        let r = async {
            let l = self.link()?;
            let f = self.store.servable(&hash, &l.fp()).ok_or_else(|| anyhow!("not shared"))?;
            let info = media::probe(&self.tool("ffprobe"), &f.path).await?;
            let p = print(&self.tool("ffmpeg"), &f.path, &info).await?;
            l.call("print.set", json!({"id": media, "data": B64.encode(p.pack())})).await?;
            Ok(())
        }
        .await;
        self.busy.lock().remove(&key);
        r
    }
    /// Checks a person's own file and, if it is the same film, links it. The file itself is only read.
    pub async fn check_local(self: &Arc<Self>, m: &Media, p: &Path, mut say: impl FnMut(&str, f64)) -> Result<Verdict> {
        say("comparing", 0.0);
        let (size, _) = stat(p).ok_or_else(|| anyhow!("That file can't be opened."))?;
        if size == m.size {
            let (man, p2) = (self.manifest(&m.id).await?, p.to_path_buf());
            if tokio::task::spawn_blocking(move || same_bytes(&p2, &man)).await?? {
                self.store.link_file(&m.hash, p, 0.0, true)?;
                return Ok(Verdict::Same(0.0));
            }
        }
        let info = media::probe(&self.tool("ffprobe"), p).await?;
        if m.info.duration > 0.0 && (info.duration - m.info.duration).abs() > (m.info.duration * 0.1).max(30.0) {
            let none = Print { long: m.info.duration as f32, tracks: vec![] };
            return compare(Path::new(""), p, &MediaInfo { audio: vec![Default::default()], ..info }, &none, |_| {}).await;
        }
        let l = self.link()?;
        let mut waited = 0;
        let data = loop {
            let v = l.call("print.get", json!({"id": m.id})).await?;
            if let Some(d) = v.as_str() {
                break B64.decode(d)?;
            }
            waited += 1;
            if waited > 60 {
                bail!(
                    "Your file isn't identical, and comparing the sound needs the person who shared the film to be online. Try again when they are, or choose another way to watch."
                );
            }
            say("waiting", 0.0);
            tokio::time::sleep(Duration::from_secs(2)).await;
        };
        let theirs = Print::unpack(&data).ok_or_else(|| anyhow!("The comparison data is damaged."))?;
        let v = compare(&self.tool("ffmpeg"), p, &info, &theirs, |x| say("listening", x)).await?;
        if let Verdict::Same(shift) = v {
            self.store.link_file(&m.hash, p, shift, false)?;
        }
        Ok(v)
    }
    /// Files on this PC that may be the film: the same size, or the same title and episode by name.
    /// Looks only where this person's films already live.
    pub fn look_for(&self, m: &Media) -> Vec<Value> {
        let mut dirs: Vec<PathBuf> = vec![self.download_dir()];
        for f in self.store.files().into_iter().filter(|f| f.origin != "cache") {
            if let Some(d) = f.path.parent() {
                dirs.push(d.into());
            }
        }
        let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let want = media::parse_name(&m.name);
        let (mut seen, mut out, mut left) = (HashSet::new(), vec![], 4000);
        dirs.truncate(40);
        let mut todo: Vec<(PathBuf, u8)> = dirs.into_iter().map(|d| (d, 0)).collect();
        while let Some((d, deep)) = todo.pop() {
            if !seen.insert(d.clone()) {
                continue;
            }
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                left -= 1;
                if left <= 0 || out.len() >= 5 {
                    return out;
                }
                let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
                if t.is_dir() && deep < 2 {
                    todo.push((p, deep + 1));
                } else if t.is_file() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.ends_with(".part") || !playable(&name).0 {
                        continue;
                    }
                    let (size, has) = (e.metadata().map_or(0, |x| x.len()), media::parse_name(&name));
                    let alike = size > 0
                        && key(&has.title) == key(&want.title)
                        && !key(&want.title).is_empty()
                        && (has.season, has.episode) == (want.season, want.episode);
                    if size == m.size || alike {
                        out.push(json!({"path": p, "name": name, "size": size, "exact": size == m.size}));
                    }
                }
            }
        }
        out.sort_by_key(|x| x["exact"] != true);
        out
    }
}

/// Whether a file can be watched before all of it is here, and if not, why.
pub fn playable(name: &str) -> (bool, &'static str) {
    let e = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    match e.as_str() {
        "mkv" | "webm" | "mp4" | "m4v" | "mov" | "ts" | "m2ts" | "mts" | "avi" | "flv" | "mpg" | "mpeg" | "wmv" | "ogv"
        | "mp3" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wav" | "mka" => (true, ""),
        "iso" | "img" | "vob" | "ifo" | "bdmv" => (false, "This is a disc image. It has to be complete before it can be read."),
        _ => (false, "This kind of file hasn't been proven to play before it is complete."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A made-up soundtrack: tones that change pitch and loudness several times a second.
    fn tune(seed: u64, secs: usize) -> Vec<i16> {
        let (mut x, mut out, mut ph) = (seed | 1, vec![], [0f64; 5]);
        while out.len() < secs * RATE {
            let v: Vec<(f64, f64)> = (0..5)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    (300.0 + (x % 2200) as f64, (x >> 20) as f64 % 1000.0 / 1000.0)
                })
                .collect();
            for _ in 0..(900 + x as usize % 2000) {
                let mut s = 0.0;
                for (k, (f, a)) in v.iter().enumerate() {
                    ph[k] += std::f64::consts::TAU * f / RATE as f64;
                    s += ph[k].sin() * a;
                }
                out.push((s * 4000.0) as i16);
            }
        }
        out
    }
    #[test]
    fn excerpts_are_found_where_they_belong() {
        let a = tune(7, 60);
        // Quieter, noisier and starting 13 ms off the grid, as another encode would be.
        let b: Vec<i16> =
            a[104..].iter().enumerate().map(|(i, s)| (*s as f32 * 0.6) as i16 + (i * 7919 % 301) as i16 - 150).collect();
        let cut = sketch(&a[20 * RATE..28 * RATE]);
        assert!(telling(&cut));
        let (o, e) = place(&cut, &sketch(&b)).unwrap();
        assert!(e < 0.2 && (o as f64 * STEP - 20.0).abs() < 0.05, "{e} at {}", o as f64 * STEP);
        let (_, e) = place(&cut, &sketch(&tune(8, 60))).unwrap();
        assert!(e > 0.38, "another soundtrack: {e}");
        assert!(!telling(&sketch(&vec![0; 8 * RATE])));
    }
    #[test]
    fn prints_survive_the_trip_and_reject_junk() {
        let p = Print { long: 5400.5, tracks: vec![vec![(12.5, vec![1, 2, 3])], vec![]] };
        let b = p.pack();
        assert_eq!(Print::unpack(&b), Some(p));
        for n in 0..b.len() {
            assert_eq!(Print::unpack(&b[..n]), None);
        }
        assert_eq!(Print::unpack(b"AP\x01\xff\0\0\0\0"), None);
    }
    #[test]
    fn kinds() {
        assert!(playable("A.Film.2019.MKV").0 && !playable("disc.iso").0 && !playable("x.rmvb").0 && !playable("noext").0);
    }
}
