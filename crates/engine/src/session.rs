//! Keeps the local player on the room's authoritative timeline.
use crate::{
    Engine,
    player::{Event, Player},
};
use afterlight_protocol::*;
use afterlight_sync::{Correction, DriftController, expected, halted};
use anyhow::{Result, anyhow, bail};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Session {
    pub room: Option<String>,
    pub playback: Playback,
    pub media: Option<Media>,
    /// Media id handed to the player, and whether it has produced its first frame.
    loaded: Option<String>,
    ready: bool,
    loading_since: Option<Instant>,
    pub detached: bool,
    applied_rev: u64,
    speed: f64,
    ctl: DriftController,
    drift: f64,
    buffering_since: Option<Instant>,
    reported: Option<(Ready, u32)>,
    pub error: Option<String>,
    ended_rev: Option<u64>,
    watched: f64,
    last_tick: Option<Instant>,
    seek_at: Option<Instant>,
}
pub struct Playing {
    pub s: Mutex<Session>,
    pub player: Mutex<Option<Arc<Player>>>,
    pub volume: Mutex<(f64, f64, bool)>,
    pub wid: Mutex<Option<i64>>,
}
impl Default for Playing {
    fn default() -> Self {
        Playing {
            s: Default::default(),
            player: Default::default(),
            volume: Mutex::new((100.0, 1.0, false)),
            wid: Default::default(),
        }
    }
}

impl Engine {
    pub fn playing_hash(&self) -> Option<String> {
        self.play.s.lock().media.as_ref().map(|m| m.hash.clone())
    }

    pub fn player(self: &Arc<Self>) -> Result<Arc<Player>> {
        let mut g = self.play.player.lock();
        if let Some(p) = &*g {
            return Ok(p.clone());
        }
        let s = self.store.settings();
        let wid = if s.detached_window { None } else { *self.play.wid.lock() };
        let shots = self.dirs.pictures.to_string_lossy().to_string();
        let mut o: Vec<(&str, &str)> = self.mpv_options.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect();
        o.push(("screenshot-directory", &shots));
        if wid.is_none() {
            o.push(("title", "Afterlight Cinema"));
        }
        let p = Player::new(&self.dirs.resources, wid, &o)?;
        let e = Arc::downgrade(self);
        p.spawn_events(move |ev| {
            if let Some(e) = e.upgrade() {
                e.player_event(ev);
            }
        });
        *g = Some(p.clone());
        Ok(p)
    }
    fn player_event(self: &Arc<Self>, ev: Event) {
        match ev {
            Event::Restarted => {
                let mut s = self.play.s.lock();
                s.ready = true;
                s.loading_since = None;
                s.seek_at = None;
            }
            Event::Loaded => {
                self.play.s.lock().error = None;
                self.emit(json!({"t":"tracks"}));
            }
            Event::Failed(m) => {
                self.play.s.lock().error =
                    Some(format!("This file can't be played here ({m}). Try downloading it, or ask for a different version."));
                self.tick_player();
            }
            _ => {}
        }
        self.tick.notify_one();
    }

    pub async fn watch_open(self: &Arc<Self>, room: &str) -> Result<Value> {
        let link = self.link()?;
        let r: Room = serde_json::from_value(link.call("room.get", json!({"room": room})).await?)?;
        {
            let mut s = self.play.s.lock();
            if s.room.as_deref() != Some(room) {
                *s = Session { room: Some(room.into()), speed: 1.0, ..Default::default() };
            }
            s.playback = r.playback.clone();
        }
        if link.active.lock().as_deref() != Some(room) {
            link.set_active(Some(room.into()));
        }
        self.tick.notify_one();
        Ok(serde_json::to_value(r)?)
    }
    pub fn watch_close(self: &Arc<Self>) {
        *self.play.s.lock() = Session::default();
        // Frees the decoder, video memory and native window: idle rooms cost nothing.
        if let Some(p) = self.play.player.lock().take() {
            p.quit();
        }
        if let Ok(l) = self.link() {
            l.set_active(None);
        }
        self.emit(json!({"t":"player","media":null}));
    }
    pub fn on_playback(self: &Arc<Self>, room: &str, p: Playback) {
        let mut s = self.play.s.lock();
        if s.room.as_deref() != Some(room) || p.rev < s.playback.rev {
            return;
        }
        s.playback = p;
        drop(s);
        self.tick.notify_one();
    }

