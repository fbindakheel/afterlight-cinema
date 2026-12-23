//! Matching subtitle times to the speech in a film, on this PC, with nothing extra to install.
//!
//! 1. Listen: WebRTC's voice detector marks which hundredths of a second hold speech.
//! 2. One shift for the whole file, trying the usual frame-rate mix-ups.
//! 3. Let the shift change along the way: slowly for drift, in rare jumps for a longer intro or a
//!    missing scene. A jump has to earn its place by covering several more seconds of speech.
//! 4. Say how sure we are by comparing the match with every wrong position tried.
//!
//! The result is a small list of pieces, so the original file is never touched and can always come back.
use crate::subs::{Cue, parse, to_srt};
pub use afterlight_protocol::Piece;
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub pieces: Vec<Piece>,
    /// 0 to 100. Under `SURE` the result is not applied by itself.
    pub confidence: u32,
    /// Largest change any line gets, for telling "already in time" from "moved".
    pub moved: f64,
}
pub const SURE: u32 = 35;
const LAG: f64 = 0.06;

pub fn place(pieces: &[Piece], t: f64) -> f64 {
    match pieces.iter().rev().find(|p| p.from <= t).or(pieces.first()) {
        Some(p) => t * p.scale + p.offset,
        None => t,
    }
}
/// The track with its times moved. Styled files keep every tag; only their times change.
pub fn apply(format: &str, body: &str, pieces: &[Piece], shift: f64) -> String {
    if pieces.is_empty() && shift == 0.0 {
        return body.into();
    }
    // Both ends move by the piece the line starts in, so none is stretched across a cut.
    let go = |a: f64, b: f64| {
        let p = pieces.iter().rev().find(|p| p.from <= a).or(pieces.first());
        let f = |t: f64| p.map_or(t, |p| t * p.scale + p.offset) + shift;
        (f(a), f(b))
    };
    if format != "ass" {
        let c: Vec<Cue> = parse(body)
            .into_iter()
            .filter_map(|mut c| {
                (c.start, c.end) = go(c.start, c.end);
                (c.end > 0.05).then_some(c)
            })
            .collect();
        return to_srt(&c);
    }
    let mut at = (1, 2);
    let mut out = String::with_capacity(body.len() + 64);
    for l in body.replace("\r\n", "\n").lines() {
        if let Some(f) = l.strip_prefix("Format:")
            && f.contains("Start")
        {
            let n: Vec<&str> = f.split(',').map(str::trim).collect();
            let find = |w: &str| n.iter().position(|x| x.eq_ignore_ascii_case(w));
            at = (find("Start").unwrap_or(1), find("End").unwrap_or(2));
        }
        let line = l.split_once(':').filter(|(k, _)| matches!(*k, "Dialogue" | "Comment"));
        let moved = line.and_then(|(k, rest)| {
            let mut p: Vec<String> = rest.splitn(at.0.max(at.1) + 2, ',').map(String::from).collect();
            let (a, b) = go(crate::subs::time(p.get(at.0)?)?, crate::subs::time(p.get(at.1)?)?);
            (p[at.0], p[at.1]) = (crate::subs::ass_time(a), crate::subs::ass_time(b));
            // A line pushed off the start of the film has nowhere to be shown.
            Some(if b > 0.05 { format!("{k}:{}", p.join(",")) } else { String::new() })
        });
        match moved {
            Some(m) if m.is_empty() => continue,
            Some(m) => out.push_str(&m),
            None => out.push_str(l),
        }
        out.push('\n');
    }
    out
}

