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
    reported: Option<Ready>,
    pub error: Option<String>,
    ended_rev: Option<u64>,
    /// How this person gets the film, once they (or a default) decided.
    how: Option<How>,
    pick: Option<How>,
    /// The player has been given something to play.
    opened: bool,
    /// The request to keep a copy went out.
    sent: bool,
    /// Enough is buffered to start without stopping again at once.
    primed: bool,
    /// Times the film stopped for want of data, lately.
    stalls: Vec<Instant>,
    /// The original can't keep up, so an automatic choice takes something smaller for the rest of this film.
    small: bool,
    stage: &'static str,
    note: Option<String>,
    /// How much later this person's own copy runs than the room's film.
    pub shift: f64,
    rules: Rules,
    boss: bool,
    pub solo: bool,
    check: Value,
    told: String,
    told_at: Option<Instant>,
    watched: f64,
    last_tick: Option<Instant>,
    seek_at: Option<Instant>,
}
impl Session {
    /// Has the player open the film again at the room's place, from wherever is best now.
    fn reopen(&mut self) {
        (self.opened, self.primed, self.ready, self.error) = (false, false, false, None);
        self.stalls.clear();
    }
    /// Whether the player depends on the connection right now.
    pub fn how_is_remote(&self) -> bool {
        self.opened && !halted(&self.playback) && matches!(self.how, Some(How::Stream | How::Progressive))
    }
}
pub struct Playing {
    pub s: Mutex<Session>,
    pub player: Mutex<Option<Arc<Player>>>,
    pub volume: Mutex<(f64, f64, bool)>,
    pub wid: Mutex<Option<i64>>,
    /// The lower-quality version being watched, if that's what is playing.
    pub low: Mutex<Option<Arc<crate::quality::Low>>>,
    last: Mutex<Value>,
}
impl Default for Playing {
    fn default() -> Self {
        Playing {
            s: Default::default(),
            player: Default::default(),
            volume: Mutex::new((100.0, 1.0, false)),
            wid: Default::default(),
            low: Default::default(),
            last: Default::default(),
        }
    }
}

