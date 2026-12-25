//! Subtitles that appear while they are still being made. The film is heard in short pieces, each piece
//! is translated a few lines at a time, and the scene being watched always goes first. Everything done is
//! kept on disk, so a pause, a crash or a restart costs at most one piece.
use crate::tools;
use crate::{
    Engine,
    media::normalize_lang,
    ollama::{self, Fault, Kind},
    subgen::{Held, Helper, Job, MODELS, Talk, atomic_write, is_fault},
    subs::{self, Cue},
};
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// The soundtrack is taken out of the film this many seconds at a time.
const PART: f64 = 600.0;
/// Two parts meet at the quietest moment this close to the border.
const EDGE: f64 = 15.0;
/// Lines translated in one request.
const GROUP: usize = 20;

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Piece {
    from: f64,
    to: f64,
    cues: Option<Vec<Cue>>,
    gaps: u32,
}
/// What has been heard so far.
#[derive(Serialize, Deserialize, Default)]
struct Sound {
    lang: String,
    /// Where parts meet, once either neighbour has looked.
    cuts: BTreeMap<usize, f64>,
    parts: BTreeMap<usize, Vec<Piece>>,
}
struct Target {
    lang: &'static str,
    /// Every line tried so far: the translation, or nothing where the model had none.
    done: BTreeMap<String, Option<String>>,
    file: PathBuf,
    failed: Option<String>,
    ready: bool,
}
/// Which unit of hearing comes next.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Next {
    Part(usize),
    Piece(usize, usize),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Hear,
    Translate,
    Finish,
}
/// Speech recognition and translation take turns when both models don't fit in memory at once.
#[derive(Clone, Copy, Debug)]
struct Turn {
    hearing: bool,
    /// Seconds of film heard in this turn, and how many there may be.
    heard: f64,
    most: f64,
}
impl Turn {
    /// Short at first, so the first translated lines come soon; then longer, because every change of
    /// model costs its loading time.
    fn first() -> Turn {
        Turn { hearing: true, heard: 0.0, most: 300.0 }
    }
}

/// How soon something at `from`..`to` is needed by someone watching at `pos`. What is behind them comes last.
fn rank(from: f64, to: f64, pos: f64) -> f64 {
    if to > pos - 2.0 { (from - pos).max(0.0) } else { 1e7 + from }
}
fn choose(hear: Option<f64>, say: Option<f64>, turn: &mut Option<Turn>) -> Step {
    let (h, s) = match (hear, say) {
        (None, None) => return Step::Finish,
        (Some(_), None) => {
            if let Some(t) = turn.as_mut().filter(|t| !t.hearing) {
                *t = Turn { hearing: true, heard: 0.0, most: t.most * 4.0 };
            }
            return Step::Hear;
        }
        (None, Some(_)) => return Step::Translate,
        (Some(h), Some(s)) => (h, s),
    };
    let Some(t) = turn else {
        return if s <= h { Step::Translate } else { Step::Hear };
    };
    // Someone jumped to a scene nobody has heard yet.
    if !t.hearing && h < 60.0 && s > h + 60.0 {
        *t = Turn::first();
    } else if t.hearing && (t.heard >= t.most || s < 120.0 && h >= 240.0) {
        // Enough was heard, or what was heard is about to be spoken.
        t.hearing = false;
    }
    if t.hearing { Step::Hear } else { Step::Translate }
}
fn key(c: &Cue) -> String {
    format!("{:.0}|{}", c.start * 1000.0, c.text)
}

struct Live<'a> {
    e: &'a Arc<Engine>,
    j: &'a Job,
    film: &'a Path,
    work: &'a Path,
    long: f64,
    /// Finished lines to translate from. Without them, the film has to be heard first.
    text: Option<(String, Vec<Cue>)>,
    sound: Sound,
    kept: PathBuf,
    /// The part the worker has in memory.
    open: Option<usize>,
    ear: Option<Helper>,
    /// The built-in translator, when it is the one in use.
    mt: Option<Helper>,
    /// Address and name of the model in Ollama, or nothing for the built-in one.
    llm: Option<Option<(String, String)>>,
    warm: Option<Instant>,
    by: String,
    turn: Option<Turn>,
    targets: Vec<Target>,
    aimed: bool,
    /// When each track was last shown, and with how many lines.
    shown: BTreeMap<String, (Instant, usize)>,
    /// The host is older and would show unfinished tracks as finished.
    quiet: bool,
    heard_out: bool,
    /// Seconds spent, and seconds of film or lines done in them.
    pace: [(f64, f64); 2],
}

impl Engine {
    /// The position in this film, if it is the one playing here.
    fn watching(&self, hash: &str) -> Option<f64> {
        let at = self.play.player.lock().as_ref().and_then(|p| p.num("time-pos"));
        let s = self.play.s.lock();
        s.media.as_ref().filter(|m| m.hash == hash).and(at).map(|x| x - s.shift)
    }