/// One bit per 10 ms: whether someone is speaking. Reads 16 kHz mono PCM as it arrives, so even a long
/// film needs only a few hundred kilobytes.
pub fn listen(mut pcm: impl Read, mut on: impl FnMut(f64) -> bool) -> std::io::Result<Option<Vec<u8>>> {
    let mut vad = webrtc_vad::Vad::new_with_rate_and_mode(webrtc_vad::SampleRate::Rate16kHz, webrtc_vad::VadMode::VeryAggressive);
    let mut out = vec![];
    let (mut raw, mut frame) = ([0u8; 320], [0i16; 160]);
    loop {
        let mut n = 0;
        while n < raw.len() {
            match pcm.read(&mut raw[n..])? {
                0 => return Ok(Some(out)),
                k => n += k,
            }
        }
        for (s, b) in frame.iter_mut().zip(raw.as_chunks::<2>().0) {
            *s = i16::from_le_bytes(*b);
        }
        out.push(u8::from(vad.is_voice_segment(&frame).unwrap_or(false)));
        if out.len().is_multiple_of(3000) && !on(out.len() as f64 / 100.0) {
            return Ok(None);
        }
    }
}

/// Speech minus how common speech is around that moment, as a running total. Music that fools the
/// detector for minutes at a time then counts for nothing instead of pulling everything towards it.
struct Speech {
    sum: Vec<f32>,
}
impl Speech {
    fn new(on: &[u8]) -> Self {
        let mut n = vec![0f32; on.len() + 1];
        for (i, x) in on.iter().enumerate() {
            n[i + 1] = n[i] + f32::from(*x);
        }
        let near = |i: usize| {
            let (a, b) = (i.saturating_sub(4500), (i + 4500).min(on.len()));
            (n[b] - n[a]) / (b - a).max(1) as f32
        };
        let (mut sum, mut t) = (Vec::with_capacity(on.len() + 1), 0f64);
        sum.push(0.0);
        let mut mean = 0.0;
        for (i, x) in on.iter().enumerate() {
            if i % 50 == 0 {
                mean = near(i);
            }
            t += f64::from(f32::from(*x) - mean) / 100.0;
            sum.push(t as f32);
        }
        Speech { sum }
    }
    fn at(&self, t: f64) -> f32 {
        self.sum[((t * 100.0).max(0.0) as usize).min(self.sum.len() - 1)]
    }
    /// How well a line fits at this place: speech under it, and speech beginning where it begins.
    fn fit(&self, a: f64, b: f64) -> f32 {
        let s = self.at(a);
        self.at(b) - s + (self.at(a + 0.3) - s) - (s - self.at(a - 0.3))
    }
}