pub(crate) fn asked_note(state: &str) -> Option<String> {
    Some(
        match state {
            "asked" => "Waiting for the host to allow this download.",
            "denied" => "The host didn't allow this download.",
            "paused" => "The host paused this download.",
            _ => return None,
        }
        .into(),
    )
}
/// Compares a measured connection with the film's own data rate. Films vary around their average, so a
/// connection that only just matches it will stop now and then.
/// Returns the way to suggest, how good the connection is for this film, and why, in words.
pub fn advise(
    rate: f64,
    speed: Option<f64>,
    own: bool,
    stream: bool,
    progressive: bool,
    download: bool,
) -> (Option<How>, &'static str, String) {
    let pick = |l: &[(bool, How)]| l.iter().find(|x| x.0).map(|x| x.1);
    let ratio = speed.map(|s| s / rate.max(1.0));
    let level = match ratio {
        None => "",
        Some(r) if r >= 3.0 => "excellent",
        Some(r) if r >= 1.5 => "good",
        Some(r) if r >= 1.0 => "limited",
        _ => "insufficient",
    };
    if own {
        return (Some(How::Local), level, "You already have this movie. Watch your own file without downloading.".into());
    }
    let (s, p, d) = ((stream, How::Stream), (progressive, How::Progressive), (download, How::Download));
    let (best, text) = match level {
        "excellent" => (pick(&[s, p, d]), "Your connection can comfortably stream this movie at original quality."),
        "good" => (pick(&[s, p, d]), "Your connection is fast enough for this movie at original quality."),
        "limited" => (
            pick(&[d, p, s]),
            "Your connection only just keeps up with this movie, so it may stop to buffer. Downloading before watching is recommended.",
        ),
        "insufficient" => {
            (pick(&[d, p, s]), "Your connection is slower than this movie needs. Downloading before watching is recommended.")
        }
        _ => (None, ""),
    };
    (best, level, text.into())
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
                self.play.s.lock().error = Some(format!("This can't be played this way ({m}). Choose another way to watch."));
                self.tick_player();
            }
            _ => {}
        }
        self.tick.notify_one();
    }

    pub async fn watch_open(self: &Arc<Self>, room: &str) -> Result<Value> {
        self.watch_look(room, false).await
    }
    /// Asks the host again about the room that is open. One closed meanwhile stays closed.
    pub async fn watch_again(self: &Arc<Self>, room: &str) -> Result<Value> {
        self.watch_look(room, true).await
    }
    async fn watch_look(self: &Arc<Self>, room: &str, again: bool) -> Result<Value> {
        let link = self.link()?;
        let r: Room = serde_json::from_value(link.call("room.get", json!({"room": room})).await?)?;
        let solo = {
            let mut s = self.play.s.lock();
            let solo = s.solo;
            if s.room.as_deref() != Some(room) {
                if again {
                    return Ok(Value::Null);
                }
                *s = Session { room: Some(room.into()), speed: 1.0, ..Default::default() };
            }
            if r.playback.rev >= s.playback.rev {
                s.playback = r.playback.clone();
            }
            s.boss = r.my_role >= r.perms.manage;
            // Someone waiting for a way that was just turned on, or stuck on one that was turned off.
            if s.rules != r.rules && !s.opened {
                s.sent = false;
            }
            s.rules = r.rules.clone();
            // After a dropped connection the host has forgotten how we were getting on.
            s.reported = None;
            s.told.clear();
            solo
        };
        if solo {
            self.close_player();
        }
        if link.active.lock().as_deref() != Some(room) {
            link.set_active(Some(room.into()));
        }
        self.tick.notify_one();
        Ok(serde_json::to_value(r)?)
    }
    fn close_player(&self) {
        // Frees the decoder, video memory and native window: idle rooms cost nothing.
        let p = self.play.player.lock().take();
        *self.play.low.lock() = None;
        if let Some(p) = p {
            p.quit();
            self.emit(json!({"t":"player","media":null}));
        }
    }
    pub fn watch_close(self: &Arc<Self>) {
        self.save_place();
        *self.play.s.lock() = Session::default();
        self.close_player();
        self.idle_streams(None);
        if let Ok(l) = self.link() {
            l.set_active(None);
        }
        self.emit(json!({"t":"player","media":null}));
        self.emit(json!({"t":"watch","media":null}));
    }

    /// Plays something from this PC's own library. Nobody else is involved, not even the host.
    pub fn watch_solo(self: &Arc<Self>, hash: &str) -> Result<Value> {
        let row =
            self.store.shelf().into_iter().find(|x| x.hash == hash).ok_or_else(|| anyhow!("That film isn't in your library."))?;
        if self.store.file(hash).is_none() {
            bail!("The file was moved or changed since it was downloaded.");
        }
        let m: Media = serde_json::from_str(&row.media)?;
        self.watch_close();
        let from = if row.completed && row.position > m.info.duration * 0.9 { 0.0 } else { row.position };
        *self.play.s.lock() = Session {
            room: Some("solo".into()),
            solo: true,
            speed: 1.0,
            playback: Playback { media: Some(m.id.clone()), position: from, at: now_ms(), rev: 1, ..Default::default() },
            ..Default::default()
        };
        self.play.s.lock().playback.paused = false;
        self.tick.notify_one();
        Ok(json!({"media": m}))
    }
    fn save_place(&self) {
        let pos = self.play.player.lock().as_ref().and_then(|p| p.num("time-pos"));
        let s = self.play.s.lock();
        if let (Some(m), Some(pos), true) = (&s.media, pos, s.ready) {
            let done = m.info.duration > 0.0 && (pos - s.shift) / m.info.duration > 0.9;
            let _ = self.store.shelf_watched(&m.hash, pos - s.shift, if s.solo { s.watched } else { 0.0 }, done);
        }
    }
    /// Tells the host about watching done while it was away.
    pub async fn flush_history(self: &Arc<Self>) {
        let Ok(l) = self.link() else { return };
        let fp = l.fp();
        for x in self.store.shelf().into_iter().filter(|x| x.host == fp && x.pending >= 5.0) {
            let Ok(m) = serde_json::from_str::<Media>(&x.media) else { continue };
            let mut left = x.pending;
            while left >= 1.0 {
                let n = left.min(120.0);
                let v = json!({"media": m.id, "seconds": n, "position": x.position, "completed": x.completed, "solo": true, "at": x.last});
                if l.call("history.add", v).await.is_err() {
                    break;
                }
                let _ = self.store.shelf_told(&x.hash, n);
                left -= n;
            }
        }
    }

    /// Chooses, or changes, how this person watches. The room and its clock are untouched.
    pub async fn watch_how(self: &Arc<Self>, how: How, remember: bool) -> Result<Value> {
        let m = self.play.s.lock().media.clone().ok_or_else(|| anyhow!("There is nothing to watch yet."))?;
        if how == How::Local && self.store.linked(&m.hash).is_none() && self.store.file(&m.hash).is_none() {
            bail!("Choose your file first.");
        }
        if let Some(w) = self.barred(how, &m) {
            bail!("{w}");
        }
        if remember {
            let mut s = self.store.settings();
            s.watch_how = serde_json::to_value(how)?.as_str().unwrap_or("").into();
            self.store.save_settings(&s)?;
            self.emit(json!({"t":"settings"}));
        }
        let (was, opened) = {
            let mut s = self.play.s.lock();
            let was = (s.how, s.opened && s.error.is_none());
            s.pick = Some(how);
            s.note = None;
            was
        };
        // Between these two the player reads from the same place, so nothing has to stop.
        if opened && matches!(was, Some(How::Stream | How::Progressive)) && matches!(how, How::Stream | How::Progressive) {
            if how == How::Progressive {
                let st = self.keep(&m.id, how).await?;
                self.play.s.lock().note = asked_note(st);
            }
            self.play.s.lock().how = Some(how);
        } else {
            let mut s = self.play.s.lock();
            (s.opened, s.sent, s.primed, s.ready) = (false, false, false, false);
            s.error = None;
        }
        self.tick.notify_one();
        Ok(json!({}))
    }
    /// Why a way isn't open here, if it isn't.
    fn barred(&self, how: How, m: &Media) -> Option<String> {
        let s = self.play.s.lock();
        let (r, boss) = (&s.rules, s.boss || self.link().is_ok_and(|l| l.me() == m.uploader));
        let (fits, why) = crate::check::playable(&m.name);
        let no = |t: &str| Some(t.to_string());
        match how {
            How::Stream if !r.stream && !boss => no("The host turned streaming off in this room."),
            How::Progressive | How::Download if !r.download && !boss => no("The host turned downloads off in this room."),
            How::Progressive if !r.progressive && !boss => no("The host turned this off in this room."),
            How::Local if !r.local && !boss => no("The host turned this off in this room."),
            How::Stream | How::Progressive if !fits => Some(format!("{why} Download it first instead.")),
            _ => None,
        }
    }
    /// Everything the "Choose how to watch" screen shows. Only measured or known values.
    pub async fn watch_options(self: &Arc<Self>) -> Result<Value> {
        let m = self.play.s.lock().media.clone().ok_or_else(|| anyhow!("There is nothing to watch yet."))?;
        let boss = self.play.s.lock().boss;
        let link = self.link()?;
        let (me, room) = (link.me(), m.room.clone());
        // Taken fresh: who is online changes while people decide.
        let m: Media = serde_json::from_value(link.call("media.get", json!({"id": m.id})).await?)?;
        let asked = link.call("dl.asks", json!({"room": room})).await.unwrap_or(Value::Null);
        let asked = asked.as_array().into_iter().flatten().find(|a| a["user"] == me.as_str() && a["media"] == m.id.as_str());
        let rules = self.play.s.lock().rules.clone();
        let free_to = boss || m.uploader == me || !rules.approve;
        let approval = match asked.and_then(|a| a["state"].as_str()) {
            Some("done" | "granted") => "granted",
            Some(x) if !free_to => x,
            _ if free_to => "none",
            _ => "needed",
        };
        let online = m.online_sources.iter().any(|u| *u != me);
        let barred = |h| self.barred(h, &m);
        if online {
            let (st, dl) = (barred(How::Stream).is_none(), barred(How::Download).is_none() && approval != "needed");
            if st || dl {
                self.probe(&m, !st);
            }
        }
        let p = self.transfers.probes.lock().get(&m.hash).cloned().unwrap_or_default();
        let have = self.transfers.map.lock().get(&m.hash).map_or(0, |t| (t.progress() * m.size as f64) as u64);
        let speed = p.speed.filter(|s| *s > 0.0);
        let (eng, m2) = (self.clone(), m.clone());
        let found = if self.store.linked(&m.hash).is_some() {
            vec![]
        } else {
            tokio::task::spawn_blocking(move || eng.look_for(&m2)).await.unwrap_or_default()
        };
        let dir = self.download_dir();
        let free = crate::transfer::free_space(&dir);
        let room_for = free.is_none_or(|f| f > (m.size - have) + 512 * 1024 * 1024);
        let one = |h: How| {
            let mut why = barred(h);
            if why.is_none() && h != How::Local && !online && have < m.size {
                why = Some("Nobody who has this film is online right now.".into());
            }
            if why.is_none() && matches!(h, How::Download | How::Progressive) && !room_for {
                why = Some("There isn't enough free space on your PC.".into());
            }
            if why.is_none() && matches!(h, How::Download | How::Progressive) && approval == "denied" {
                why = Some("The host didn't allow this download.".into());
            }
            json!({"ok": why.is_none(), "why": why})
        };
        let ways = json!({"stream": one(How::Stream), "download": one(How::Download), "progressive": one(How::Progressive), "local": one(How::Local)});
        let ok = |k: &str| ways[k]["ok"] == true;
        let rate = m.size as f64 / m.info.duration.max(1.0);
        let own = self.store.linked(&m.hash).is_some() || found.iter().any(|f| f["exact"] == true);
        let (best, level, text) = advise(rate, speed, own && ok("local"), ok("stream"), ok("progressive"), ok("download"));
        let s = self.play.s.lock();
        Ok(
            json!({"media": m, "ways": ways, "rate": rate, "speed": speed, "measuring": online && p.speed.is_none(), "speed_note": p.note, "direct": p.direct,
            "eta": speed.map(|s| (m.size - have) as f64 / s), "have": have, "free": free, "dir": dir, "approval": approval, "found": found, "best": best, "level": level, "advice": text, "current": s.how, "online": online}),
        )
    }
    /// Checks a file this person says is the same film, then watches it if it is.
    pub fn watch_local(self: &Arc<Self>, path: std::path::PathBuf) -> Result<Value> {
        let m = self.play.s.lock().media.clone().ok_or_else(|| anyhow!("There is nothing to watch yet."))?;
        if let Some(w) = self.barred(How::Local, &m) {
            bail!("{w}");
        }
        if self.play.s.lock().check["busy"] == true {
            bail!("Still checking the last file you chose.");
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let say = {
            let (e, id, name) = (self.clone(), m.id.clone(), name);
            move |v: Value| {
                let mut s = e.play.s.lock();
                if s.media.as_ref().is_some_and(|m| m.id == id) {
                    s.check = v;
                    s.check["name"] = json!(name);
                }
                drop(s);
                e.tick_watch();
                e.tick.notify_one();
            }
        };
        say(json!({"busy": true, "stage": "comparing", "progress": 0.0}));
        let e = self.clone();
        tokio::spawn(async move {
            let r = e.check_local(&m, &path, |stage, p| say(json!({"busy": true, "stage": stage, "progress": p}))).await;
            match r {
                Ok(crate::check::Verdict::Same(shift)) => {
                    let exact = e.store.linked(&m.hash).is_some_and(|x| x.2);
                    say(json!({"busy": false, "stage": "same", "exact": exact, "shift": shift}));
                    // Only if they are still on this film.
                    if e.play.s.lock().media.as_ref().is_some_and(|x| x.id == m.id) {
                        let _ = e.watch_how(How::Local, false).await;
                    }
                }
                Ok(crate::check::Verdict::Different(why)) => say(json!({"busy": false, "stage": "different", "note": why})),
                Err(x) => say(json!({"busy": false, "stage": "failed", "note": x.to_string()})),
            }
        });
        Ok(json!({}))
    }

    /// Decides what the player should open now, or what this person is still waiting for.
    async fn prepare(self: &Arc<Self>, m: &Media) -> Result<Option<(String, How, f64)>> {
        let (pick, sent, solo) = {
            let s = self.play.s.lock();
            (s.pick, s.sent, s.solo)
        };
        let wait = |stage: &'static str, note: Option<String>, how: Option<How>| {
            let mut s = self.play.s.lock();
            (s.stage, s.note, s.how) = (stage, note, how);
            Ok(None)
        };
        let own = self.store.linked(&m.hash).filter(|_| self.barred(How::Local, m).is_none());
        if let Some((p, shift, _)) = own.clone().filter(|_| pick == Some(How::Local)) {
            return Ok(Some((p.to_string_lossy().into(), How::Local, shift)));
        }
        if let Some(f) = self.store.file(&m.hash) {
            let how = match f.origin.as_str() {
                "cache" => How::Stream,
                "download" => pick.filter(|p| *p != How::Stream).unwrap_or(How::Download),
                _ => How::Local,
            };
            if pick.is_some_and(|p| matches!(p, How::Download | How::Progressive)) && f.origin == "cache" && !sent {
                self.play.s.lock().sent = true;
                self.keep(&m.id, How::Download).await?;
                if let Some(f) = self.store.file(&m.hash) {
                    return Ok(Some((f.path.to_string_lossy().into(), How::Download, 0.0)));
                }
            }
            return Ok(Some((f.path.to_string_lossy().into(), how, 0.0)));
        }
        if solo {
            bail!("The file was moved or changed since it was downloaded.");
        }
        if let Some((p, shift, _)) = own.filter(|_| pick.is_none()) {
            return Ok(Some((p.to_string_lossy().into(), How::Local, shift)));
        }
        let usual = || {
            let w: How = serde_json::from_value(json!(self.store.settings().watch_how)).ok()?;
            (w != How::Local && self.barred(w, m).is_none()).then_some(w)
        };
        let Some(how) = pick.filter(|p| *p != How::Local).or_else(usual) else { return wait("choosing", None, None) };
        if let Some(w) = self.barred(how, m) {
            self.play.s.lock().pick = None;
            return wait("choosing", Some(w), None);
        }
        let mut note = None;
        if how != How::Stream && !sent {
            self.play.s.lock().sent = true;
            match self.keep(&m.id, how).await {
                Ok(st) => note = asked_note(st),
                Err(e) => {
                    self.play.s.lock().pick = None;
                    return wait("choosing", Some(e.to_string()), None);
                }
            }
        }
        let t = self.transfers.map.lock().get(&m.hash).cloned();
        match how {
            How::Download => {
                let Some(t) = t else {
                    // Streamed to the end while the question was open, refused, or cancelled in Downloads.
                    if self.transfers.asked.lock().contains_key(&m.hash) {
                        return wait("asking", note.or_else(|| asked_note("asked")), Some(how));
                    }
                    let mut s = self.play.s.lock();
                    (s.pick, s.sent) = (None, false);
                    drop(s);
                    return wait("choosing", note, None);
                };
                let v = t.view();
                let hold = v["hold"].as_str().unwrap_or("");
                use crate::transfer::Status as S;
                let stage = match t.status() {
                    S::Failed => "failed",
                    S::Verifying => "verifying",
                    _ if hold == "asked" => "asking",
                    _ if hold == "full" => "waiting",
                    S::Waiting if v["done"] == 0 => "connecting",
                    _ => "downloading",
                };
                wait(stage, v["error"].as_str().map(String::from), Some(how))
            }
            _ => {
                if how == How::Stream && !t.as_ref().is_some_and(|t| *t.kind.lock() == crate::transfer::Kind::Download) {
                    *self.play.low.lock() = None;
                    if let Some(l) = self.lower(m).await {
                        *self.play.low.lock() = Some(l);
                        let url = format!(
                            "http://127.0.0.1:{}/q/{}/{}/film.m3u8",
                            self.loopback_port.load(std::sync::atomic::Ordering::SeqCst),
                            self.secret,
                            m.hash
                        );
                        self.idle_streams(None);
                        return Ok(Some((url, how, crate::quality::BASE)));
                    }
                }
                // While the host thinks about it, the film can already be streamed.
                let kept = t.as_ref().is_some_and(|t| *t.kind.lock() == crate::transfer::Kind::Download);
                if how == How::Progressive && !kept && self.barred(How::Stream, m).is_some() {
                    let on = self.transfers.asked.lock().contains_key(&m.hash);
                    return wait(if on { "asking" } else { "failed" }, note.or_else(|| asked_note("denied")), Some(how));
                }
                if !kept
                    || t.is_some_and(|t| matches!(t.status(), crate::transfer::Status::Paused | crate::transfer::Status::Failed))
                {
                    let k = if kept { crate::transfer::Kind::Download } else { crate::transfer::Kind::Stream };
                    self.transfer_start(&m.id, k).await?;
                }
                let mut s = self.play.s.lock();
                if note.is_some() {
                    s.note = note;
                }
                Ok(Some((self.loopback(&m.hash), how, 0.0)))
            }
        }
    }
    /// How much of the player's length isn't the film's. A smaller version starts later on the clock, not in length.
    fn late(&self, shift: f64) -> f64 {
        if self.play.low.lock().is_some() { 0.0 } else { shift }
    }
    /// The lower-quality version to stream instead of the original, when that is wanted and to be had.
    async fn lower(self: &Arc<Self>, m: &Media) -> Option<Arc<crate::quality::Low>> {
        let want = self.store.settings().quality;
        if want == "original" {
            return None;
        }
        let pick: Option<u32> = want.parse().ok();
        let known = || self.transfers.probes.lock().get(&m.hash).and_then(|p| p.speed);
        if pick.is_none() && known().is_none() {
            self.probe(m, false);
            for _ in 0..35 {
                if known().is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let small = self.play.s.lock().small;
        // This person's own limit counts as well as the line.
        let cap = match self.store.settings().down_limit_kbps {
            0 => f64::MAX,
            k => f64::from(k) * 125.0,
        };
        let speed = match known().unwrap_or(0.0) {
            0.0 if cap < f64::MAX => cap,
            x => x.min(cap),
        };
        // Films vary around their average, so the original needs some room above it.
        let enough = speed == 0.0 || speed > m.size as f64 / m.info.duration.max(1.0) * 1.4;
        if pick.is_none() && enough && !small {
            return None;
        }
        let (rungs, gpu) = self.quality_offer(m).await;
        // Asked for more than the smaller versions have: that is the original.
        if rungs.is_empty() || pick.is_some_and(|p| rungs.iter().all(|r| r.height < p)) {
            return None;
        }
        let rate = m.size as f64 / m.info.duration.max(1.0);
        let judge = crate::quality::Judge::starting_at(if small { speed.min(rate * 0.8) } else { speed });
        Some(Arc::new(crate::quality::Low { media: m.clone(), rungs, pick: Mutex::new(pick), judge: Mutex::new(judge), gpu }))
    }
    /// Changes the quality of streams, now and from here on. `auto`, `original` or a height.
    pub fn watch_quality(self: &Arc<Self>, q: &str) -> Result<Value> {
        if q != "auto" && q != "original" && !q.parse::<u32>().is_ok_and(|h| (100..=4320).contains(&h)) {
            bail!("That quality isn't available.");
        }
        let mut st = self.store.settings();
        st.quality = q.into();
        self.store.save_settings(&st)?;
        self.emit(json!({"t":"settings"}));
        let low = self.play.low.lock().clone();
        let mut s = self.play.s.lock();
        let streaming = s.opened && s.how == Some(How::Stream);
        match (&low, q.parse::<u32>().ok()) {
            // Another size of the same thing: the next pieces simply have it.
            (Some(l), pick) if q != "original" && pick.is_none_or(|p| l.rungs.iter().any(|r| r.height >= p)) => {
                *l.pick.lock() = pick
            }
            _ if streaming && (low.is_some() || q != "auto") => {
                s.small = false;
                s.reopen();
            }
            _ => {}
        }
        drop(s);
        self.tick.notify_one();
        Ok(json!({}))
    }
    /// What can be chosen for the current film.
    pub async fn watch_qualities(self: &Arc<Self>) -> Result<Value> {
        let m = self.play.s.lock().media.clone().ok_or_else(|| anyhow!("There is nothing to watch yet."))?;
        // A film that is all here already gains nothing from being sent again, smaller.
        let mine = self.store.file(&m.hash).is_some() || self.link().is_ok_and(|l| l.me() == m.uploader);
        let (rungs, gpu) = if mine { (vec![], false) } else { self.quality_offer(&m).await };
        let own = (m.size as f64 * 8.0 / m.info.duration.max(1.0) / 1000.0).round();
        let mut v = json!({"rungs": rungs, "gpu": gpu, "original": {"height": crate::quality::named_height(&m.info), "kbps": own}, "want": self.store.settings().quality, "now": null, "whole": mine});
        if let Some(l) = self.low(&m.hash) {
            let j = l.judge.lock();
            v["now"] = json!(j.now);
            v["speed"] = json!(j.speed);
        }
        Ok(v)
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
            self.tick_watch();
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
        let (solo, opened) = {
            let s = self.play.s.lock();
            (s.solo, s.opened)
        };
        let link = if solo { self.link().ok() } else { Some(self.link()?) };
        let clock = || if solo { now_ms() as f64 } else { link.as_ref().map_or(now_ms() as f64, |l| l.server_now()) };

        if pb.media != loaded {
            self.save_place();
            let Some(id) = &pb.media else {
                self.close_player();
                self.idle_streams(None);
                {
                    let mut s = self.play.s.lock();
                    let keep = (s.rules.clone(), s.boss);
                    *s = Session { room: s.room.take(), speed: 1.0, playback: s.playback.clone(), solo, ..Default::default() };
                    (s.rules, s.boss) = keep;
                }
                self.emit(json!({"t":"player","media":null}));
                return Ok(IDLE);
            };
            let m: Media = if solo {
                let hit = self
                    .store
                    .shelf()
                    .into_iter()
                    .filter_map(|x| serde_json::from_str::<Media>(&x.media).ok())
                    .find(|m| m.id == *id);
                hit.ok_or_else(|| anyhow!("That film isn't in your library."))?
            } else {
                serde_json::from_value(link.as_ref().unwrap().call("media.get", json!({"id": id})).await?)?
            };
            self.idle_streams(Some(&m.hash));
            {
                let mut s = self.play.s.lock();
                if s.playback.media != pb.media {
                    return Ok(Duration::ZERO); // changed again meanwhile
                }
                let keep = (s.rules.clone(), s.boss);
                *s = Session {
                    room: s.room.take(),
                    speed: s.speed,
                    playback: s.playback.clone(),
                    loaded: Some(id.clone()),
                    media: Some(m.clone()),
                    solo,
                    ..Default::default()
                };
                (s.rules, s.boss) = keep;
            }
            self.emit(json!({"t":"player.media","media":m}));
            return Ok(Duration::ZERO);
        }
        if loaded.is_none() {
            return Ok(IDLE);
        }
        if !opened {
            let m = self.play.s.lock().media.clone().unwrap();
            let Some((src, how, shift)) = self.prepare(&m).await? else {
                self.close_player();
                let stage = self.play.s.lock().stage;
                if stage == "choosing" && !self.store.settings().watch_how.is_empty() {
                    tracing::debug!("the usual way to watch isn't open here");
                }
                self.report(match stage {
                    "downloading" | "waiting" => Ready::Downloading,
                    "failed" => Ready::Missing,
                    "choosing" | "asking" => Ready::Idle,
                    _ => Ready::Buffering,
                });
                return Ok(if stage == "choosing" { IDLE } else { Duration::from_millis(500) });
            };
            let p = self.player()?;
            {
                let mut s = self.play.s.lock();
                if s.loaded.as_deref() != Some(&m.id) {
                    return Ok(Duration::ZERO);
                }
                (s.opened, s.how, s.shift, s.ready, s.primed) = (true, Some(how), shift, false, false);
                (s.applied_rev, s.stage, s.error) = (0, "connecting", None);
                s.loading_since = Some(Instant::now());
                s.seek_at = None;
            }
            p.set("pause", "yes")?;
            // A file on this disk needs little read-ahead; a stream benefits from a deep buffer.
            let (ahead, behind) = if src.starts_with("http://") { ("150MiB", "50MiB") } else { ("48MiB", "16MiB") };
            p.set("demuxer-max-bytes", ahead)?;
            p.set("demuxer-max-back-bytes", behind)?;
            // Pieces of a lower quality are made and chosen shortly before they are needed.
            let low = self.play.low.lock().is_some();
            p.set("rebase-start-time", if low { "no" } else { "yes" })?;
            p.set("cache-secs", if low { 26 } else { 3600 })?;
            p.set("network-timeout", if low { 0 } else { 60 })?;
            // Only for the playlist this app writes itself, whose pieces are checked to be nothing but video.
            p.only(low)?;
            p.set("start", format!("{:.3}", (expected(&pb, clock()) + shift).max(0.0)))?;
            p.cmd(&["loadfile", &src, "replace"])?;
            self.apply_volume();
            self.emit(json!({"t":"player.media","media":m}));
            return Ok(TICK);
        }
        let Some(p) = self.play.player.lock().clone() else { return Ok(IDLE) };
        let now = clock();
        let want = expected(&pb, now);
        let shift = self.play.s.lock().shift;
        let pos = p.num("time-pos").unwrap_or(0.0) - shift;
        let stalled = p.flag("paused-for-cache");
        let eof = p.flag("eof-reached");
        let dur = p.num("duration").map_or(0.0, |d| d - self.late(shift));
        if let Some(t) = self.playing_hash().and_then(|h| self.transfers.map.lock().get(&h).cloned()) {
            let steady = !stalled && self.play.s.lock().seek_at.is_none();
            t.buffered(if steady { p.num("demuxer-cache-duration").unwrap_or(0.0) } else { 0.0 });
        }
        if let Some(l) = self.play.low.lock().clone() {
            l.judge.lock().buffered = p.num("demuxer-cache-duration").unwrap_or(0.0);
        }
        // Starting on an empty buffer would only stop again a second later.
        let filled = self.play.s.lock().primed || {
            let s = self.play.s.lock();
            let enough = if pb.lobby { 6.0 } else { 3.0 };
            matches!(s.how, Some(How::Local | How::Download))
                || p.num("demuxer-cache-duration").is_some_and(|x| x >= enough)
                || p.flag("demuxer-cache-idle")
                || s.loading_since.is_some_and(|t| t.elapsed() > Duration::from_secs(25))
        };

        let (mut next, mut state, mut switch) = (TICK, Ready::Ready, false);
        {
            let mut s = self.play.s.lock();
            s.drift = pos - want;
            let dt = s.last_tick.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64().min(1.0));
            if s.ready && filled && !s.primed {
                s.primed = true;
                s.loading_since = None;
            }
            if stalled && s.ready && s.primed && s.seek_at.is_none() && s.stage == "ready" {
                s.stalls.retain(|t| t.elapsed() < Duration::from_secs(300));
                s.stalls.push(Instant::now());
                // Each stop buys a longer head start for the next stretch, up to a quarter of a minute.
                p.set("cache-pause-wait", (2 + 3 * s.stalls.len()).min(15))?;
                switch = s.stalls.len() >= 2 && s.how == Some(How::Stream) && !s.small;
            }
            // Not even the beginning arrives in reasonable time.
            if !s.primed && s.how == Some(How::Stream) && !s.small && s.loading_since.is_some_and(|t| t.elapsed().as_secs() > 12)
            {
                switch = true;
            }
            if !s.ready || !s.primed || stalled || s.error.is_some() {
                let since = *s.buffering_since.get_or_insert_with(Instant::now);
                // Ignore blips shorter than a second; smart pause should not flicker.
                state = if s.error.is_some() {
                    Ready::Missing
                } else if since.elapsed() > Duration::from_secs(1) {
                    Ready::Buffering
                } else {
                    s.reported.unwrap_or(Ready::Buffering)
                };
            } else {
                s.buffering_since = None;
            }
            s.stage = match state {
                Ready::Missing => "failed",
                Ready::Ready => "ready",
                _ if !s.ready => "connecting",
                _ => "buffering",
            };
            if s.ready && s.error.is_none() && !detached {
                let fresh = s.applied_rev != pb.rev;
                let seeking = s.seek_at.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
                if halted(&pb) || now < pb.at as f64 {
                    if !p.flag("pause") {
                        p.set("pause", "yes")?;
                    }
                    // Line up on the exact frame before the scheduled start.
                    if (pos - want).abs() > 0.06 && !seeking && (fresh || !eof) {
                        p.cmd(&["seek", &format!("{:.3}", want + shift), "absolute+exact"])?;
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
                        if let (Some(l), false) = (link.clone(), solo) {
                            let (r, rev) = (room.clone(), pb.rev);
                            tokio::spawn(async move {
                                let _ = l.call("play", json!({"room": r, "action": "ended", "expect_rev": rev})).await;
                            });
                        } else {
                            s.playback.position = dur;
                            s.playback.paused = true;
                        }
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
                                p.cmd(&["seek", &format!("{:.3}", t + shift), "absolute+exact"])?;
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
                let (sec, id, done) = (std::mem::take(&mut s.watched), s.loaded.clone(), dur > 0.0 && pos / dur > 0.9);
                if let Some(m) = &s.media {
                    let _ = self.store.shelf_watched(&m.hash, pos, if solo { sec } else { 0.0 }, done);
                }
                if solo {
                    let e = self.clone();
                    tokio::spawn(async move { e.flush_history().await });
                } else if let Some(l) = link.clone() {
                    tokio::spawn(async move {
                        let v = json!({"media": id, "seconds": sec, "position": pos, "completed": done});
                        let _ = l.call("history.add", v).await;
                    });
                }
            }
        }
        if switch && self.play.low.lock().is_none() && self.store.settings().quality == "auto" {
            let m = self.play.s.lock().media.clone().unwrap();
            if !self.quality_offer(&m).await.0.is_empty() {
                let mut s = self.play.s.lock();
                s.small = true;
                s.reopen();
                return Ok(Duration::ZERO);
            }
        }
        self.report(state);
        if halted(&pb) && state == Ready::Ready && !detached {
            next = Duration::from_secs(1);
        }
        Ok(next)
    }
    fn arriving(&self, s: &Session) -> Option<Value> {
        let t = self.transfers.map.lock().get(&s.media.as_ref()?.hash).cloned()?;
        (t.status() != crate::transfer::Status::Done).then(|| t.view())
    }
    /// Tells the room how this person is getting on, when it changed enough to matter.
    fn report(&self, state: Ready) {
        let mut s = self.play.s.lock();
        let was = s.reported.replace(state);
        if s.solo {
            return;
        }
        let v = self.arriving(&s);
        let part = v.as_ref().map_or(1.0, |v| v["done"].as_f64().unwrap_or(0.0) / v["size"].as_f64().unwrap_or(1.0).max(1.0));
        let part = (part * 100.0).floor() / 100.0;
        let on = v.as_ref().filter(|v| v["kind"] == "download" || state == Ready::Downloading);
        let quality = self.play.low.lock().as_ref().map(|l| l.judge.lock().now).filter(|h| *h > 0);
        let told = format!("{state:?} {} {:?} {part} {quality:?}", s.stage, s.how);
        let due = s.told_at.is_none_or(|t| t.elapsed() > Duration::from_millis(1500));
        if s.told == told && !(on.is_some() && s.told_at.is_none_or(|t| t.elapsed() > Duration::from_secs(4)))
            || (was == Some(state) && !due)
        {
            return;
        }
        (s.told, s.told_at) = (told, Some(Instant::now()));
        let watch = Watching {
            how: s.how,
            stage: s.stage.into(),
            quality,
            speed: on.and_then(|v| v["speed"].as_f64()).unwrap_or(0.0),
            eta: on.and_then(|v| v["eta"].as_f64()),
        };
        if let Ok(l) = self.link() {
            l.send(json!({"t":"ready","room":s.room,"state":state,"progress":part,"watch":watch,"media":s.loaded}));
        }
    }
    pub fn watch_view(&self) -> Value {
        let s = self.play.s.lock();
        let v = self.arriving(&s);
        let get = |k: &str| v.as_ref().map_or(Value::Null, |v| v[k].clone());
        let asked = s.media.as_ref().is_some_and(|m| self.transfers.asked.lock().contains_key(&m.hash));
        json!({"t":"watch","room":s.room,"solo":s.solo,"media":s.loaded,"how":s.how,"stage":s.stage,"note":s.note.clone().or_else(|| s.error.clone()),"asked":asked,
            "done":get("done"),"size":get("size"),"speed":get("speed"),"eta":get("eta"),"kind":get("kind"),"status":get("status"),"check":s.check,"shift":s.shift,"quality":self.play.low.lock().as_ref().map(|l| l.judge.lock().now),"want":self.store.settings().quality,
            "struggling":s.stalls.iter().filter(|t| t.elapsed() < Duration::from_secs(300)).count() >= 2})
    }
    /// The interface needs this even when there is no player yet. Sent only when something changed.
    pub fn tick_watch(&self) {
        let v = self.watch_view();
        let mut last = self.play.last.lock();
        if *last != v {
            *last = v.clone();
            drop(last);
            self.emit(v);
        }
    }

    /// Pushes a compact snapshot to the interface.
    fn tick_player(&self) {
        let Some(p) = self.play.player.lock().clone() else { return };
        let s = self.play.s.lock();
        if s.loaded.is_none() || !s.opened {
            return;
        }
        // By the room's clock. The interface must not work this out from the PC's own, which may be wrong.
        let starts_in = (!s.solo && !s.detached && !halted(&s.playback) && !s.playback.starters.is_empty())
            .then(|| self.link().ok().map(|l| s.playback.at as f64 - l.server_now()))
            .flatten()
            .filter(|ms| *ms > 0.0);
        let v = self.play.volume.lock();
        self.emit(json!({"t":"player","starts_in":starts_in,"rev":s.playback.rev,"media":s.loaded,"position":p.num("time-pos").map(|x| x - s.shift),"duration":p.num("duration").map(|x| x - self.late(s.shift)),"paused":p.flag("pause"),"ready":s.ready,"buffering":!s.ready || p.flag("paused-for-cache"),
            "cached":p.num("demuxer-cache-time").map(|x| x - s.shift),"drift":s.drift,"detached":s.detached,"error":s.error,"volume":v.0,"muted":v.2,"speed":s.playback.speed,"hwdec":p.get("hwdec-current"),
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
        let shift = self.play.s.lock().shift;
        if detached && matches!(action, "play" | "pause" | "seek") {
            let p = self.player()?;
            match action {
                "play" => p.set("pause", "no")?,
                "pause" => p.set("pause", "yes")?,
                _ => p.cmd(&["seek", &(v["position"].as_f64().unwrap_or(0.0) + shift).to_string(), "absolute+exact"])?,
            }
            self.tick.notify_one();
            return Ok(json!({}));
        }
        if room == "solo" {
            return self.control_solo(action, &v);
        }
        let mut q = json!({"room": room, "action": action});
        for (k, x) in v.as_object().into_iter().flatten() {
            q[k] = x.clone();
        }
        if action == "next" {
            q["expect_rev"] = json!(rev);
        }
        if action == "pause" {
            q["position"] = json!(self.play.player.lock().as_ref().and_then(|p| p.num("time-pos")).map(|x| x - shift));
        }
        let pb: Playback = serde_json::from_value(self.link()?.call("play", q).await?)?;
        self.on_playback(&room, pb);
        Ok(json!({}))
    }

    fn control_solo(self: &Arc<Self>, action: &str, v: &Value) -> Result<Value> {
        {
            let mut s = self.play.s.lock();
            let p = &mut s.playback;
            afterlight_sync::rebase(p, now_ms());
            match action {
                "play" => p.paused = false,
                "pause" => p.paused = true,
                "seek" => p.position = v["position"].as_f64().unwrap_or(0.0).max(0.0),
                "speed" => p.speed = v["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0),
                "stop" => {
                    drop(s);
                    self.watch_close();
                    return Ok(json!({}));
                }
                _ => bail!("That's only for watching together."),
            }
            p.rev += 1;
        }
        self.tick.notify_one();
        Ok(json!({}))
    }

    /// Personal player settings. Nothing here is shared with the room.
    pub async fn player_set(self: &Arc<Self>, k: &str, v: &Value) -> Result<Value> {
        let text = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
            v => v.to_string(),
        };
        // Nothing is playing yet: there is nothing to adjust, and no reason to start a player for it.
        let now = self.play.player.lock().clone();
        let Some(p) = now else {
            match k {
                "volume" => self.play.volume.lock().0 = v.as_f64().unwrap_or(100.0).clamp(0.0, 130.0),
                "mute" => self.play.volume.lock().2 = v.as_bool().unwrap_or(false),
                _ => {}
            }
            return Ok(json!({}));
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
                p.set(
                    "af",
                    if v.as_bool().unwrap_or(false) {
                        "lavfi=[acompressor=threshold=0.08:ratio=6:attack=15:release=300:makeup=3]"
                    } else {
                        ""
                    },
                )?;
            }
            "normalize" => {
                p.set("af", if v.as_bool().unwrap_or(false) { "lavfi=[loudnorm=I=-18:TP=-2:LRA=9]" } else { "" })?;
            }
            "frame" => {
                {
                    let mut s = self.play.s.lock();
                    if !halted(&s.playback) && !s.detached {
                        bail!("Pause first to step through frames.");
                    }
                    s.detached = true;
                }
                p.cmd(&[if v.as_i64().unwrap_or(1) < 0 { "frame-back-step" } else { "frame-step" }])?;
            }
            "screenshot" => {
                std::fs::create_dir_all(&self.dirs.pictures)?;
                p.cmd(&["screenshot", if v == "video" { "video" } else { "subtitles" }])?;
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
                p.set(k, text)?;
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
        let line = json!({"text": p.get("sub-text"), "delay": p.num("sub-delay"), "at": p.num("time-pos").map(|x| x - self.play.s.lock().shift)});
        json!({"tracks": tracks, "chapters": ch, "line": line})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn advice_follows_the_measurement() {
        let mbit = |x: f64| x * 125_000.0;
        let a = |rate: f64, speed: Option<f64>| {
            let (h, l, _) = advise(mbit(rate), speed.map(mbit), false, true, true, true);
            (h, l)
        };
        assert_eq!(a(8.0, Some(65.0)), (Some(How::Stream), "excellent"));
        assert_eq!(a(40.0, Some(65.0)), (Some(How::Stream), "good"));
        assert_eq!(a(60.0, Some(65.0)), (Some(How::Download), "limited"));
        assert_eq!(a(8.0, Some(3.0)), (Some(How::Download), "insufficient"));
        assert_eq!(a(8.0, None), (None, ""), "nothing is claimed before it is measured");
        assert_eq!(advise(1.0, Some(0.1), true, true, true, true).0, Some(How::Local));
        assert_eq!(advise(1.0, Some(0.1), false, true, true, false).0, Some(How::Progressive), "only what is allowed");
        assert_eq!(advise(1.0, Some(9.0), false, false, false, false).0, None);
    }
}