    pub async fn run_session(self: Arc<Self>) {
        loop {
            let wait = self.step().await.unwrap_or_else(|e| {
                self.play.s.lock().error = Some(e.to_string());
                Duration::from_secs(2)
            });
            self.tick_player();
            tokio::select! { _ = tokio::time::sleep(wait) => {}, _ = self.tick.notified() => {} }
        }
    }

    async fn step(self: &Arc<Self>) -> Result<Duration> {
        const IDLE: Duration = Duration::from_secs(3600);
        const TICK: Duration = Duration::from_millis(200);
        let (pb, room, loaded, detached) = {
            let s = self.play.s.lock();
            (s.playback.clone(), s.room.clone(), s.loaded.clone(), s.detached)
        };
        let Some(room) = room else { return Ok(IDLE) };
        let link = self.link()?;

        if pb.media != loaded {
            let Some(id) = &pb.media else {
                if let Some(p) = self.play.player.lock().take() {
                    p.quit();
                }
                let mut s = self.play.s.lock();
                s.loaded = None;
                s.media = None;
                s.ready = false;
                s.error = None;
                s.reported = None;
                drop(s);
                self.emit(json!({"t":"player","media":null}));
                return Ok(IDLE);
            };
            let m: Media = serde_json::from_value(link.call("media.get", json!({"id": id})).await?)?;
            {
                let mut s = self.play.s.lock();
                s.loaded = Some(id.clone());
                s.media = Some(m.clone());
                s.ready = false;
                s.error = None;
                s.applied_rev = 0;
                s.detached = false;
                s.reported = None;
                s.loading_since = Some(Instant::now());
                s.ended_rev = None;
                s.watched = 0.0;
            }
            let start = expected(&pb, link.server_now());
            let src = match self.open_media(&m).await {
                Ok(s) => s,
                Err(e) => {
                    self.play.s.lock().loaded = Some(id.clone());
                    bail!("{e}");
                }
            };
            let p = self.player()?;
            p.set("pause", "yes")?;
            // A file on this disk needs little read-ahead; a stream benefits from a deep buffer.
            let (ahead, behind) = if src.starts_with("http://") { ("150MiB", "50MiB") } else { ("48MiB", "16MiB") };
            p.set("demuxer-max-bytes", ahead)?;
            p.set("demuxer-max-back-bytes", behind)?;
            p.set("start", format!("{start:.3}"))?;
            p.cmd(&["loadfile", &src, "replace"])?;
            self.apply_volume();
            self.emit(json!({"t":"player.media","media":m}));
            return Ok(TICK);
        }
        if loaded.is_none() {
            return Ok(IDLE);
        }
        let Some(p) = self.play.player.lock().clone() else { return Ok(IDLE) };
        let now = link.server_now();
        let want = expected(&pb, now);
        let pos = p.num("time-pos").unwrap_or(0.0);
        let stalled = p.flag("paused-for-cache");
        let eof = p.flag("eof-reached");
        let dur = p.num("duration").unwrap_or(0.0);

        let (mut next, mut state) = (TICK, Ready::Ready);
        {
            let mut s = self.play.s.lock();
            s.drift = pos - want;
            let dt = s.last_tick.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64().min(1.0));
            if !s.ready || stalled || s.error.is_some() {
                let since = *s.buffering_since.get_or_insert_with(Instant::now);
                // Ignore blips shorter than a second; smart pause should not flicker.
                state = if s.error.is_some() {
                    Ready::Missing
                } else if since.elapsed() > Duration::from_secs(1) {
                    Ready::Buffering
                } else {
                    s.reported.map_or(Ready::Buffering, |r| r.0)
                };
            } else {
                s.buffering_since = None;
            }
            if s.ready && s.error.is_none() && !detached {
                let fresh = s.applied_rev != pb.rev;
                let seeking = s.seek_at.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
                if halted(&pb) || now < pb.at as f64 {
                    if !p.flag("pause") {
                        p.set("pause", "yes")?;
                    }
                    // Line up on the exact frame before the scheduled start.
                    if (pos - want).abs() > 0.06 && !seeking && (fresh || !eof) {
                        p.cmd(&["seek", &format!("{want:.3}"), "absolute+exact"])?;
                        s.seek_at = Some(Instant::now());
                    }
                    s.applied_rev = pb.rev;
                    if s.speed != pb.speed {
                        p.set("speed", pb.speed)?;
                        s.speed = pb.speed;
                    }
                    if !halted(&pb) {
                        next = Duration::from_millis(((pb.at as f64 - now).max(1.0) as u64).min(200));
                    }
                } else if eof && want >= dur - 0.5 {
                    if s.ended_rev != Some(pb.rev) {
                        s.ended_rev = Some(pb.rev);
                        let (l, r, rev) = (link.clone(), room.clone(), pb.rev);
                        tokio::spawn(async move {
                            let _ = l.call("play", json!({"room": r, "action": "ended", "expect_rev": rev})).await;
                        });
                    }
                } else {
                    s.applied_rev = pb.rev;
                    if p.flag("pause") {
                        p.set("pause", "no")?;
                        next = Duration::from_millis(80);
                    }
                    if !stalled && !seeking {
                        let speed = match s.ctl.step(pos, want, pb.speed) {
                            Correction::Hold => pb.speed,
                            Correction::Speed(x) => x,
                            Correction::Seek(t) => {
                                let t = if dur > 0.0 { t.min(dur - 0.1) } else { t };
                                p.cmd(&["seek", &format!("{t:.3}"), "absolute+exact"])?;
                                s.seek_at = Some(Instant::now());
                                pb.speed
                            }
                        };
                        if (speed - s.speed).abs() > 0.002 {
                            p.set("speed", format!("{speed:.4}"))?;
                            s.speed = speed;
                        }
                    }
                }
            }
            if s.ready && !p.flag("pause") && !stalled {
                s.watched += dt;
            }
            if s.watched >= 30.0 {
                let (sec, id) = (std::mem::take(&mut s.watched), s.loaded.clone());
                let l = link.clone();
                tokio::spawn(async move {
                    let _ = l
                        .call(
                            "history.add",
                            json!({"media": id, "seconds": sec, "position": pos, "completed": dur > 0.0 && pos / dur > 0.9}),
                        )
                        .await;
                });
            }
            let prog =
                (s.media.as_ref().and_then(|m| self.transfers.map.lock().get(&m.hash).map(|t| t.progress())).unwrap_or(1.0)
                    * 100.0) as u32;
            if s.reported != Some((state, prog)) && (s.reported.map(|r| r.0) != Some(state) || prog.is_multiple_of(5)) {
                s.reported = Some((state, prog));
                link.send(json!({"t":"ready","room":room,"state":state,"progress":prog as f64 / 100.0}));
            }
        }
        if halted(&pb) && state == Ready::Ready && !detached {
            next = Duration::from_secs(1);
        }
        Ok(next)
    }

    /// Pushes a compact snapshot to the interface.
    fn tick_player(&self) {
        let Some(p) = self.play.player.lock().clone() else { return };
        let s = self.play.s.lock();
        if s.loaded.is_none() {
            return;
        }
        let v = self.play.volume.lock();
        self.emit(json!({"t":"player","media":s.loaded,"position":p.num("time-pos"),"duration":p.num("duration"),"paused":p.flag("pause"),"ready":s.ready,"buffering":!s.ready || p.flag("paused-for-cache"),
            "cached":p.num("demuxer-cache-time"),"drift":s.drift,"detached":s.detached,"error":s.error,"volume":v.0,"muted":v.2,"speed":s.playback.speed,"hwdec":p.get("hwdec-current"),
            "stream": s.media.as_ref().and_then(|m| self.transfers.map.lock().get(&m.hash).map(|t| t.progress())), "at": now_ms()}));
    }
    pub fn apply_volume(&self) {
        if let Some(p) = &*self.play.player.lock() {
            let v = self.play.volume.lock();
            let _ = p.set("volume", format!("{:.1}", v.0 * v.1));
            let _ = p.set("mute", if v.2 { "yes" } else { "no" });
        }
    }

    /// Everyone's transport controls go through the host; a detached viewer only moves themselves.
    pub async fn control(self: &Arc<Self>, action: &str, v: Value) -> Result<Value> {
        let (room, detached, rev) = {
            let s = self.play.s.lock();
            (s.room.clone(), s.detached, s.playback.rev)
        };
        let room = room.ok_or_else(|| anyhow!("Open a room first."))?;
        if detached && matches!(action, "play" | "pause" | "seek") {
            let p = self.player()?;
            match action {
                "play" => p.set("pause", "no")?,
                "pause" => p.set("pause", "yes")?,
                _ => p.cmd(&["seek", &v["position"].as_f64().unwrap_or(0.0).to_string(), "absolute+exact"])?,
            }
            self.tick.notify_one();
            return Ok(json!({}));
        }
        let mut q = json!({"room": room, "action": action});
        for (k, x) in v.as_object().into_iter().flatten() {
            q[k] = x.clone();
        }
        if action == "next" {
            q["expect_rev"] = json!(rev);
        }
        if action == "pause" {
            q["position"] = json!(self.play.player.lock().as_ref().and_then(|p| p.num("time-pos")));
        }
        let pb: Playback = serde_json::from_value(self.link()?.call("play", q).await?)?;
        self.on_playback(&room, pb);
        Ok(json!({}))
    }

    /// Personal player settings. Nothing here is shared with the room.
    pub async fn player_set(self: &Arc<Self>, k: &str, v: &Value) -> Result<Value> {
        let text = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
            v => v.to_string(),
        };
        match k {
            "volume" => {
                self.play.volume.lock().0 = v.as_f64().unwrap_or(100.0).clamp(0.0, 130.0);
                self.apply_volume();
            }
            "duck" => {
                self.play.volume.lock().1 = v.as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
                self.apply_volume();
                return Ok(json!({}));
            }
            "mute" => {
                self.play.volume.lock().2 = v.as_bool().unwrap_or(false);
                self.apply_volume();
            }
            "detached" => {
                let mut s = self.play.s.lock();
                s.detached = v.as_bool().unwrap_or(false);
                s.applied_rev = 0;
            }
            "night" => {
                self.player()?.set(
                    "af",
                    if v.as_bool().unwrap_or(false) {
                        "lavfi=[acompressor=threshold=0.08:ratio=6:attack=15:release=300:makeup=3]"
                    } else {
                        ""
                    },
                )?;
            }
            "normalize" => {
                self.player()?.set("af", if v.as_bool().unwrap_or(false) { "lavfi=[loudnorm=I=-18:TP=-2:LRA=9]" } else { "" })?;
            }
            "frame" => {
                {
                    let mut s = self.play.s.lock();
                    if !halted(&s.playback) && !s.detached {
                        bail!("Pause first to step through frames.");
                    }
                    s.detached = true;
                }
                self.player()?.cmd(&[if v.as_i64().unwrap_or(1) < 0 { "frame-back-step" } else { "frame-step" }])?;
            }
            "screenshot" => {
                std::fs::create_dir_all(&self.dirs.pictures)?;
                self.player()?.cmd(&["screenshot", if v == "video" { "video" } else { "subtitles" }])?;
                return Ok(json!({"dir": self.dirs.pictures}));
            }
            // An allow-list: the interface can never reach arbitrary mpv properties or commands.
            "aid"
            | "sid"
            | "secondary-sid"
            | "audio-delay"
            | "sub-delay"
            | "sub-pos"
            | "sub-visibility"
            | "video-aspect-override"
            | "panscan"
            | "video-zoom"
            | "video-margin-ratio-right"
            | "sub-font"
            | "sub-font-size"
            | "sub-color"
            | "sub-border-size"
            | "sub-outline-size"
            | "sub-border-color"
            | "sub-back-color"
            | "sub-border-style"
            | "sub-line-spacing"
            | "sub-ass-override"
            | "sub-scale"
            | "sub-bold" => {
                self.player()?.set(k, text)?;
            }
            _ => bail!("Unknown player setting."),
        }
        self.tick_player();
        Ok(json!({}))
    }
    pub fn tracks(self: &Arc<Self>) -> Value {
        let Some(p) = self.play.player.lock().clone() else { return json!({"tracks":[],"chapters":[]}) };
        let n = p.num("track-list/count").unwrap_or(0.0) as usize;
        let g = |i: usize, k: &str| p.get(&format!("track-list/{i}/{k}"));
        let tracks: Vec<Value> = (0..n).map(|i| json!({"id": g(i, "id").and_then(|x| x.parse::<i64>().ok()), "type": g(i, "type"), "lang": g(i, "lang").map(|l| crate::media::normalize_lang(&l)), "title": g(i, "title"), "codec": g(i, "codec"), "channels": g(i, "demux-channel-count"), "selected": g(i, "selected").as_deref() == Some("yes"), "external": g(i, "external").as_deref() == Some("yes")})).collect();
        let c = p.num("chapter-list/count").unwrap_or(0.0) as usize;
        let ch: Vec<Value> = (0..c)
            .map(
                |i| json!({"title": p.get(&format!("chapter-list/{i}/title")), "time": p.num(&format!("chapter-list/{i}/time"))}),
            )
            .collect();
        let line = json!({"text": p.get("sub-text"), "delay": p.num("sub-delay"), "at": p.num("time-pos")});
        json!({"tracks": tracks, "chapters": ch, "line": line})
    }
}
