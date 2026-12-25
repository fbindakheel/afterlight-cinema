//! Bringing in subtitle files, matching them to the film, and sharing them with the room.
//!
//! A file can stay on this PC ("only me") or go to everyone through the host. Either way its text is
//! kept exactly as it was, and its timing is a separate, reversible list of changes.
use crate::tools;
use crate::{Engine, subgen, subs, timing};
use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};

pub struct Sync {
    cancel: Arc<AtomicBool>,
    view: Value,
}
#[derive(Clone, Serialize, Deserialize)]
struct Local {
    #[serde(flatten)]
    meta: SubMeta,
    body: String,
}
const LOCAL: &str = "local:";

impl Engine {
    fn local_path(&self, hash: &str) -> Result<PathBuf> {
        if !is_hash(hash) {
            bail!("Unknown video.");
        }
        let d = self.dirs.data.join("my-subs");
        std::fs::create_dir_all(&d)?;
        Ok(d.join(format!("{hash}.json")))
    }
    fn locals(&self, hash: &str) -> Vec<Local> {
        self.local_path(hash)
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn put_locals(&self, hash: &str, l: &[Local]) -> Result<()> {
        let p = self.local_path(hash)?;
        if l.is_empty() {
            let _ = std::fs::remove_file(p);
        } else {
            subgen::atomic_write(&p, &serde_json::to_vec(l)?)?;
        }
        self.emit(json!({"t":"subs.local"}));
        Ok(())
    }
    /// Format and untouched text of a track, asked of the host once per version.
    pub(crate) async fn sub_body(&self, id: &str, rev: u32) -> Result<(String, String)> {
        if let Some(x) = id.strip_prefix(LOCAL) {
            let hash = x.split('/').next().unwrap_or("");
            let l = self.locals(hash).into_iter().find(|l| l.meta.id == id).ok_or_else(|| anyhow!("That track was removed."))?;
            return Ok((subs::format_of(&l.meta.format).into(), l.body));
        }
        let key = format!("{id}@{rev}");
        if let Some(x) = self.sub_bodies.lock().iter().find(|x| x.0 == key) {
            return Ok((x.1.clone(), x.2.clone()));
        }
        // Kept with the film, for watching without its host.
        if self.play.s.lock().solo {
            for x in self.store.shelf() {
                let l: Vec<Value> = serde_json::from_str(&x.subs).unwrap_or_default();
                if let Some(s) = l.iter().find(|s| s["id"] == id) {
                    let get = |k: &str| s[k].as_str().unwrap_or("").to_string();
                    return Ok((subs::format_of(&get("format")).into(), get("body")));
                }
            }
        }
        let v = self.link()?.call("sub.get", json!({"id": id})).await?;
        let (f, b) =
            (subs::format_of(v["format"].as_str().unwrap_or("")).to_string(), v["body"].as_str().unwrap_or("").to_string());
        let mut c = self.sub_bodies.lock();
        if c.len() >= 8 {
            c.remove(0);
        }
        c.push((key, f.clone(), b.clone()));
        Ok((f, b))
    }
    async fn media(&self, id: &str) -> Result<Media> {
        Ok(serde_json::from_value(self.link()?.call("media.get", json!({"id": id})).await?)?)
    }

    pub(crate) async fn share_subs(self: &Arc<Self>, method: &str, v: Value) -> Result<Value> {
        #[derive(Deserialize)]
        struct Id {
            id: String,
            #[serde(default)]
            media: String,
        }
        let ok = || Ok(json!({}));
        match method {
            "subs.local" => {
                #[derive(Deserialize)]
                struct A {
                    hash: String,
                }
                let a: A = crate::arg(v)?;
                Ok(json!(self.locals(&a.hash).into_iter().map(|l| l.meta).collect::<Vec<_>>()))
            }
            "subs.local.remove" => {
                let a: Id = crate::arg(v)?;
                let hash = a.id.trim_start_matches(LOCAL).split('/').next().unwrap_or("").to_string();
                let mut l = self.locals(&hash);
                l.retain(|x| x.meta.id != a.id);
                self.put_locals(&hash, &l)?;
                ok()
            }
            "subs.import" => {
                #[derive(Deserialize)]
                struct A {
                    media: String,
                    path: PathBuf,
                    #[serde(default)]
                    share: bool,
                    #[serde(default)]
                    lang: String,
                    replace: Option<String>,
                }
                let a: A = crate::arg(v)?;
                let m = self.media(&a.media).await?;
                let (format, body, cues) = self.read_sub_file(&a.path).await?;
                let file = a.path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let lang = match (a.lang.as_str(), subs::guess_lang(&cues)) {
                    ("", "") => "und".to_string(),
                    ("", g) => g.to_string(),
                    (l, _) => l.to_string(),
                };
                let meta = SubMeta {
                    lang: lang.clone(),
                    format,
                    origin: "imported".into(),
                    detail: crate::transfer::safe_name(&file),
                    cues: cues.len() as u32,
                    rev: 1,
                    ..Default::default()
                };
                let id = if a.share {
                    let r = self.publish(&m.id, &meta, &body, a.replace).await?;
                    r["id"].as_str().unwrap_or("").to_string()
                } else {
                    let id = format!("{LOCAL}{}/{}", m.hash, &blake3::hash(format!("{lang}{body}").as_bytes()).to_hex()[..16]);
                    let mut l = self.locals(&m.hash);
                    if !l.iter().any(|x| x.meta.id == id) {
                        l.push(Local { meta: SubMeta { id: id.clone(), ..meta }, body });
                        self.put_locals(&m.hash, &l)?;
                    }
                    id
                };
                Ok(json!({"id": id, "lang": lang, "cues": cues.len(), "name": file}))
            }
            "subs.share" => {
                let a: Id = crate::arg(v)?;
                let m = self.media(&a.media).await?;
                let mut l = self.locals(&m.hash);
                let i = l.iter().position(|x| x.meta.id == a.id).ok_or_else(|| anyhow!("That track was removed."))?;
                let r = self.publish(&m.id, &l[i].meta, &l[i].body, None).await?;
                l.remove(i);
                self.put_locals(&m.hash, &l)?;
                Ok(r)
            }
            "subs.time" => {
                #[derive(Deserialize)]
                struct A {
                    id: String,
                    pieces: Option<Vec<Piece>>,
                    shift: Option<f64>,
                    confidence: Option<u32>,
                }
                let a: A = crate::arg(v)?;
                self.set_timing(&a.id, a.pieces, a.shift, a.confidence).await?;
                ok()
            }
            "subs.sync" => {
                let a: Id = crate::arg(v)?;
                let m = self.media(&a.media).await?;
                self.sync_start(m, a.id);
                ok()
            }
            "subs.sync.list" => Ok(json!(self.syncs.lock().values().map(|s| s.view.clone()).collect::<Vec<_>>())),
            "subs.sync.cancel" => {
                let a: Id = crate::arg(v)?;
                if let Some(s) = self.syncs.lock().get(&a.id) {
                    s.cancel.store(true, SeqCst);
                }
                ok()
            }
            "subs.sync.clear" => {
                let a: Id = crate::arg(v)?;
                self.syncs.lock().remove(&a.id);
                self.emit(json!({"t":"subsync"}));
                ok()
            }
            // What a file holds, before deciding anything about it.
            "subs.peek" => {
                #[derive(Deserialize)]
                struct A {
                    path: PathBuf,
                }
                let a: A = crate::arg(v)?;
                let (_, _, cues) = self.read_sub_file(&a.path).await?;
                let from = (cues.len() / 3).min(cues.len().saturating_sub(3));
                let some: Vec<&str> = cues[from..].iter().take(3).map(|c| c.text.as_str()).collect();
                Ok(
                    json!({"lang": subs::guess_lang(&cues), "cues": cues.len(), "sample": some, "end": cues.last().map(|c| c.end), "name": a.path.file_name().unwrap_or_default().to_string_lossy()}),
                )
            }
            _ => bail!("Unknown method {method}."),
        }
    }
    async fn publish(&self, media: &str, m: &SubMeta, body: &str, replace: Option<String>) -> Result<Value> {
        self.link()?
            .call("sub.put", json!({"media": media, "lang": m.lang, "format": m.format, "origin": m.origin, "detail": m.detail, "flagged": 0, "cues": m.cues, "body": body, "pieces": m.pieces, "shift": m.shift, "confidence": m.confidence, "replace": replace}))
            .await
    }
    async fn set_timing(&self, id: &str, pieces: Option<Vec<Piece>>, shift: Option<f64>, sure: Option<u32>) -> Result<()> {
        let Some(x) = id.strip_prefix(LOCAL) else {
            self.link()?.call("sub.time", json!({"id": id, "pieces": pieces, "shift": shift, "confidence": sure})).await?;
            return Ok(());
        };
        let hash = x.split('/').next().unwrap_or("").to_string();
        let mut l = self.locals(&hash);
        let t = l.iter_mut().find(|t| t.meta.id == id).ok_or_else(|| anyhow!("That track was removed."))?;
        if let Some(p) = pieces {
            t.meta.confidence = sure;
            t.meta.pieces = p;
        }
        if let Some(s) = shift.filter(|s| s.abs() <= 3600.0) {
            t.meta.shift = s;
        }
        self.put_locals(&hash, &l)
    }

    fn sync_start(self: &Arc<Self>, m: Media, id: String) {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.syncs.lock();
            if s.get(&id).is_some_and(|s| matches!(s.view["stage"].as_str(), Some("queued" | "listening" | "matching"))) {
                return;
            }
            s.insert(
                id.clone(),
                Sync { cancel: cancel.clone(), view: json!({"id": id, "media": m.id, "stage": "queued", "progress": 0.0}) },
            );
        }
        let e = self.clone();
        let say = move |id: &str, v: Value| {
            let mut job = Value::Null;
            if let Some(s) = e.syncs.lock().get_mut(id) {
                for (k, x) in v.as_object().into_iter().flatten() {
                    s.view[k] = x.clone();
                }
                job = s.view.clone();
            }
            e.emit(json!({"t":"subsync","job":job}));
        };
        let e = self.clone();
        say(&id, json!({}));
        tokio::spawn(async move {
            let r = async {
                let _one = e.sync_slot.acquire().await?;
                let (_, body) = e.sub_body(&id, u32::MAX).await?;
                let r = e.matched(&m, &body, &cancel, |stage, p| say(&id, json!({"stage": stage, "progress": p}))).await?;
                if r.confidence >= timing::SURE {
                    // Already in time: say so and leave the file alone.
                    let fine = r.moved < 0.12;
                    e.set_timing(&id, Some(if fine { vec![] } else { r.pieces.clone() }), Some(0.0), Some(r.confidence)).await?;
                }
                Ok::<_, anyhow::Error>(r)
            }
            .await;
            match r {
                Ok(r) => say(
                    &id,
                    json!({"stage": if r.confidence >= timing::SURE { "done" } else { "unsure" }, "progress": 1.0, "confidence": r.confidence, "moved": r.moved, "pieces": r.pieces}),
                ),
                Err(_) if cancel.load(SeqCst) => {
                    e.syncs.lock().remove(&id);
                    e.emit(json!({"t":"subsync"}));
                }
                Err(x) => {
                    tracing::warn!("subtitle timing for {}: {x:#}", m.name);
                    say(&id, json!({"stage": "failed", "error": x.to_string()}))
                }
            }
        });
    }