/// Finds where the lines belong. `None` when there is too little to go on.
pub fn find(cues: &[Cue], speech: &[u8]) -> Option<Match> {
    // Songs, signs and sound notes aren't speech; very long lines are usually credits.
    let lines: Vec<(f64, f64)> = cues
        .iter()
        .filter(|c| {
            let t = c.text.trim();
            c.end > c.start + 0.2
                && c.end - c.start < 9.0
                && !t.contains('♪')
                && !(t.starts_with(['[', '(']) && t.ends_with([']', ')']))
        })
        .map(|c| (c.start, c.end))
        .collect();
    let long = speech.len() as f64 / 100.0;
    if lines.len() < 12 || long < 60.0 || speech.iter().filter(|x| **x == 1).count() < 1000 {
        return None;
    }
    let sp = Speech::new(speech);
    let total = |scale: f64, off: f64| lines.iter().map(|(a, b)| sp.fit(a * scale + off, b * scale + off)).sum::<f32>();
    const FILM: f64 = 24_000.0 / 1001.0;
    let rates = [1.0, 25.0 / FILM, FILM / 25.0, 25.0 / 24.0, 24.0 / 25.0, 24.0 / FILM, FILM / 24.0, 30.0 / 25.0, 25.0 / 30.0];
    let reach = (long * 0.5).clamp(30.0, 150.0);
    let mut best = (f32::MIN, 1.0, 0.0);
    let mut around = (0.0, 1.0);
    for r in rates {
        let n = (reach / 0.1) as i64;
        let tried: Vec<f32> = (-n..=n).map(|i| total(r, i as f64 * 0.1)).collect();
        let (i, top) = tried.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        // Everywhere else shows what a match by luck looks like for this film and this file.
        let rest: Vec<f32> = tried.iter().enumerate().filter(|(k, _)| k.abs_diff(i) > 30).map(|x| *x.1).collect();
        let mean = rest.iter().sum::<f32>() / rest.len() as f32;
        let sd = (rest.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / rest.len() as f32).sqrt().max(1e-3);
        // Another frame rate has to win clearly, not by luck.
        let lead = if r == 1.0 { 0.0 } else { 2.0 * sd };
        if top - lead > best.0 {
            best = (*top, r, (i as i64 - n) as f64 * 0.1);
            around = (mean, sd);
        }
    }
    let (_, scale, off) = best;

    // The path of shifts through the film, as steps of 50 ms around the overall one.
    const STEP: f64 = 0.05;
    const JUMP: f32 = 7.0;
    const CREEP: f32 = 0.06;
    let half = (reach.min(75.0) / STEP) as usize;
    let width = 2 * half + 1;
    let shift = |d: usize| off + (d as f64 - half as f64) * STEP;
    let mut back = vec![0u16; width * lines.len()];
    let mut now: Vec<f32> = vec![0.0; width];
    let mut prev = now.clone();
    for (k, (a, b)) in lines.iter().enumerate() {
        std::mem::swap(&mut now, &mut prev);
        let (far, top) = prev.iter().enumerate().fold((0, f32::MIN), |m, (i, v)| if *v > m.1 { (i, *v) } else { m });
        for d in 0..width {
            let (mut from, mut v) = (d, prev[d]);
            for e in [d.wrapping_sub(1), d + 1] {
                if e < width && prev[e] - CREEP > v {
                    (from, v) = (e, prev[e] - CREEP);
                }
            }
            if top - JUMP > v {
                (from, v) = (far, top - JUMP);
            }
            back[k * width + d] = from as u16;
            let s = shift(d);
            now[d] = v + sp.fit(a * scale + s, b * scale + s);
        }
    }
    let mut d = now.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?.0;
    let mut path = vec![0.0; lines.len()];
    for k in (0..lines.len()).rev() {
        path[k] = shift(d);
        d = usize::from(back[k * width + d]);
    }

    // Cut where the shift jumps, and drop scraps too short to trust.
    let mut parts: Vec<(usize, usize)> = vec![];
    let mut s = 0;
    for k in 1..=lines.len() {
        if k == lines.len() || (path[k] - path[k - 1]).abs() > 0.35 {
            parts.push((s, k));
            s = k;
        }
    }
    let solid = |p: &(usize, usize)| p.1 - p.0 >= 8 && lines[p.1 - 1].1 - lines[p.0].0 >= 25.0;
    if parts.iter().any(solid) {
        parts.retain(solid);
    } else {
        parts = vec![(0, lines.len())];
    }
    let mut pieces: Vec<Piece> = vec![];
    for (i, j) in parts {
        // A straight line through the path: level for a plain shift, sloped for drift.
        let n = (j - i) as f64;
        let (mx, my) = (lines[i..j].iter().map(|l| l.0).sum::<f64>() / n, path[i..j].iter().sum::<f64>() / n);
        let (mut xy, mut xx) = (0.0, 1e-9);
        for k in i..j {
            xy += (lines[k].0 - mx) * (path[k] - my);
            xx += (lines[k].0 - mx).powi(2);
        }
        let run = lines[j - 1].0 - lines[i].0;
        let mut slope = xy / xx;
        if (slope * run).abs() < 0.25 || slope.abs() > 0.03 {
            slope = 0.0;
        }
        let mut mid: Vec<f64> = (i..j).map(|k| path[k] - slope * lines[k].0).collect();
        mid.sort_by(f64::total_cmp);
        let base = mid[mid.len() / 2];
        let sum = |o: f64, m: f64| lines[i..j].iter().map(|(a, b)| sp.fit(a * (scale + m) + o, b * (scale + m) + o)).sum::<f32>();
        // Last, to the hundredth: turn the line slightly about its middle, then slide it.
        let mut top = (sum(base, slope), base, slope);
        if slope != 0.0 {
            for q in -20..=20 {
                let m = slope + f64::from(q) * 0.05 / run;
                for z in -10..=10 {
                    let o = base + (slope - m) * mx + f64::from(z) * 0.03;
                    let v = sum(o, m);
                    if v > top.0 {
                        top = (v, o, m);
                    }
                }
            }
        }
        for z in -25..=25 {
            let o = top.1 + f64::from(z) * 0.01;
            let v = sum(o, top.2);
            if v > top.0 + 0.02 {
                top = (v, o, top.2);
            }
        }
        let p = Piece { from: if pieces.is_empty() { 0.0 } else { lines[i].0 - 0.01 }, scale: scale + top.2, offset: top.1 };
        // Two neighbors that agree are one piece.
        match pieces.last() {
            Some(q)
                if (place(std::slice::from_ref(q), lines[i].0) - (lines[i].0 * p.scale + p.offset)).abs() < 0.12
                    && (q.scale - p.scale).abs() < 1e-4 => {}
            _ => pieces.push(p),
        }
    }
    // Certainty comes from the single best shift, against everywhere else it could have been. The pieces
    // had many more chances to fit by luck, so they can only take certainty away.
    let z = (best.0 - around.0) / around.1;
    let many = pieces.len() as f32 > 1.0 + lines.len() as f32 / 90.0;
    let confidence = (((z - 3.8) / 3.5).clamp(0.0, 1.0) * if many { 40.0 } else { 100.0 }) as u32;
    // The detector needs a moment of voice before it is convinced.
    for p in &mut pieces {
        p.offset -= LAG;
    }
    tracing::debug!("subtitle match z={z:.1} pieces={pieces:?}");
    let moved = lines.iter().map(|l| (place(&pieces, l.0) - l.0).abs()).fold(0.0, f64::max);
    Some(Match { pieces, confidence, moved })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_times_and_keeps_everything_else() {
        let p = [Piece { from: 0.0, scale: 1.0, offset: 2.0 }, Piece { from: 100.0, scale: 1.0, offset: -5.0 }];
        assert_eq!((place(&p, 10.0), place(&p, 100.0), place(&[], 3.0)), (12.0, 95.0, 3.0));
        let ass = "[Script Info]\nTitle: x, y\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:10.00,0:00:12.50,Sign,,0,0,0,,{\\pos(1,2)}One, two\nDialogue: 0,0:01:41.00,0:01:42.00,Default,,0,0,0,,مرحبا، يا\n";
        let a = apply("ass", ass, &p, 0.5);
        assert!(
            a.contains("Dialogue: 0,0:00:12.50,0:00:15.00,Sign,,0,0,0,,{\\pos(1,2)}One, two\n")
                && a.contains("0:01:36.50,0:01:37.50,Default,,0,0,0,,مرحبا، يا")
                && a.contains("Title: x, y"),
            "{a}"
        );
        assert_eq!(apply("ass", ass, &[], 0.0), ass);
        let s = apply("srt", "1\n00:00:01,000 --> 00:00:02,000\nA\nB\n\n2\n00:00:09,000 --> 00:00:10,000\nC\n", &[], -4.0);
        assert_eq!(
            s, "1\n00:00:05,000 --> 00:00:06,000\nC\n\n",
            "lines before the film starts are dropped, not piled up at zero"
        );
    }
    #[test]
    fn too_little_to_go_on() {
        assert!(find(&[], &[1; 9000]).is_none());
        let few: Vec<Cue> = (0..5).map(|i| Cue::new(i as f64 * 3.0, i as f64 * 3.0 + 1.0, "x")).collect();
        assert!(find(&few, &[1; 90000]).is_none());
        let many: Vec<Cue> = (0..500).map(|i| Cue::new(i as f64 * 3.0, i as f64 * 3.0 + 1.0, "x")).collect();
        assert!(find(&many, &[0; 90000]).is_none(), "a silent film");
        assert!(find(&many, &[1; 90000]).is_none_or(|m| m.confidence < SURE), "constant noise");
    }
}
