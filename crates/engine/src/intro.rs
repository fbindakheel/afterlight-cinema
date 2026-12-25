//! Finding openings and endings by ear. Episodes of one season share them, so whatever stretch of sound returns
//! at about the same length in several episodes is the opening, wherever a cold open has pushed it. Chapters
//! named by whoever made the file are believed first.
//!
//! Only on the PC that shared the episodes, one file at a time and below normal priority. The answer is a pair of
//! times and how sure it is. Nothing is ever skipped by itself, and times set by a person are never touched.
use crate::Engine;
use crate::check::{STEP, hear, sketch_differs};
use crate::tools;
use afterlight_protocol::*;
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Openings between a short title sequence and a long theme.
const INTRO: (f64, f64) = (15.0, 150.0);
const ENDING: (f64, f64) = (20.0, 240.0);
/// How many neighbouring episodes each one is compared with. Openings change within long seasons.
const NEIGHBOURS: usize = 5;
/// Less than this isn't worth a button.
const ENOUGH: u32 = 55;
/// From and to, in seconds.
type Span = (f64, f64);

/// Where a stretch of `a` returns in `b`, in steps of the sketch.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shared {
    from: usize,
    to: usize,
    differs: f32,
}
/// Every stretch the two have in common, however far apart it sits in each.
fn shared(a: &[u32], b: &[u32]) -> Vec<Shared> {
    let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, x) in b.iter().enumerate() {
        at.entry(*x).or_default().push(i as u32);
    }
    // Some of the 32-bit values survive exactly, and they agree on the distance. Silence and hums come up everywhere.
    let mut votes: HashMap<i32, u32> = HashMap::new();
    for (i, x) in a.iter().enumerate() {
        for j in at.get(x).filter(|l| l.len() <= 12).into_iter().flatten() {
            *votes.entry(*j as i32 - i as i32).or_default() += 1;
        }
    }
    let mut top: Vec<(i32, u32)> = votes.into_iter().filter(|v| v.1 >= 4).collect();
    top.sort_by_key(|v| std::cmp::Reverse(v.1));
    let mut done: Vec<i32> = vec![];
    let mut out = vec![];
    for (off, _) in top {
        if done.len() >= 16 {
            break;
        }
        // One step to either side is the same place.
        if done.iter().any(|d| (d - off).abs() <= 2) {
            continue;
        }
        done.push(off);
        out.extend(runs(a, b, off));
    }
    out
}
fn runs(a: &[u32], b: &[u32], off: i32) -> Vec<Shared> {
    let (lo, hi) = ((-off).max(0) as usize, (b.len() as i32 - off).clamp(0, a.len() as i32) as usize);
    if hi <= lo + 64 {
        return vec![];
    }
    let d: Vec<u32> = (lo..hi).map(|i| (a[i] ^ b[(i as i32 + off) as usize]).count_ones()).collect();
    // Averaged over about two seconds, unrelated sound stays near 16 of 32 bits.
    const W: usize = 64;
    let mut sum: u32 = d[..W].iter().sum();
    let (mut out, mut start, mut bad): (Vec<Shared>, Option<usize>, usize) = (vec![], None, 0);
    let mut close = |s: usize, e: usize| {
        // The averaging blurs both ends. The exact stretch is the one where agreeing outweighs differing the most.
        let (mut best, mut now, mut from) = ((0i64, s, s), 0i64, s);
        for (i, x) in d.iter().enumerate().take(e.min(d.len())).skip(s) {
            now += 12 - *x as i64;
            if now <= 0 {
                (now, from) = (0, i + 1);
            } else if now > best.0 {
                best = (now, from, i + 1);
            }
        }
        let (s, e) = (best.1, best.2);
        let part = &a[lo + s..(lo + e).min(a.len())];
        let varied = part.windows(2).filter(|w| w[0] != w[1]).count() * 10 > part.len() * 7;
        if e > s + 64 && varied {
            let differs = d[s..e.min(d.len())].iter().sum::<u32>() as f32 / ((e - s) * 32) as f32;
            out.push(Shared { from: lo + s, to: lo + e, differs });
        }
    };
    for i in 0..=d.len() - W {
        if i > 0 {
            sum = sum + d[i + W - 1] - d[i - 1];
        }
        if sketch_differs(sum, W) {
            // A line of speech over the theme doesn't end it; four seconds of something else does.
            bad += 1;
            if let (Some(s), true) = (start, bad > 125) {
                close(s, i - bad + W);
                start = None;
            }
        } else {
            start.get_or_insert(i);
            bad = 0;
        }
    }
    if let Some(s) = start {
        close(s, d.len() - bad);
    }
    out
}