    /// Speech in a film is found once and kept; each file's result is kept too, so asking again is instant.
    async fn matched(
        &self,
        m: &Media,
        body: &str,
        cancel: &Arc<AtomicBool>,
        mut say: impl FnMut(&str, f64),
    ) -> Result<timing::Match> {
        let path = self
            .store
            .file(&m.hash)
            .ok_or_else(|| anyhow!("Matching listens to the film, so it needs the whole file on this PC. Download it first, or ask whoever shared it."))?
            .path;
        let dir = self.dirs.cache.join("subs").join(&m.hash);
        std::fs::create_dir_all(&dir)?;
        let known = dir.join(format!("match1-{}.json", &blake3::hash(body.as_bytes()).to_hex()[..16]));
        if let Some(r) = std::fs::read(&known).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            return Ok(r);
        }
        let heard = dir.join("speech1.bin");
        let speech = match std::fs::read(&heard) {
            Ok(b) => b,
            Err(_) => {
                let b = self.hear(&path, m, cancel, |p| say("listening", p)).await?;
                subgen::atomic_write(&heard, &b)?;
                b
            }
        };
        say("matching", 1.0);
        let cues = subs::parse(body);
        let r = tokio::task::spawn_blocking(move || timing::find(&cues, &speech))
            .await?
            .ok_or_else(|| anyhow!("There isn't enough speech in the film, or enough lines in the file, to compare."))?;
        if cancel.load(SeqCst) {
            bail!("Cancelled.");
        }
        subgen::atomic_write(&known, &serde_json::to_vec(&r)?)?;
        Ok(r)
    }
    async fn hear(&self, path: &Path, m: &Media, cancel: &Arc<AtomicBool>, mut say: impl FnMut(f64)) -> Result<Vec<u8>> {
        crate::media::own_content(path)?;
        // In surround sound, dialogue has the center speaker nearly to itself.
        let front = m.info.audio.first().is_some_and(|a| a.channels >= 6);
        let mut c = tools::film(&self.tool("ffmpeg"), path)?;
        c.args(["-v", "error", "-nostdin"])
            .input()
            .args(["-map", "0:a:0", "-vn", "-sn", "-dn"])
            .args(if front { ["-af", "pan=mono|c0=FC"] } else { ["-ac", "1"] })
            .args(["-ar", "16000", "-f", "s16le", "pipe:1"]);
        let mut c = c.spawn(None, tools::Trust::Reader).context("The audio tool couldn't start.")?;
        let out = tokio::io::BufReader::with_capacity(1 << 16, c.stdout.take().unwrap());
        // Nobody reads what it complains about, but it must not wait for a reader either.
        let mut err = c.stderr.take().unwrap();
        tokio::spawn(async move { tokio::io::copy(&mut err, &mut tokio::io::sink()).await });
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (stop, long) = (cancel.clone(), m.info.duration.max(1.0));
        let work = tokio::task::spawn_blocking(move || {
            timing::listen(tokio_util::io::SyncIoBridge::new(out), |t| {
                let _ = tx.send(t / long);
                !stop.load(SeqCst)
            })
        });
        while let Some(p) = rx.recv().await {
            say(p.min(1.0));
        }
        let r = work.await??;
        c.end();
        let _ = c.wait().await;
        match r {
            None => bail!("Cancelled."),
            Some(b) if b.len() < 1000 => bail!("This film has no audio to compare with."),
            Some(b) => Ok(b),
        }
    }
}
