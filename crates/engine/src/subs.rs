//! Subtitle text: parsing, validation, repair, retiming and dual-language composition.
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default)]
    pub flag: Option<String>,
}
impl Cue {
    pub fn new(start: f64, end: f64, text: &str) -> Cue {
        Cue { start, end, text: text.into(), flag: None }
    }
}

fn time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let mut t = 0.0;
    for p in s.split(':') {
        t = t * 60.0 + p.trim().parse::<f64>().ok()?;
    }
    Some(t)
}
fn strip_tags(s: &str, open: char, close: char) -> String {
    let (mut o, mut d) = (String::new(), 0);
    for c in s.chars() {
        if c == open {
            d += 1
        } else if c == close && d > 0 {
            d -= 1
        } else if d == 0 {
            o.push(c)
        }
    }
    o
}
/// Decodes common legacy encodings: Arabic SRT files are very often Windows-1256.
pub fn decode(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into();
    }
    if b.starts_with(&[0xFF, 0xFE]) {
        return String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
    }
    if b.starts_with(&[0xFE, 0xFF]) {
        return String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>());
    }
    if let Ok(s) = std::str::from_utf8(b) {
        return s.into();
    }
    const HI: &str = "€پ‚ƒ„…†‡ˆ‰ٹ‹Œچژڈگ‘’“”•–—ک™ڑ›œ\u{200c}\u{200d}ں\u{a0}،¢£¤¥¦§¨©ھ«¬\u{ad}®¯°±²³´µ¶·¸¹؛»¼½¾؟ہءآأؤإئابةتثجحخدذرزسشصض×طظعغـفقكàلâمنهوçèéêëىيîï\u{64b}\u{64c}\u{64d}\u{64e}ô\u{64f}\u{650}÷\u{651}ù\u{652}ûü\u{200e}\u{200f}ے";
    let t: Vec<char> = HI.chars().collect();
    b.iter().map(|c| if *c < 128 { *c as char } else { t[*c as usize - 128] }).collect()
}

pub fn parse(s: &str) -> Vec<Cue> {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = vec![];
    if s.contains("[Events]") {
        let mut f: Vec<String> = vec![];
        for l in s.lines() {
            if let Some(x) = l.strip_prefix("Format:") {
                f = x.split(',').map(|x| x.trim().to_lowercase()).collect();
            } else if let Some(x) = l.strip_prefix("Dialogue:") {
                let p: Vec<&str> = x.splitn(f.len().max(1), ',').collect();
                let g = |k: &str| f.iter().position(|n| n == k).and_then(|i| p.get(i));
                let (Some(a), Some(b), Some(t)) = (g("start").and_then(|t| time(t)), g("end").and_then(|t| time(t)), g("text"))
                else {
                    continue;
                };
                if t.contains("\\p1") {
                    continue;
                } // vector drawing, not text
                let t = strip_tags(t, '{', '}').replace("\\N", "\n").replace("\\n", " ").replace("\\h", " ");
                if !t.trim().is_empty() {
                    out.push(Cue::new(a, b, t.trim()));
                }
            }
        }
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        return out;
    }
    let mut lines = s.lines().peekable();
    while let Some(l) = lines.next() {
        let Some((a, b)) = l.split_once("-->") else { continue };
        let (Some(a), Some(b)) = (time(a), time(b.split_whitespace().next().unwrap_or(""))) else { continue };
        let mut t = vec![];
        while let Some(n) = lines.peek() {
            if n.trim().is_empty() || n.contains("-->") {
                break;
            }
            t.push(strip_tags(&strip_tags(n, '<', '>'), '{', '}').trim().to_string());
            lines.next();
        }
        // Missing blank line: the next cue's counter was swallowed as text.
        if lines.peek().is_some_and(|n| n.contains("-->")) && t.last().is_some_and(|x| x.parse::<u32>().is_ok()) {
            t.pop();
        }
        let t = t.join("\n");
        if !t.trim().is_empty() {
            out.push(Cue::new(a, b, &t));
        }
    }
    out
}
fn stamp(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}
pub fn to_srt(c: &[Cue]) -> String {
    c.iter()
        .enumerate()
        .map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(c.start, ','), stamp(c.end, ','), c.text))
        .collect()
}