    pub(crate) async fn subs_live(
        self: &Arc<Self>,
        j: &Job,
        film: &Path,
        work: &Path,
        text: Option<(String, Vec<Cue>)>,
        have: HashSet<String>,
        force: bool,
    ) -> Result<String> {
        let m = self.asr_model();
        let id = blake3::hash(format!("{}|a0|{}|v2|beam5", j.media.hash, m.id).as_bytes()).to_hex()[..24].to_string();
        let mut l = Live {
            e: self,
            j,
            film,
            work,
            long: j.media.info.duration,
            text,
            sound: Sound::default(),
            kept: work.join(format!("asr-{id}.part.json")),
            open: None,
            ear: None,
            mt: None,
            llm: None,
            warm: None,
            by: String::new(),
            turn: None,
            targets: vec![],
            aimed: false,
            shown: BTreeMap::new(),
            quiet: false,
            heard_out: false,
            pace: [(0.0, 0.0); 2],
        };
        let full = work.join(format!("asr-{id}.json"));
        if l.text.is_some() {
            l.heard_out = true;
        } else if force {
            let _ = std::fs::remove_file(&l.kept);
        } else if let Some(x) = read::<(String, Vec<Cue>)>(&full) {
            l.show_heard(&x.0, &x.1, None).await?;
            l.heard_out = true;
            l.text = Some(x);
        } else {
            l.sound = read(&l.kept).unwrap_or_default();
        }
        // The language someone reads comes first when there are two to make.
        let first = self.store.settings().ui["subs"].as_str().unwrap_or("").to_string();
        let mut order = ["en", "ar"];
        order.sort_by_key(|x| !first.starts_with(x));
        let missing: Vec<&'static str> = order.into_iter().filter(|t| !have.contains(*t)).collect();
        let r = l.run(&missing, &full).await;
        if r.is_err() {
            // What is there is worth having, also when the rest never comes.
            let _ = l.show(true).await;
        }
        l.rest().await;
        r
    }
}
fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
fn write(p: &Path, v: &impl Serialize) {
    if let Err(e) = serde_json::to_vec(v).map_err(Into::into).and_then(|b| atomic_write(p, &b)) {
        tracing::warn!("couldn't save the subtitles so far: {e:#}");
    }
}