/// One answer from several comparisons: the stretch most episodes agree on. Times are in seconds from the part's start.
fn agree(found: &[Vec<Shared>], long: (f64, f64)) -> Option<(f64, f64, u32)> {
    let sec = |s: usize| s as f64 * STEP;
    let fits: Vec<Vec<Shared>> = found
        .iter()
        .map(|l| l.iter().filter(|s| (long.0..=long.1).contains(&(sec(s.to) - sec(s.from)))).copied().collect())
        .collect();
    let same = |a: &Shared, b: &Shared| {
        let both = a.to.min(b.to).saturating_sub(a.from.max(b.from));
        both * 10 >= (a.to.max(b.to) - a.from.min(b.from)) * 7
    };
    let mut best: Option<(usize, usize, Vec<Shared>)> = None;
    for s in fits.iter().flatten() {
        let with: Vec<Shared> = fits.iter().filter_map(|l| l.iter().find(|x| same(s, x)).copied()).collect();
        let key = (with.len(), s.to - s.from);
        if best.as_ref().is_none_or(|b| key > (b.0, b.1)) {
            best = Some((key.0, key.1, with));
        }
    }
    let (n, _, with) = best?;
    let middle = |mut v: Vec<usize>| {
        v.sort_unstable();
        sec(v[v.len() / 2])
    };
    let (a, b) = (middle(with.iter().map(|s| s.from).collect()), middle(with.iter().map(|s| s.to).collect()));
    let differs = with.iter().map(|s| s.differs).sum::<f32>() / n as f32;
    let mut sure: i32 = match n {
        1 => 62,
        2 => 82,
        3 => 90,
        _ => 95,
    };
    // Others were there to agree and didn't.
    if n * 2 < found.len() {
        sure -= 15;
    }
    if differs > 0.2 {
        sure -= 8;
    }
    Some((a, b, sure as u32))
}

/// Chapters named by the file's maker. Only plain names count: "Part A" says nothing.
fn named(chapters: &[(f64, f64, String)], long: f64) -> (Option<Span>, Option<Span>) {
    let find = |names: &[&str], from: f64, to: f64| {
        chapters
            .iter()
            .find(|(a, b, t)| {
                let t = t.trim().to_lowercase();
                names.contains(&t.as_str()) && *a >= from && *a < to && (10.0..=300.0).contains(&(b - a))
            })
            .map(|c| (c.0, c.1))
    };
    (
        find(
            &["op", "opening", "intro", "opening credits", "main title", "titles", "opening theme", "オープニング", "المقدمة"],
            0.0,
            long / 2.0,
        ),
        find(
            &["ed", "ending", "credits", "end credits", "ending credits", "outro", "closing credits", "エンディング", "النهاية"],
            long / 2.0,
            long,
        ),
    )
}

struct Heard {
    m: Media,
    start: Vec<u32>,
    end: Vec<u32>,
    /// Where the second part begins in the film.
    tail: f64,
}