pub fn is_arabic(c: char) -> bool {
    matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{8a0}'..='\u{8ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}
pub fn arabic_ratio(s: &str) -> f64 {
    let (mut a, mut n) = (0, 0);
    for c in s.chars().filter(|c| c.is_alphabetic()) {
        n += 1;
        if is_arabic(c) {
            a += 1;
        }
    }
    if n == 0 { 0.0 } else { a as f64 / n as f64 }
}
pub fn guess_lang(c: &[Cue]) -> &'static str {
    let s: String = c.iter().step_by((c.len() / 80).max(1)).map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ").to_lowercase();
    if arabic_ratio(&s) > 0.5 {
        return "ar";
    }
    if s.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        return "ja";
    }
    let w: Vec<&str> = s.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    let hits = w.iter().filter(|w| ["the", "you", "and", "is", "to", "it", "what", "that", "this", "i"].contains(w)).count();
    if w.len() > 5 && hits as f64 / w.len() as f64 > 0.12 { "en" } else { "" }
}

/// Explicit embedding makes each Arabic line right-to-left even when it starts with a Latin name,
/// a number or punctuation; renderers otherwise assume a left-to-right paragraph.
pub fn rtl(text: &str) -> String {
    text.lines()
        .map(|l| if l.chars().any(is_arabic) { format!("\u{202b}{l}\u{202c}") } else { l.into() })
        .collect::<Vec<_>>()
        .join("\n")
}
/// Body handed to the player: ASS stays untouched, text formats get direction marks.
pub fn for_player(format: &str, body: &str) -> String {
    if format == "ass" {
        return body.into();
    }
    let mut c = parse(body);
    for x in &mut c {
        x.text = rtl(&x.text);
    }
    to_srt(&c)
}

pub fn retime(c: &mut [Cue], offset: f64, scale: f64) {
    for x in c {
        x.start = x.start * scale + offset;
        x.end = x.end * scale + offset;
    }
}

const WIDTH: usize = 42;
fn wrap(t: &str) -> Vec<String> {
    let words: Vec<&str> = t.split_whitespace().collect();
    let total = t.split_whitespace().map(|w| w.chars().count() + 1).sum::<usize>().saturating_sub(1);
    if total <= WIDTH {
        return vec![words.join(" ")];
    }
    // Balance: aim for equal lines rather than one full line and an orphan.
    let n = total.div_ceil(WIDTH);
    let goal = (total as f64 / n as f64).ceil() as usize;
    let mut out = vec![String::new()];
    for w in words {
        let made = out.len();
        let l = out.last_mut().unwrap();
        let len = l.chars().count();
        if len > 0 && (len + 1 + w.chars().count() > WIDTH || (len >= goal && made < n)) {
            out.push(w.into());
        } else {
            if len > 0 {
                l.push(' ');
            }
            l.push_str(w);
        }
    }
    out
}

/// Speech models sometimes leave a word or two stranded in their own split-second cue. Those join
/// the neighbour they run into, so nothing flashes past unread.
pub fn join_fragments(cues: Vec<Cue>) -> Vec<Cue> {
    let mut out: Vec<Cue> = vec![];
    for c in cues {
        let brief = |c: &Cue| c.end - c.start < 0.8;
        if let Some(p) = out.last_mut()
            && (brief(p) || brief(&c))
            && c.start - p.end < 0.2
            && p.text.chars().count() + c.text.chars().count() < 2 * WIDTH
        {
            p.end = c.end;
            p.text = format!("{} {}", p.text, c.text);
            p.flag = p.flag.take().or(c.flag);
            continue;
        }
        out.push(c);
    }
    out
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub issues: Vec<String>,
    pub flagged: u32,
    pub dropped: u32,
}