impl Live<'_> {
    fn lang(&self) -> &str {
        self.text.as_ref().map_or(&self.sound.lang, |t| &t.0)
    }
    /// The lines to translate from, in order.
    fn lines(&self) -> Vec<Cue> {
        match &self.text {
            Some(t) => t.1.clone(),
            None => self.sound.parts.values().flatten().filter_map(|p| p.cues.as_deref()).flatten().cloned().collect(),
        }
    }
    fn parts(&self) -> usize {
        ((self.long / PART).round() as usize).max(1)
    }
    fn border(&self, i: usize) -> f64 {
        if i >= self.parts() { self.long.max(1.0) } else { i as f64 * PART }
    }
    /// How much of the film has been heard, from 0 to 1.
    fn heard(&self) -> f64 {
        if self.heard_out {
            return 1.0;
        }
        let share = |i: usize| {
            self.sound.parts.get(&i).map_or(0.0, |l| {
                let all: f64 = l.iter().map(|p| p.to - p.from).sum();
                let done: f64 = l.iter().filter(|p| p.cues.is_some()).map(|p| p.to - p.from).sum();
                if all > 0.0 { done / all } else { 1.0 }
            }) * (self.border(i + 1) - self.border(i))
        };
        ((0..self.parts()).map(share).sum::<f64>() / self.long.max(1.0)).min(1.0)
    }
    fn next_heard(&self, pos: f64) -> Option<(f64, Next)> {
        if self.heard_out {
            return None;
        }
        let new = (0..self.parts())
            .filter(|i| !self.sound.parts.contains_key(i))
            .map(|i| (rank(self.border(i), self.border(i + 1), pos), Next::Part(i)));
        let known = self.sound.parts.iter().flat_map(|(i, l)| {
            let open = l.iter().enumerate().filter(|(_, p)| p.cues.is_none());
            open.map(move |(k, p)| (rank(p.from, p.to, pos), Next::Piece(*i, k)))
        });
        // A part that must still be looked at goes first when nothing nearer is waiting.
        known.chain(new).min_by(|a, b| a.0.total_cmp(&b.0))
    }
    /// The next lines to translate: which language, and where they are in `lines`.
    fn next_said(&self, lines: &[Cue], pos: f64) -> Option<(f64, usize, Vec<usize>)> {
        let mut best: Option<(f64, usize, usize)> = None;
        for (t, x) in self.targets.iter().enumerate().filter(|(_, t)| !t.ready && t.failed.is_none()) {
            for (i, c) in lines.iter().enumerate() {
                if x.done.contains_key(&key(c)) {
                    continue;
                }
                let r = rank(c.start, c.end, pos);
                if best.is_none_or(|b| r < b.0) {
                    best = Some((r, t, i));
                }
            }
        }
        let (r, t, i) = best?;
        let open = |i: &usize| !self.targets[t].done.contains_key(&key(&lines[*i]));
        // Groups start at fixed places when everything is known, so scenes keep their size.
        let end = if self.text.is_some() { (i / GROUP + 1) * GROUP } else { i + GROUP };
        // Lines far apart in the film are no context for each other.
        let mut l: Vec<usize> = vec![];
        for k in (i..end.min(lines.len())).filter(open) {
            if l.last().is_some_and(|p| lines[k].start - lines[*p].end > 90.0) {
                break;
            }
            l.push(k);
        }
        Some((r, t, l))
    }

    /// Gives back all memory: before waiting, and at the end.
    async fn rest(&mut self) {
        (self.ear, self.mt, self.open) = (None, None, None);
        self.unload().await;
    }
    async fn unload(&mut self) {
        self.mt = None;
        if let Some(Some((base, m))) = &self.llm
            && self.warm.take().is_some()
        {
            ollama::unload(base, m).await;
        }
    }

    async fn run(&mut self, missing: &[&'static str], full: &Path) -> Result<String> {
        loop {
            match self.step(missing, full).await {
                Ok(true) => break,
                Ok(false) => {}
                Err(e) if e.is::<Held>() => {
                    self.rest().await;
                    let _ = self.show(true).await;
                    while let Some(why) = self.j.held() {
                        if self.j.cancelled() {
                            bail!("Cancelled.");
                        }
                        self.tell(why, json!({"device": null, "eta": null}));
                        tokio::time::sleep(Duration::from_millis(400)).await;
                    }
                }
                Err(e) => {
                    // Two models at once may be too much after all; one at a time needs less.
                    let full = e.downcast_ref::<Fault>().is_some_and(|f| f.kind == Kind::Memory);
                    let died = e.to_string().contains("stopped unexpectedly");
                    if self.turn.is_none() && !self.heard_out && (full || died) && !self.j.cancelled() {
                        tracing::info!("the models don't fit together, so they take turns now: {e}");
                        self.rest().await;
                        self.turn = Some(Turn::first());
                        continue;
                    }
                    return Err(e);
                }
            }
        }
        if self.lang().is_empty() || self.lines().is_empty() {
            return Ok("No speech was found, so there is nothing to subtitle.".into());
        }
        let bad: Vec<String> = self
            .targets
            .iter()
            .filter_map(|t| t.failed.as_ref().map(|e| format!("{}: {e}", if t.lang == "ar" { "Arabic" } else { "English" })))
            .collect();
        if !bad.is_empty() {
            bail!("{}", bad.join(" "));
        }
        Ok("Arabic and English are ready.".into())
    }
    /// One piece heard or one group translated. Answers whether everything is done.
    async fn step(&mut self, missing: &[&'static str], full: &Path) -> Result<bool> {
        self.j.check()?;
        if !self.aimed && !self.lang().is_empty() {
            self.aimed = true;
            self.aim(missing).await?;
        }
        let pos = self.e.watching(&self.j.media.hash).unwrap_or(0.0);
        let lines = self.lines();
        let (hear, say) = (self.next_heard(pos), self.next_said(&lines, pos));
        let step = choose(hear.map(|x| x.0), say.as_ref().map(|x| x.0), &mut self.turn);
        match step {
            Step::Hear => {
                let next = hear.unwrap().1;
                if self.turn.is_some() {
                    self.unload().await;
                }
                let t = Instant::now();
                let long = self.hear(next).await?;
                (self.pace[0].0, self.pace[0].1) = (self.pace[0].0 + t.elapsed().as_secs_f64(), self.pace[0].1 + long);
                if let Some(t) = &mut self.turn {
                    t.heard += long;
                }
            }
            Step::Translate => {
                let (_, t, which) = say.unwrap();
                if self.turn.is_some() || self.heard_out {
                    (self.ear, self.open) = (None, None);
                }
                let (now, n) = (Instant::now(), which.len() as f64);
                if let Err(e) = self.say(t, &lines, which).await {
                    let memory = e.downcast_ref::<Fault>().is_some_and(|f| f.kind == Kind::Memory);
                    self.j.check()?;
                    if memory && self.turn.is_none() && !self.heard_out {
                        return Err(e);
                    }
                    self.fail(t, e, lines.len());
                }
                (self.pace[1].0, self.pace[1].1) = (self.pace[1].0 + now.elapsed().as_secs_f64(), self.pace[1].1 + n);
            }
            Step::Finish => {}
        }
        if !self.heard_out && self.next_heard(0.0).is_none() {
            self.heard_all(full).await?;
        }
        self.settle().await?;
        self.show(false).await?;
        Ok(step == Step::Finish)
    }
    /// Which languages to make, now that the one spoken is known.
    async fn aim(&mut self, missing: &[&'static str]) -> Result<()> {
        let from = self.lang().to_string();
        for lang in missing.iter().copied().filter(|t| *t != from) {
            let mut t = Target { lang, done: BTreeMap::new(), file: PathBuf::new(), failed: None, ready: false };
            if self.llm.is_none() {
                match self.e.pick_translator().await {
                    Ok(x) => {
                        let name = |t: &str| MODELS.iter().find(|m| m.repo == t).map_or(t.to_string(), |m| m.name.to_string());
                        self.by = x.as_ref().map_or("MADLAD-400 3B".into(), |x| name(&x.1));
                        self.llm = Some(x);
                    }
                    Err(e) => {
                        t.failed = Some(e.to_string());
                        self.targets.push(t);
                        continue;
                    }
                }
            }
            if self.llm == Some(None) && (self.e.python().is_none() || !self.e.has_model("madlad-3b")) {
                t.failed = Some(
                    "no translator is available. Start Ollama with a multilingual model, or install MADLAD-400 in Settings."
                        .into(),
                );
            }
            let id = blake3::hash(format!("{from}|{lang}|{}|v3", self.by).as_bytes()).to_hex()[..24].to_string();
            t.file = self.work.join(format!("mt-{id}.part.json"));
            t.done = read(&t.file).unwrap_or_default();
            self.targets.push(t);
        }
        if !self.heard_out && !self.together().await {
            self.turn = Some(Turn::first());
        }
        Ok(())
    }
    /// Whether the speech model and the translator fit side by side. When that isn't certain, they don't.
    async fn together(&self) -> bool {
        const GB: f64 = 1e9;
        let ear = match self.e.asr_model().id {
            "large-v3" => 4.5 * GB,
            "small" => 1.2 * GB,
            _ => 2.6 * GB,
        };
        let mouth = match &self.llm {
            Some(Some((_, t))) => MODELS.iter().find(|m| m.repo == t).map_or(12.0 * GB, |m| m.bytes as f64 * 1.15 + 1.2 * GB),
            _ => 3.6 * GB,
        };
        let told = self.e.ai_memory.load(std::sync::atomic::Ordering::SeqCst) as f64;
        let cards = if told > 0.0 {
            Some(told)
        } else if self.e.store.settings().ai_device == "cpu" {
            None
        } else {
            graphics_memory().await
        };
        let ram = {
            let mut s = sysinfo::System::new();
            s.refresh_memory();
            s.total_memory() as f64
        };
        match cards {
            // The film and Windows need some of it too.
            Some(all) => all - 1.5 * GB >= ear + mouth,
            None => ram - 6.0 * GB >= ear * 1.5 + mouth,
        }
    }

    /// What is going on, how far everything is, and how long it will take at the measured pace.
    fn tell(&self, stage: &str, mut extra: Value) {
        let (heard, n) = (self.heard(), self.lines().len());
        // Lines still to come are guessed from those so far.
        let all = if heard > 0.02 { n as f64 / heard } else { 0.0 };
        let mut share = serde_json::Map::new();
        let (mut sum, mut left) = (0.0, 0.0);
        for t in self.targets.iter().filter(|t| t.failed.is_none()) {
            let x = if t.ready { 1.0 } else { (t.done.len() as f64 / all.max(1.0)).min(1.0) };
            share.insert(t.lang.into(), json!(x));
            sum += x;
            left += (1.0 - x) * all;
        }
        let hearing = self.shown.contains_key("heard") || !self.heard_out;
        let units = share.len() as f64 + if hearing { 1.0 } else { 0.0 };
        let progress = (sum + if hearing { heard } else { 0.0 }) / units.max(1.0);
        let pace = |i: usize, left: f64| {
            let (secs, n) = self.pace[i];
            if left < 0.5 { Some(0.0) } else { (n > 0.0 && secs > 2.0).then_some(left * secs / n) }
        };
        let hear_left = if hearing { (1.0 - heard) * self.long } else { 0.0 };
        let eta = pace(0, hear_left).zip(pace(1, left)).map(|x| x.0 + x.1).filter(|x| *x > 0.0);
        let v = extra.as_object_mut().unwrap();
        v.entry("eta").or_insert(json!(eta));
        v.insert("heard".into(), if hearing { json!(heard) } else { Value::Null });
        v.insert("translated".into(), share.into());
        self.j.say(stage, Some(progress), extra);
    }

    /// Takes one part of the soundtrack out of the film and has the worker look for speech in it, or
    /// recognizes one piece. Answers how many seconds of film are done with.
    async fn hear(&mut self, next: Next) -> Result<f64> {
        let model = self.e.asr_model();
        let st = self.e.store.settings();
        let check = || self.j.check();
        if self.ear.is_none() {
            self.tell("loading", json!({"model": model.name, "device": null}));
            let mut h = self
                .e
                .helper(json!({"cmd": "transcribe", "model_dir": self.e.model_dir(model.id), "device": st.ai_device, "threads": threads(), "language": self.sound.lang}))
                .await?;
            h.until("ready", Duration::from_secs(600), &check, |v| {
                if v["e"] == "stage" {
                    self.j.note(json!({"device": v["device"]}));
                }
            })
            .await?;
            (self.ear, self.open) = (Some(h), None);
        }
        self.tell("transcribing", json!({"model": model.name, "language": self.sound.lang}));
        let i = match next {
            Next::Part(i) | Next::Piece(i, _) => i,
        };
        if self.open != Some(i) {
            let (from, to, last) = (self.border(i), self.border(i + 1), i + 1 >= self.parts());
            let start = (from - EDGE).max(0.0);
            let wav = self.work.join(format!("part{i}.wav"));
            let mut c = tools::film(&self.e.tool("ffmpeg"));
            c.args(["-v", "error", "-y", "-ss", &format!("{start:.3}")]);
            if !last {
                c.args(["-t", &format!("{:.3}", to + EDGE - start)]);
            }
            c.arg("-i")
                .arg(self.film)
                .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "1", "-ar", "16000"])
                // Keeps the film's own times when the sound starts late or has holes.
                .args(["-af", "aresample=async=1:first_pts=0", "-c:a", "pcm_s16le"])
                .arg(&wav);
            let o = tools::run(&mut c, tools::Trust::Maker, Duration::from_secs(1800));
            tokio::pin!(o);
            let o = loop {
                tokio::select! {
                    o = &mut o => break o?,
                    _ = tokio::time::sleep(Duration::from_millis(300)) => self.j.check()?,
                }
            };
            if !o.status.success() {
                let _ = std::fs::remove_file(&wav);
                bail!("This file has no audio that can be transcribed.");
            }
            let edge = |k: usize| match self.sound.cuts.get(&k) {
                Some(x) => [*x, *x],
                None if k == 0 => [0.0, 0.0],
                None if k >= self.parts() => [1e9, 1e9],
                None => [self.border(k) - EDGE, self.border(k) + EDGE],
            };
            let ask = json!({"listen": {"audio": wav, "at": start, "from": edge(i), "to": edge(i + 1)}});
            let (mut found, mut lang) = (None, None);
            let h = self.ear.as_mut().unwrap();
            h.send(&ask).await?;
            let r = h
                .until("answered", Duration::from_secs(900), &check, |v| match v["e"].as_str() {
                    Some("language") => lang = v["language"].as_str().map(normalize_lang),
                    Some("part") => found = Some(v.clone()),
                    Some("ready") => self.j.note(json!({"device": v["device"]})),
                    Some("restart") => self.j.note(json!({"note": v["text"]})),
                    _ => {}
                })
                .await;
            let _ = std::fs::remove_file(&wav);
            r?;
            let v = found.ok_or_else(|| anyhow!("The subtitle engine gave no answer."))?;
            if let Some(l) = lang.filter(|_| self.sound.lang.is_empty()) {
                self.sound.lang = l;
            }
            self.open = Some(i);
            if !self.sound.parts.contains_key(&i) {
                for (k, x) in [(i, "from"), (i + 1, "to")] {
                    if k > 0 && k < self.parts() {
                        self.sound.cuts.insert(k, v[x].as_f64().unwrap_or(self.border(k)));
                    }
                }
                let pieces: Vec<(f64, f64)> = serde_json::from_value(v["pieces"].clone())?;
                let l: Vec<_> = pieces.into_iter().map(|(from, to)| Piece { from, to, cues: None, gaps: 0 }).collect();
                let quiet = l.is_empty();
                self.sound.parts.insert(i, l);
                write(&self.kept, &self.sound);
                return Ok(if quiet { to - from } else { 0.0 });
            }
        }
        let Next::Piece(_, k) = next else { return Ok(0.0) };
        let p = self.sound.parts[&i][k].clone();
        let (mut cues, mut gaps) = (vec![], 0);
        let h = self.ear.as_mut().unwrap();
        h.send(&json!({"piece": [p.from, p.to]})).await?;
        h.until("answered", Duration::from_secs(1800), &check, |v| match v["e"].as_str() {
            Some("gap") => gaps += 1,
            Some("restart") => {
                cues.clear();
                gaps = 0;
                self.j.note(json!({"note": v["text"]}));
            }
            Some("ready") => self.j.note(json!({"device": v["device"]})),
            Some("segment") => {
                let at = |k: &str| v[k].as_f64().unwrap_or(0.0);
                let mut c = Cue::new(at("start"), at("end"), v["text"].as_str().unwrap_or(""));
                if v["confidence"].as_f64().unwrap_or(1.0) < 0.45 {
                    c.flag = Some("Low confidence".into());
                }
                cues.push(c);
            }
            _ => {}
        })
        .await?;
        cues.sort_by(|a: &Cue, b| a.start.total_cmp(&b.start));
        let (cues, _) = subs::validate(subs::join_fragments(cues), &self.sound.lang, self.long);
        let slot = &mut self.sound.parts.get_mut(&i).unwrap()[k];
        (slot.cues, slot.gaps) = (Some(cues), gaps);
        write(&self.kept, &self.sound);
        // Silence between the pieces is done with as well, but only counted once the part is.
        Ok(p.to - p.from)
    }
    async fn heard_all(&mut self, full: &Path) -> Result<()> {
        let (lang, lines) = (self.sound.lang.clone(), self.lines());
        self.heard_out = true;
        (self.ear, self.open) = (None, None);
        if lines.is_empty() {
            let _ = std::fs::remove_file(&self.kept);
            return Ok(());
        }
        let gaps: u32 = self.sound.parts.values().flatten().map(|p| p.gaps).sum();
        let (_, mut rep) = subs::validate(lines.clone(), &lang, self.long);
        if gaps > 0 {
            rep.issues.push(format!("{gaps} stretches of speech have no subtitle"));
        }
        self.j.note(json!({"report": rep}));
        self.show_heard(&lang, &lines, None).await?;
        atomic_write(full, &serde_json::to_vec(&(&lang, &lines))?)?;
        let _ = std::fs::remove_file(&self.kept);
        self.text = Some((lang, lines));
        Ok(())
    }

    /// Translates some of the lines into one language.
    async fn say(&mut self, t: usize, lines: &[Cue], which: Vec<usize>) -> Result<()> {
        let to = self.targets[t].lang;
        let stage = if to == "ar" { "translating-ar" } else { "translating-en" };
        let flat = |i: usize| lines[i].text.replace('\n', " ");
        self.tell(stage, json!({"model": self.by}));
        let check = || self.j.check();
        let ask: Vec<String> = which.iter().map(|i| flat(*i)).collect();
        let Some((base, m)) = self.llm.clone().flatten() else {
            if self.mt.is_none() {
                let mut h = self
                    .e
                    .helper(json!({"cmd": "translate", "model_dir": self.e.model_dir("madlad-3b"), "device": self.e.store.settings().ai_device, "threads": threads()}))
                    .await?;
                h.until("ready", Duration::from_secs(600), &check, |v| {
                    if v["e"] == "stage" {
                        self.e.talked.lock().device = v["device"].as_str().map(String::from);
                        self.j.note(json!({"device": v["device"]}));
                    }
                })
                .await
                .inspect_err(|e| self.trouble(e))?;
                self.mt = Some(h);
            }
            let mut h = self.mt.take().unwrap();
            let done = &mut self.targets[t].done;
            let r = match h.send(&json!({"target": to, "lines": ask})).await {
                Ok(()) => {
                    h.until("answered", Duration::from_secs(600), &check, |v| {
                        if let Some(i) = v["i"].as_u64().and_then(|i| which.get(i as usize)).filter(|_| v["e"] == "line") {
                            let said = v["text"].as_str().filter(|t| !t.trim().is_empty()).map(String::from);
                            done.insert(key(&lines[*i]), said);
                        }
                    })
                    .await
                }
                Err(e) => Err(e),
            };
            write(&self.targets[t].file, &self.targets[t].done);
            r.inspect_err(|e| self.trouble(e))?;
            self.mt = Some(h);
            let mut t = self.e.talked.lock();
            t.worked();
            return Ok(());
        };
        let first = which[0];
        let mut prev: Vec<(String, String)> = (first.saturating_sub(GROUP)..first)
            .rev()
            .filter(|i| lines[first].start - lines[*i].end < 120.0)
            .filter_map(|i| Some((flat(i), self.targets[t].done.get(&key(&lines[i]))?.clone()?)))
            .take(6)
            .collect();
        prev.reverse();
        let last = *which.last().unwrap();
        let next = lines.get(last + 1).filter(|c| c.start - lines[last].end < 30.0).map(|c| c.text.as_str());
        let doing = |x: Option<&str>| self.j.note(json!({"doing": x}));
        let cold = self.warm.is_none();
        let mut talk = Talk {
            eng: self.e,
            http: ollama::client()?,
            base,
            model: &m,
            doing: &doing,
            check: &check,
            patience: Duration::from_secs(180),
            told: None,
            warm: self.warm,
        };
        let from = self.lang().to_string();
        let got = if m.to_lowercase().contains("hy-mt2") {
            self.e.ask_specialist(&mut talk, to, &prev, &ask).await
        } else {
            self.e.ask_llm(&mut talk, &self.j.media.title, &from, to, &prev, &ask, next).await
        };
        let (base, warm) = (talk.base.clone(), talk.warm);
        self.llm = Some(Some((base.clone(), m.clone())));
        // Asked once, it may be in memory even if it never answered.
        self.warm = warm.or(Some(Instant::now()));
        let got = got?;
        let x = &mut self.targets[t];
        x.done.extend(which.iter().map(|i| key(&lines[*i])).zip(got));
        write(&x.file, &x.done);
        if cold && let Some((all, gpu)) = ollama::loaded(&base, &m).await {
            self.j.note(json!({"device": if gpu == 0 { "cpu" } else if gpu < all / 100 * 95 { "part" } else { "cuda" }}));
        }
        Ok(())
    }
    fn trouble(&self, e: &anyhow::Error) {
        if !e.is::<Held>() && !self.j.cancelled() {
            self.e.talked.lock().failed(e.to_string());
        }
    }
    /// One language can't go on. The other one, and what is heard, still can.
    fn fail(&mut self, t: usize, e: anyhow::Error, all: usize) {
        let gone = is_fault(&e);
        let n = self.targets[t].done.len();
        let why = if gone && n > 0 && self.heard_out {
            format!("{e} {n} of {all} lines are done and kept. Choose \"Create what's missing\" to go on from there.")
        } else {
            e.to_string()
        };
        tracing::warn!("translating into {}: {e:#}", self.targets[t].lang);
        for (i, x) in self.targets.iter_mut().enumerate() {
            if i == t || (gone && !x.ready && x.failed.is_none()) {
                x.failed = Some(why.clone());
            }
        }
    }
    /// The track in one language, from the lines translated so far.
    fn track(&self, t: &Target, lines: &[Cue], whole: bool) -> Vec<Cue> {
        let mut out = vec![];
        for c in lines {
            let text = match t.done.get(&key(c)) {
                Some(Some(x)) => Cue { text: x.trim().into(), flag: None, ..c.clone() },
                None if !whole => continue,
                _ => Cue { flag: Some("Not translated".into()), ..c.clone() },
            };
            out.push(text);
        }
        out
    }
    /// Finishes every language that has all its lines.
    async fn settle(&mut self) -> Result<()> {
        if !self.heard_out {
            return Ok(());
        }
        let lines = self.lines();
        for i in 0..self.targets.len() {
            let t = &self.targets[i];
            if t.ready || t.failed.is_some() || lines.iter().any(|c| !t.done.contains_key(&key(c))) {
                continue;
            }
            let out = self.track(t, &lines, true);
            let lost = out.iter().filter(|c| c.flag.is_some()).count();
            if lost * 5 > out.len() {
                // Useless, so trying again should ask again.
                let _ = std::fs::remove_file(&t.file);
                let why =
                    format!("{} left {lost} of {} lines untranslated. Try a stronger multilingual model.", self.by, out.len());
                self.targets[i].failed = Some(why);
                continue;
            }
            let (cues, rep) = subs::validate(out, t.lang, self.long);
            self.j.note(json!({"report": rep}));
            let from = self.lang().to_uppercase();
            let detail = format!("from {from} · {}", self.by);
            self.e.put_track(self.j, t.lang, "srt", "translated", &detail, &subs::to_srt(&cues), &cues, None).await?;
            self.targets[i].ready = true;
        }
        Ok(())
    }
    async fn show_heard(&mut self, lang: &str, lines: &[Cue], part: Option<f64>) -> Result<()> {
        let (cues, _) = subs::validate(lines.to_vec(), lang, self.long);
        let name = self.e.asr_model().name;
        if !self.e.put_track(self.j, lang, "srt", "asr", name, &subs::to_srt(&cues), &cues, part).await? {
            self.quiet = true;
        }
        self.shown.insert("heard".into(), (Instant::now(), lines.len()));
        Ok(())
    }
    /// Lets the room see what is new: at once when it is about to be spoken, now and then otherwise.
    async fn show(&mut self, now: bool) -> Result<()> {
        if self.quiet {
            return Ok(());
        }
        let lines = self.lines();
        let pos = self.e.watching(&self.j.media.hash);
        let due = |was: Option<&(Instant, usize)>, l: &[Cue]| match was {
            None => !l.is_empty(),
            Some((_, n)) if *n == l.len() => false,
            Some((at, _)) => {
                let soon = pos.is_some_and(|p| {
                    let near = |x: &Cue| x.end > p && x.start < p + 120.0;
                    // Not enough is showing yet to last until the next time.
                    l.iter().filter(|x| near(x)).count() > 0 && !l.iter().any(|x| x.start > p + 120.0 && x.start < p + 300.0)
                });
                now || at.elapsed() > Duration::from_secs(if soon { 5 } else { 30 })
            }
        };
        if !self.heard_out && due(self.shown.get("heard"), &lines) {
            let (lang, heard) = (self.sound.lang.clone(), self.heard());
            self.show_heard(&lang, &lines, Some(heard)).await?;
        }
        for i in 0..self.targets.len() {
            let t = &self.targets[i];
            if t.ready || self.quiet {
                continue;
            }
            let l = self.track(t, &lines, false);
            if !due(self.shown.get(t.lang), &l) {
                continue;
            }
            let share = self.heard() * l.len() as f64 / lines.len().max(1) as f64;
            let (cues, _) = subs::validate(l.clone(), t.lang, self.long);
            let detail = format!("from {} · {}", self.lang().to_uppercase(), self.by);
            let body = subs::to_srt(&cues);
            if !self.e.put_track(self.j, t.lang, "srt", "translated", &detail, &body, &cues, Some(share)).await? {
                self.quiet = true;
            }
            self.shown.insert(self.targets[i].lang.into(), (Instant::now(), l.len()));
        }
        Ok(())
    }
}