impl Engine {
    /// New episodes were shared. Looks once things have settled.
    pub(crate) fn intro_soon(self: &Arc<Self>, room: &str) {
        if !self.store.settings().find_intros || !self.intro_rooms.lock().insert(room.to_string()) {
            return;
        }
        let (e, room) = (self.clone(), room.to_string());
        tokio::spawn(async move {
            // A whole season is one job, not one per episode.
            loop {
                tokio::time::sleep(Duration::from_millis(e.intro_wait.load(std::sync::atomic::Ordering::Relaxed))).await;
                if e.shares.lock().iter().all(|s| s["stage"] == "failed") && !e.store.settings().low_resource {
                    break;
                }
            }
            e.intro_rooms.lock().remove(&room);
            if let Err(x) = e.intro_find(&room).await {
                tracing::info!("openings weren't looked for: {x}");
            }
        });
    }
    /// Looks through every season in the room that this PC shared. Returns episodes looked at and found.
    pub(crate) async fn intro_find(self: &Arc<Self>, room: &str) -> Result<Value> {
        let _one = self.intro_slot.lock().await;
        let link = self.link()?;
        let me = link.host.lock().user.clone();
        let all: Vec<Media> = serde_json::from_value(link.call("media.list", json!({"room": room})).await?)?;
        let here: Vec<(Media, PathBuf)> = all
            .into_iter()
            .filter(|m| m.uploader == me && m.kind == "video" && m.info.duration > 240.0)
            .filter_map(|m| self.store.file(&m.hash).map(|f| (m, f.path)))
            .collect();
        let (mut looked, mut found) = (0, 0);
        let mut seasons: HashMap<(String, u32), Vec<(Media, PathBuf)>> = HashMap::new();
        for (m, p) in here {
            // Chapters help a film too, and need no comparison.
            let (i, c) = named(&chapters(&self.tool("ffprobe"), &p).await, m.info.duration);
            if (i.is_some() || c.is_some()) && self.intro_say(&m, i.map(|x| (x, 98)), c.map(|x| (x, 98))).await {
                found += 1;
            }
            looked += 1;
            if m.episode.is_some() && !m.info.audio.is_empty() {
                let name: String = m.title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
                seasons.entry((name, m.season.unwrap_or(1))).or_default().push((m, p));
            }
        }
        for (_, mut l) in seasons {
            l.sort_by_key(|x| x.0.episode);
            l.dedup_by_key(|x| x.0.episode);
            let open = |m: &Media| {
                let k = &m.marks;
                let todo = |hand: bool, sure: Option<u32>| !hand && sure.unwrap_or(0) < 90;
                todo(k.intro_by_hand, k.intro_sure) || todo(k.credits_by_hand, k.credits_sure)
            };
            if l.len() < 2 || !l.iter().any(|x| open(&x.0)) {
                continue;
            }
            let mut heard = vec![];
            for (m, p) in l {
                if self.store.settings().low_resource {
                    anyhow::bail!("Paused for low-resource mode.");
                }
                match self.intro_hear(&m, &p).await {
                    Ok(h) => heard.push(h),
                    Err(e) => tracing::info!("an episode couldn't be listened to: {e}"),
                }
            }
            let answers = tokio::task::spawn_blocking(move || {
                (0..heard.len())
                    .map(|i| {
                        let mut near: Vec<usize> = (0..heard.len()).filter(|j| *j != i).collect();
                        near.sort_by_key(|j| j.abs_diff(i));
                        near.truncate(NEIGHBOURS);
                        let part = |f: fn(&Heard) -> &[u32]| {
                            near.iter().map(|j| shared(f(&heard[i]), f(&heard[*j]))).collect::<Vec<_>>()
                        };
                        let (h, start, end) = (&heard[i], part(|h| &h.start), part(|h| &h.end));
                        let ending = agree(&end, ENDING).map(|(a, b, s)| (a + h.tail, b + h.tail, s));
                        (h.m.clone(), agree(&start, INTRO), ending)
                    })
                    .collect::<Vec<_>>()
            })
            .await?;
            for (m, i, c) in answers {
                let sure = |x: Option<(f64, f64, u32)>| x.filter(|x| x.2 >= ENOUGH).map(|(a, b, s)| ((a, b), s));
                let (i, c) = (sure(i), sure(c));
                if (i.is_some() || c.is_some()) && self.intro_say(&m, i, c).await {
                    found += 1;
                }
            }
        }
        Ok(json!({"looked": looked, "found": found}))
    }
    /// Tells the room, whose host keeps anything a person has set. An older host doesn't know the call.
    async fn intro_say(&self, m: &Media, intro: Option<((f64, f64), u32)>, credits: Option<((f64, f64), u32)>) -> bool {
        let cut = |x: ((f64, f64), u32)| json!({"from": x.0.0.max(0.0), "to": x.0.1.min(m.info.duration), "sure": x.1});
        let Ok(l) = self.link() else { return false };
        let r = l.call("media.marks", json!({"id": m.id, "intro": intro.map(cut), "credits": credits.map(cut)})).await;
        r.is_ok_and(|v| v["changed"] == true)
    }
    /// The beginning and the end of one episode, from an earlier look when there was one.
    async fn intro_hear(&self, m: &Media, p: &Path) -> Result<Heard> {
        let long = m.info.duration;
        let (first, last) = ((long * 0.45).min(600.0), (long * 0.3).min(420.0));
        let dir = self.dirs.cache.join("sounds");
        std::fs::create_dir_all(&dir)?;
        let at = dir.join(format!("{}.1", m.hash));
        let unpack = |b: Vec<u8>| -> Option<(Vec<u32>, Vec<u32>)> {
            let v: Vec<u32> = b.as_chunks::<4>().0.iter().map(|x| u32::from_le_bytes(*x)).collect();
            let n = *v.first()? as usize;
            Some((v.get(1..1 + n)?.to_vec(), v.get(1 + n..)?.to_vec()))
        };
        let (start, end) = match std::fs::read(&at).ok().and_then(unpack) {
            Some(x) => x,
            None => {
                let tool = self.tool("ffmpeg");
                // The soundtrack that plays by default; the opening is on all of them.
                let start = hear(&tool, p, 0, 0.0, first).await?;
                let end = hear(&tool, p, 0, long - last, last).await?;
                let all = std::iter::once(start.len() as u32).chain(start.iter().copied()).chain(end.iter().copied());
                crate::subgen::atomic_write(&at, &all.flat_map(u32::to_le_bytes).collect::<Vec<u8>>())?;
                (start, end)
            }
        };
        Ok(Heard { m: m.clone(), start, end, tail: long - last })
    }
}
async fn chapters(ffprobe: &Path, p: &Path) -> Vec<(f64, f64, String)> {
    let Ok(mut c) = tools::film(ffprobe, p) else { return vec![] };
    c.args(["-v", "error", "-of", "json", "-show_chapters"]).input();
    let o = c.run(tools::Trust::Reader, std::time::Duration::from_secs(60)).await;
    let v: Value = o.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    let t = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).filter(|x| x.is_finite());
    let one = |c: &Value| Some((t(&c["start_time"])?, t(&c["end_time"])?, c["tags"]["title"].as_str()?.to_string()));
    v["chapters"].as_array().into_iter().flatten().filter_map(one).collect()
}
pub(crate) type Rooms = parking_lot::Mutex<HashSet<String>>;

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(seed: u64, n: usize) -> Vec<u32> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 16) as u32
            })
            .collect()
    }
    /// Another encoding: about one bit in twelve is different.
    fn worn(s: &[u32], seed: u64) -> Vec<u32> {
        s.iter()
            .zip(noise(seed, s.len()).iter().zip(noise(seed + 1, s.len()).iter().zip(noise(seed + 2, s.len()))))
            .map(|(x, (a, (b, c)))| x ^ (a & b & c & 0xDB6D_B6DB))
            .collect()
    }
    const N: fn(f64) -> usize = |s| (s / STEP) as usize;
    /// An episode: a cold open of its own length, the theme, and its own story.
    fn episode(n: u64, cold: f64, theme: &[u32]) -> Vec<u32> {
        let mut v = noise(1000 + n, N(cold));
        v.extend(worn(theme, 50 + n * 7));
        v.extend(noise(2000 + n, N(500.0 - cold)));
        v
    }
    #[test]
    fn the_theme_is_found_after_any_cold_open() {
        let theme = noise(7, N(88.0));
        let cold = [0.0, 31.0, 95.0, 212.0];
        let eps: Vec<_> = cold.iter().enumerate().map(|(i, c)| episode(i as u64, *c, &theme)).collect();
        for i in 0..4 {
            let f: Vec<_> = (0..4).filter(|j| *j != i).map(|j| shared(&eps[i], &eps[j])).collect();
            let (a, b, sure) = agree(&f, INTRO).unwrap();
            assert!((a - cold[i]).abs() < 0.7 && (b - cold[i] - 88.0).abs() < 0.7, "{i}: {a} {b}");
            assert!(sure >= 90, "{i}: {sure} {f:?}");
        }
        // With a single other episode it is offered, but less surely.
        assert!(agree(&[shared(&eps[1], &eps[2])], INTRO).unwrap().2 < 70);
    }
    #[test]
    fn nothing_is_made_up() {
        let (a, b) = (noise(1, N(600.0)), noise(2, N(600.0)));
        assert!(agree(&[shared(&a, &b)], INTRO).is_none(), "nothing in common");
        let quiet = vec![0u32; N(600.0)];
        assert!(agree(&[shared(&quiet, &quiet)], INTRO).is_none(), "silence");
        assert!(agree(&[shared(&a, &a)], INTRO).is_none(), "the same episode twice");
        // A six second logo is too short.
        let logo = noise(9, N(6.0));
        let with = |s| [logo.clone(), noise(s, N(300.0))].concat();
        assert!(agree(&[shared(&with(3), &with(4))], INTRO).is_none());
        // One episode without the opening: the others were asked, too.
        let theme = noise(7, N(60.0));
        let eps: Vec<_> = (0..3).map(|i| episode(i, 20.0 * i as f64, &theme)).collect();
        let f: Vec<_> = eps.iter().map(|e| shared(&a[..], e)).collect();
        assert!(agree(&f, INTRO).is_none());
    }
    #[test]
    fn chapters_are_believed_when_they_are_plain() {
        let c = |a: f64, b: f64, t: &str| (a, b, t.to_string());
        let l = [
            c(0.0, 60.0, "Prologue"),
            c(60.0, 150.0, "Opening"),
            c(150.0, 700.0, "Part A"),
            c(1290.0, 1380.0, "ED"),
            c(1380.0, 1420.0, "Preview"),
        ];
        assert_eq!(named(&l, 1420.0), (Some((60.0, 150.0)), Some((1290.0, 1380.0))));
        assert_eq!(named(&[c(0.0, 900.0, "Opening"), c(900.0, 910.0, "Chapter 2")], 1420.0), (None, None));
    }
}