/// Repairs what is safe to repair in machine-made tracks and flags what a person should look at.
pub fn validate(mut cues: Vec<Cue>, lang: &str, duration: f64) -> (Vec<Cue>, Report) {
    let mut r = Report::default();
    let mut note = |n: usize, m: &str| {
        if n > 0 {
            r.issues.push(format!("{n} {m}"));
        }
    };
    let (mut chars, mut stamps) = (0, 0);
    for c in &mut cues {
        let before = c.text.clone();
        // NFKC folds pre-shaped Arabic letters back to normal ones so the renderer can shape them.
        c.text = c.text.chars().flat_map(|c| if ('\u{fb50}'..='\u{fdff}').contains(&c) || ('\u{fe70}'..='\u{fefc}').contains(&c) { c.nfkc().collect::<Vec<_>>() } else { vec![c] })
            .filter(|c| !(c.is_control() && *c != '\n') && !matches!(c, '\u{fffd}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}')).collect::<String>().trim().into();
        if c.text != before.trim() {
            chars += 1;
        }
        if lang == "ar" && c.text.chars().any(is_arabic) {
            c.text = c.text.replace('?', "؟").replace(';', "؛").replace(", ", "، ");
        }
        if !c.start.is_finite() || !c.end.is_finite() || c.start < 0.0 || c.end <= c.start {
            stamps += 1;
            c.start = if c.start.is_finite() { c.start.max(0.0) } else { 0.0 };
            if c.end.is_nan() || c.end <= c.start {
                c.end = c.start + 1.5;
            }
        }
    }
    note(chars, "lines had invalid or pre-shaped characters (fixed)");
    note(stamps, "invalid timestamps (fixed)");
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    let n0 = cues.len();
    cues.retain(|c| !c.text.is_empty() && (duration <= 0.0 || c.start < duration));
    note(n0 - cues.len(), "empty or out-of-range lines (removed)");

    // Speech models loop on music and silence. Three or more identical lines in a row collapse to one.
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let (mut out, mut looped): (Vec<Cue>, usize) = (vec![], 0);
    let mut i = 0;
    while i < cues.len() {
        let k = key(&cues[i].text);
        let mut j = i + 1;
        while j < cues.len() && key(&cues[j].text) == k {
            j += 1;
        }
        if j - i >= 3 {
            looped += j - i - 1;
            let mut c = cues[i].clone();
            c.flag = Some("Repeated text removed after this line".into());
            out.push(c);
        } else {
            out.extend_from_slice(&cues[i..j]);
        }
        i = j;
    }
    let mut stock = 0;
    for c in &mut out {
        let l = c.text.to_lowercase();
        if [
            "thanks for watching",
            "thank you for watching",
            "subscribe to",
            "subtitles by",
            "amara.org",
            "اشترك في القناة",
            "اشتركوا في القناة",
            "ترجمة نانسي",
        ]
        .iter()
        .any(|p| l.contains(p))
        {
            stock += 1;
            c.flag.get_or_insert("Looks like a phrase speech models invent during silence".into());
        }
        let w: Vec<String> = c.text.split_whitespace().map(|w| w.to_lowercase()).collect();
        if w.len() >= 8 {
            let u: std::collections::HashSet<_> = w.iter().collect();
            if u.len() * 4 <= w.len() {
                c.flag.get_or_insert("Same words repeated many times".into());
            }
        }
    }
    note(looped, "repeated lines (removed)");
    note(stock, "possibly invented phrases (flagged)");

    // Long cues are split in time, proportionally to text.
    let mut split = 0;
    let mut cues: Vec<Cue> = vec![];
    for c in out {
        let lines = if c.text.lines().count() <= 2 && c.text.lines().all(|l| l.chars().count() <= WIDTH) {
            c.text.lines().map(String::from).collect()
        } else {
            wrap(&c.text)
        };
        if lines.len() <= 2 {
            cues.push(Cue { text: lines.join("\n"), ..c });
            continue;
        }
        split += 1;
        let total: usize = lines.iter().map(|l| l.chars().count()).sum();
        let (mut t, len) = (c.start, c.end - c.start);
        for p in lines.chunks(2) {
            let d = len * p.iter().map(|l| l.chars().count()).sum::<usize>() as f64 / total as f64;
            cues.push(Cue { start: t, end: t + d, text: p.join("\n"), flag: c.flag.clone() });
            t += d;
        }
    }
    note(split, "overlong lines (split)");
    let (mut over, mut short, mut fast) = (0, 0, 0);
    for i in 0..cues.len() {
        let next = cues.get(i + 1).map_or(f64::MAX, |n| n.start);
        let c = &mut cues[i];
        if c.end > next {
            over += 1;
            c.end = next.max(c.start + 0.05);
        }
        if c.end - c.start < 0.8 {
            short += 1;
            c.end = (c.start + 0.8).min(next).max(c.end);
        }
        // Borrow idle time after the line for comfortable reading.
        let need = c.text.chars().count() as f64 / 20.0;
        if c.end - c.start < need {
            c.end = (c.start + need).min(next - 0.04).max(c.end);
        }
        if c.text.chars().count() as f64 / (c.end - c.start).max(0.05) > 30.0 {
            fast += 1;
            c.flag.get_or_insert("Too fast to read comfortably".into());
        }
    }
    note(over, "overlaps (trimmed)");
    note(short, "very short lines (extended where possible)");
    note(fast, "lines too fast to read (flagged)");
    if lang == "ar" || lang == "en" {
        let wrong = cues
            .iter_mut()
            .filter(|c| {
                c.text.chars().filter(|c| c.is_alphabetic()).count() > 6 && ((arabic_ratio(&c.text) > 0.5) != (lang == "ar"))
            })
            .map(|c| {
                c.flag.get_or_insert("Wrong language".into());
            })
            .count();
        note(wrong, "lines in the wrong language (flagged)");
    }
    if cues.len() > 30 && cues.iter().filter(|c| c.text.chars().any(|c| ".,!?؟،…".contains(c))).count() * 10 < cues.len() {
        r.issues.push("Punctuation is mostly missing".into());
    }
    r.flagged = cues.iter().filter(|c| c.flag.is_some()).count() as u32;
    r.dropped = (n0.saturating_sub(cues.len())) as u32;
    (cues, r)
}