/// Half of the processor, so the film, the call and everything else stay smooth.
fn threads() -> usize {
    (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).clamp(1, 8)
}
/// The memory of the largest NVIDIA card, the only kind the speech model can use.
async fn graphics_memory() -> Option<f64> {
    #[cfg(windows)]
    let tool = &tools::system32("nvidia-smi.exe")?;
    #[cfg(not(windows))]
    let tool = Path::new("nvidia-smi");
    let mut c = tools::command(tool);
    c.args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"]);
    let o = tools::run(&mut c, tools::Trust::Helper, Duration::from_secs(5)).await.ok()?;
    let mb = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.trim().parse::<f64>().ok()).fold(0.0, f64::max);
    (o.status.success() && mb > 0.0).then_some(mb * 1_048_576.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_being_watched_goes_first() {
        assert!(rank(100.0, 140.0, 120.0) < rank(140.0, 180.0, 120.0));
        assert!(rank(3000.0, 3040.0, 120.0) < rank(60.0, 100.0, 120.0), "what has passed comes last");
        assert!(rank(0.0, 40.0, 120.0) < rank(60.0, 100.0, 120.0), "and from its beginning");
    }
    #[test]
    fn two_models_side_by_side_follow_the_film() {
        let mut none = None;
        assert_eq!(choose(Some(0.0), None, &mut none), Step::Hear);
        assert_eq!(choose(Some(40.0), Some(0.0), &mut none), Step::Translate);
        assert_eq!(choose(Some(40.0), Some(1e7), &mut none), Step::Hear);
        assert_eq!(choose(None, None, &mut none), Step::Finish);
    }
    #[test]
    fn otherwise_they_take_turns_that_grow() {
        let mut t = Some(Turn::first());
        let hear = |n: f64, s: f64, t: &mut Option<Turn>| {
            t.as_mut().unwrap().heard += n;
            choose(Some(200.0), Some(s), t)
        };
        assert_eq!(hear(200.0, 0.0, &mut t), Step::Hear);
        assert_eq!(hear(100.0, 0.0, &mut t), Step::Translate);
        assert_eq!(hear(0.0, 200.0, &mut t), Step::Translate);
        // Everything heard is translated, so the next and longer turn begins.
        assert_eq!(choose(Some(400.0), None, &mut t), Step::Hear);
        assert_eq!((t.unwrap().most, t.unwrap().heard), (1200.0, 0.0));
        t.as_mut().unwrap().hearing = false;
        // A long turn is cut short when its lines are needed soon and there is a lead.
        let mut long = Some(Turn { hearing: true, heard: 500.0, most: 4800.0 });
        assert_eq!(choose(Some(200.0), Some(0.0), &mut long), Step::Hear);
        assert_eq!(choose(Some(260.0), Some(0.0), &mut long), Step::Translate);
        // Someone jumps ahead: a short turn again, there.
        assert_eq!(choose(Some(0.0), Some(1e7), &mut t), Step::Hear);
        assert_eq!(t.unwrap().most, 300.0);
    }
}