/// Finds the shift (and frame-rate mismatch) that best lines cues up with detected speech.
/// Returns (offset, scale, coverage before, coverage after).
pub fn align(cues: &[Cue], speech: &[(f64, f64)]) -> Option<(f64, f64, f64, f64)> {
    const STEP: f64 = 0.05;
    let end = speech.last()?.1 + 120.0;
    if cues.len() < 5 || end > 40_000.0 {
        return None;
    }
    let mut on = vec![0u32; (end / STEP) as usize + 2];
    for (a, b) in speech {
        for x in on.iter_mut().take((b / STEP) as usize + 1).skip((a / STEP) as usize) {
            *x = 1;
        }
    }
    let mut sum = vec![0u32; on.len() + 1];
    for (i, x) in on.iter().enumerate() {
        sum[i + 1] = sum[i] + x;
    }
    let at = |t: f64| sum[((t / STEP).max(0.0) as usize).min(on.len())] as f64 * STEP;
    let total: f64 = cues.iter().map(|c| c.end - c.start).sum();
    // Edges carry the timing: reward speech right after a cue starts, penalize speech just before.
    let score = |o: f64, s: f64| {
        cues.iter()
            .map(|c| {
                let (a, b) = (c.start * s + o, c.end * s + o);
                at(b) - at(a) + (at(a + 0.3) - at(a)) - (at(a) - at(a - 0.3))
            })
            .sum::<f64>()
    };
    let cover = |o: f64, s: f64| cues.iter().map(|c| at(c.end * s + o) - at(c.start * s + o)).sum::<f64>() / total;
    let mut best = (score(0.0, 1.0), 0.0, 1.0);
    for s in [1.0, 25.0 / 23.976, 23.976 / 25.0, 25.0 / 24.0, 24.0 / 25.0, 24.0 / 23.976, 23.976 / 24.0] {
        let (mut top, mut o) = ((f64::MIN, 0.0), -90.0);
        while o <= 90.0 {
            let v = score(o, s);
            if v > top.0 {
                top = (v, o);
            }
            o += 0.25;
        }
        let c = top.1;
        let mut o = c - 0.3;
        while o <= c + 0.3 {
            let v = score(o, s);
            if v > top.0 {
                top = (v, o);
            }
            o += 0.02;
        }
        // A different frame rate must win clearly, not by noise.
        if top.0 > best.0 + if s == 1.0 { 0.0 } else { total * 0.04 } {
            best = (top.0, top.1, s);
        }
    }
    Some((best.1, best.2, cover(0.0, 1.0), cover(best.1, best.2)))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Style {
    pub font: String,
    pub size: f64,
    pub color: String,
    pub outline: f64,
    pub background: f64,
}
impl Default for Style {
    fn default() -> Self {
        Style { font: "Segoe UI".into(), size: 46.0, color: "#FFFFFF".into(), outline: 2.4, background: 0.0 }
    }
}
fn ass_color(hex: &str, alpha: f64) -> String {
    let h = hex.trim_start_matches('#');
    let ok = h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit());
    let h = if ok { h } else { "FFFFFF" };
    format!("&H{:02X}{}{}{}", ((1.0 - alpha) * 255.0) as u8, &h[4..6], &h[2..4], &h[0..2]).to_uppercase()
}
fn ass_time(t: f64) -> String {
    let c = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", c / 360_000, c / 6000 % 60, c / 100 % 60, c % 100)
}

/// Merges two tracks into one ASS script with separate styles: `top` sits directly above `bottom`.
pub fn dual(bottom: &[Cue], top: &[Cue], bs: &Style, ts: &Style, margin: u32) -> String {
    let style = |n: &str, s: &Style, m: u32| {
        format!(
            "Style: {n},{},{:.0},{},{},{},{},0,0,0,0,100,100,0,0,{},{:.1},0,2,60,60,{m},-1\n",
            s.font.replace([',', '\n'], ""),
            s.size,
            ass_color(&s.color, 1.0),
            ass_color(&s.color, 1.0),
            ass_color("#000000", if s.background > 0.0 { s.background } else { 1.0 }),
            ass_color("#000000", s.background),
            if s.background > 0.0 { 3 } else { 1 },
            s.outline
        )
    };
    let mut o = String::from(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding\n",
    );
    // Reserve two lines for the bottom track so neither one jumps when the other changes.
    o += &style("Bottom", bs, margin);
    o += &style("Top", ts, margin + (bs.size * 2.5) as u32);
    o += "\n[Events]\nFormat: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n";
    for (cues, st) in [(bottom, "Bottom"), (top, "Top")] {
        for c in cues {
            let t = rtl(&c.text).replace(['{', '}'], "").replace('\\', "/").replace('\n', "\\N");
            o += &format!("Dialogue: 0,{},{},{st},,0,0,0,,{t}\n", ass_time(c.start), ass_time(c.end));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_formats() {
        let srt =
            "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i>\r\nthere\r\n\r\n2\r\n00:01:00,000 --> 00:01:01,000\r\nBye\r\n";
        let c = parse(srt);
        assert_eq!(c, vec![Cue::new(1.0, 2.5, "Hello\nthere"), Cue::new(60.0, 61.0, "Bye")]);
        assert_eq!(parse(&to_srt(&c)), c, "round trip");
        assert_eq!(parse("WEBVTT\n\n00:01.000 --> 00:02.000 align:start\nHi\n")[0], Cue::new(1.0, 2.0, "Hi"));
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:05.00,0:00:06.50,Default,,0,0,0,,{\\i1}One, two{\\i0}\\Nthree\nDialogue: 0,0:00:01.00,0:00:02.00,Sign,,0,0,0,,{\\p1}m 0 0 l 1 1\n";
        assert_eq!(parse(ass), vec![Cue::new(5.0, 6.5, "One, two\nthree")]);
        assert_eq!(
            parse("1\n00:00:01,000 --> 00:00:02,000\nA\n2\n00:00:03,000 --> 00:00:04,000\nB\n").len(),
            2,
            "tolerates missing blank lines"
        );
        assert!(parse("garbage \u{0} --> nope").is_empty());
    }
    #[test]
    fn arabic_encodings() {
        assert_eq!(decode(&[0xE3, 0xD1, 0xCD, 0xC8, 0xC7]), "مرحبا", "Windows-1256");
        assert_eq!(decode("مرحبا".as_bytes()), "مرحبا");
    }
    #[test]
    fn repairs_machine_output() {
        let mut v = vec![
            Cue::new(1.0, 5.0, "ﻣﺮﺣﺒﺎ, ﻛﻴﻒ ﺣﺎﻟﻚ?"),
            Cue::new(4.0, 4.1, "نعم"),
            Cue::new(9.0, 8.0, "حسنا"),
            Cue::new(500.0, 501.0, "خارج المدة"),
        ];
        for i in 0..6 {
            v.push(Cue::new(20.0 + i as f64, 21.0 + i as f64, "موسيقى"));
        }
        let (c, r) = validate(v, "ar", 100.0);
        assert_eq!(c[0].text, "مرحبا، كيف حالك؟");
        assert!(c[0].end <= c[1].start && c[1].end - c[1].start >= 0.79);
        assert!(c.windows(2).all(|w| w[0].end <= w[1].start + 1e-9 && w[0].end > w[0].start));
        assert_eq!(c.iter().filter(|c| c.text == "موسيقى").count(), 1);
        assert_eq!(c.len(), 4);
        assert!(r.flagged >= 1 && r.issues.len() >= 4, "{r:?}");
    }
    #[test]
    fn joins_stranded_words() {
        let c = join_fragments(vec![
            Cue::new(1.0, 3.0, "I told you"),
            Cue::new(3.0, 3.2, "twice."),
            Cue::new(6.0, 6.3, "No."),
            Cue::new(9.0, 11.0, "Fine"),
        ]);
        assert_eq!(
            c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
            ["I told you twice.", "No.", "Fine"],
            "an isolated short reply stays its own line"
        );
    }
    #[test]
    fn splits_long_and_flags_language() {
        let (c, _) = validate(vec![Cue::new(0.0, 10.0, &"word ".repeat(40))], "en", 0.0);
        assert!(
            c.len() > 1 && c.iter().all(|c| c.text.lines().count() <= 2 && c.text.lines().all(|l| l.chars().count() <= WIDTH))
        );
        assert!((c.last().unwrap().end - 10.0).abs() < 0.01);
        let (c, _) = validate(vec![Cue::new(0.0, 3.0, "This was never translated")], "ar", 0.0);
        assert_eq!(c[0].flag.as_deref(), Some("Wrong language"));
    }
    #[test]
    fn recovers_offset_and_frame_rate() {
        // Irregular speech, as in real dialogue.
        let (mut t, mut speech, mut x) = (5.0, vec![], 7u64);
        for _ in 0..300 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let d = 0.8 + (x >> 40) as f64 % 300.0 / 100.0;
            speech.push((t, t + d));
            t += d + 0.4 + (x >> 50) as f64 % 60.0 / 10.0;
        }
        let truth: Vec<Cue> = speech.iter().map(|s| Cue::new(s.0, s.1, "x")).collect();
        let mut late = truth.clone();
        retime(&mut late, 3.4, 1.0);
        let (o, s, before, after) = align(&late, &speech).unwrap();
        assert!((o + 3.4).abs() < 0.1 && s == 1.0 && after > before, "{o} {s}");
        let mut pal = truth.clone();
        retime(&mut pal, 0.0, 23.976 / 25.0);
        let (o, s, ..) = align(&pal, &speech).unwrap();
        assert!((s - 25.0 / 23.976).abs() < 1e-6 && o.abs() < 0.15, "{o} {s}");
        assert_eq!(
            align(&truth, &speech).map(|x| ((x.0 * 10.0f64).round(), x.1)).unwrap(),
            (0.0, 1.0),
            "leaves good timing alone"
        );
    }
    #[test]
    fn dual_is_well_formed() {
        let s = dual(
            &[Cue::new(1.0, 2.0, "مرحبا John!")],
            &[Cue::new(1.0, 2.0, "Hello {\\b1}John!")],
            &Style::default(),
            &Style { color: "#FFD060".into(), ..Default::default() },
            48,
        );
        assert!(s.contains("\u{202b}مرحبا John!\u{202c}") && s.contains("&H0060D0FF"));
        assert!(!s.contains("{"), "no injected override tags");
        assert_eq!(parse(&s).len(), 2);
    }
}
