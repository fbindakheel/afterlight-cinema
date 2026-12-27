use crate::{ApiError, App, Keeping, R, Seat, account, auth};
use afterlight_protocol::*;
use afterlight_sync::{counting, expected, halted, rebase};
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::STANDARD as B64S};
use rusqlite::{Connection, OptionalExtension, params, types::ToSql};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// Commands take effect slightly in the future so every client starts on the same instant.
const LEAD: i64 = 450;
/// Counted down on everyone's screen before a start together.
const COUNTDOWN: i64 = 5000;
/// The same between two episodes, long enough to read what comes next.
const NEXT: i64 = 8000;

pub(crate) fn de<T: DeserializeOwned>(v: Value) -> R<T> {
    serde_json::from_value(v).map_err(|_| ApiError::bad("Invalid request."))
}
pub(crate) fn js<T: serde::Serialize>(v: T) -> R<Value> {
    Ok(serde_json::to_value(v).unwrap())
}
pub(crate) fn text(s: &str, max: usize, what: &str) -> R<String> {
    let s: String = s.trim().chars().filter(|c| !c.is_control() || *c == '\n').collect();
    if s.chars().count() > max {
        return Err(ApiError::bad(format!("{what} can be at most {max} characters.")));
    }
    Ok(s)
}
pub(crate) fn need(s: &str, max: usize, what: &str) -> R<String> {
    let s = text(s, max, what)?;
    if s.is_empty() { Err(ApiError::bad(format!("{what} can't be empty."))) } else { Ok(s) }
}
/// Pictures travel as small data URLs. Only raster types: SVG could carry script.
pub(crate) fn picture(s: Option<String>, max: usize) -> R<Option<String>> {
    let Some(s) = s.filter(|s| !s.is_empty()) else { return Ok(None) };
    if !["data:image/jpeg;base64,", "data:image/png;base64,", "data:image/webp;base64,"].iter().any(|p| s.starts_with(p)) {
        return Err(ApiError::bad("Pictures must be JPEG, PNG or WebP."));
    }
    if s.len() > max {
        return Err(ApiError::bad("That picture is too large."));
    }
    Ok(Some(s))
}

pub fn register(app: &App, from: &account::From, v: Value) -> R<Value> {
    #[derive(Deserialize)]
    struct A {
        username: String,
        display_name: String,
        password: String,
        code: String,
        #[serde(default)]
        device: String,
    }
    let a: A = de(v)?;
    if !(3..=24).contains(&a.username.len()) || !a.username.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)) {
        return Err(ApiError::bad("Usernames are 3 to 24 letters, digits, dots, dashes or underscores."));
    }
    account::good_password(&a.password, &a.username)?;
    if app.standalone && a.password.chars().count() < 12 && app.setup.lock().is(&a.code) {
        return Err(ApiError::bad("The owner of a server needs a password of at least 12 characters."));
    }
    let name = need(&a.display_name, 40, "Display name")?;
    let invited = |c: &Connection| -> R<()> {
        let empty: bool = c.query_row("SELECT count(*)=0 FROM users", [], |r| r.get(0))?;
        if if empty { app.setup.lock().opens(&a.code) } else { invite_has_room(c, &a.code)? } {
            return Ok(());
        }
        let t = if empty && app.standalone {
            "That setup code is wrong, has run out, or was used. Make a new one in 123 Server Hub, or restart the server."
        } else {
            "That invitation is invalid or has expired. Ask for a new one."
        };
        Err(ApiError(StatusCode::FORBIDDEN, t.into()))
    };
    // Asked first, so a stranger can't make this PC do the slow work of protecting a password.
    invited(&app.db.lock())?;
    let pass = auth::hash_password(&a.password);
    let c = app.db.lock();
    invited(&c)?;
    let id = auth::random_id();
    let n = c.execute(
        "INSERT OR IGNORE INTO users(id,username,display_name,pass,created) VALUES(?,?,?,?,?)",
        params![id, a.username, name, pass, now_ms()],
    )?;
    if n == 0 {
        return Err(ApiError(StatusCode::CONFLICT, "That username is taken on this host.".into()));
    }
    c.execute("INSERT INTO arrivals VALUES(?,?)", [&id, &a.code.trim().to_uppercase()])?;
    account::note(&c, "joined", Some(&id), &from.shown(), "");
    account::open_session(&c, &id, from, &account::device(&a.device))
}
/// The room behind an invitation that hasn't ended, and how many more people it lets in.
fn invite(c: &Connection, code: &str) -> R<Option<(String, Option<i64>)>> {
    Ok(c.query_row(
        "SELECT i.room,i.uses_left FROM invites i LEFT JOIN users u ON u.id=i.by WHERE i.code=? AND i.expires>? AND coalesce(u.blocked,0)=0",
        params![code.trim().to_uppercase(), now_ms()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?)
}
/// One for a single person makes a single account, also while that person hasn't joined yet.
fn invite_has_room(c: &Connection, code: &str) -> R<bool> {
    let Some((_, left)) = invite(c, code)? else { return Ok(false) };
    let n: i64 = c.query_row("SELECT count(*) FROM arrivals WHERE code=?", [code.trim().to_uppercase()], |r| r.get(0))?;
    Ok(n < left.unwrap_or(30))
}

pub fn role(c: &Connection, room: &str, user: &str) -> R<Role> {
    c.query_row("SELECT role FROM members WHERE room=? AND user=?", [room, user], |r| r.get::<_, String>(0))
        .optional()?
        .map(|s| Role::parse(&s))
        .ok_or_else(ApiError::hidden)
}
fn perms(c: &Connection, room: &str) -> R<Perms> {
    Ok(serde_json::from_str(&c.query_row("SELECT perms FROM rooms WHERE id=?", [room], |r| r.get::<_, String>(0))?)
        .unwrap_or_default())
}
pub fn allow(c: &Connection, room: &str, user: &str, f: impl Fn(&Perms) -> Role, what: &str) -> R<Role> {
    let r = role(c, room, user)?;
    if r < f(&perms(c, room)?) {
        return Err(ApiError::denied(what));
    }
    Ok(r)
}
pub(crate) fn media_room(c: &Connection, media: &str) -> R<String> {
    c.query_row("SELECT room FROM media WHERE id=?", [media], |r| r.get(0)).optional()?.ok_or_else(ApiError::hidden)
}

pub(crate) fn user(app: &App, c: &Connection, id: &str) -> R<User> {
    let mut u = c.query_row("SELECT id,username,display_name,avatar,status FROM users WHERE id=?", [id], |r| {
        Ok(User {
            id: r.get(0)?,
            username: r.get(1)?,
            display_name: r.get(2)?,
            avatar: r.get(3)?,
            status: r.get(4)?,
            online: false,
        })
    })?;
    u.online = app.online(id);
    Ok(u)
}
fn playback(c: &Connection, room: &str) -> R<Playback> {
    Ok(serde_json::from_str(&c.query_row("SELECT playback FROM rooms WHERE id=?", [room], |r| r.get::<_, String>(0))?)
        .unwrap_or_default())
}
fn put_playback(app: &App, c: &Connection, room: &str, p: &mut Playback) -> R<Value> {
    p.rev += 1;
    c.execute("UPDATE rooms SET playback=? WHERE id=?", params![serde_json::to_string(p).unwrap(), room])?;
    let _ = app;
    Ok(json!({"t":"playback","room":room,"playback":p}))
}
fn activity(c: &Connection, room: &str, user: &str, what: &str) -> R<()> {
    c.execute("INSERT INTO activity VALUES(?,?,?,?)", params![room, now_ms(), user, what])?;
    // A hundred are shown. Far more than that are kept, but not without end.
    c.execute(
        "DELETE FROM activity WHERE room=?1 AND at<(SELECT at FROM activity WHERE room=?1 ORDER BY at DESC LIMIT 1 OFFSET 5000)",
        [room],
    )?;
    Ok(())
}

pub fn presence(app: &App, user: &str) {
    let rooms: Vec<String> = {
        let c = app.db.lock();
        let mut q = c.prepare("SELECT room FROM members WHERE user=?").unwrap();
        q.query_map([user], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default()
    };
    for r in rooms {
        app.changed(&r, "members");
        app.changed(&r, "media");
    }
}
pub fn sources_changed(app: &App, user: &str) {
    presence(app, user)
}

fn in_room(app: &App, room: &str, except: &str) -> Vec<String> {
    app.live
        .lock()
        .conns
        .iter()
        .filter(|(u, v)| *u != except && v.iter().any(|c| c.room.as_deref() == Some(room)))
        .map(|x| x.0.clone())
        .collect()
}
pub fn entered_room(app: &App, user: &str, room: &str) {
    app.live.lock().lost.remove(&(room.to_string(), user.to_string()));
    let ev = {
        let c = app.db.lock();
        playback(&c, room).ok().filter(|p| p.host.is_none()).and_then(|mut p| {
            p.host = Some(user.into());
            put_playback(app, &c, room, &mut p).ok()
        })
    };
    if let Some(e) = ev {
        app.broadcast(room, e);
    }
    app.changed(room, "members");
}
/// Releases everything a departing member was holding: the seat, the smart pause and the host role.
pub fn left_room(app: &App, user: &str, room: &str, dropped: bool) {
    if app.live.lock().conns.get(user).is_some_and(|v| v.iter().any(|c| c.room.as_deref() == Some(room))) {
        return;
    }
    {
        let (mut l, k) = (app.live.lock(), (room.to_string(), user.to_string()));
        l.seats.remove(&k);
        if dropped {
            l.lost.insert(k, now_ms());
        } else {
            l.lost.remove(&k);
        }
    }
    let others = in_room(app, room, user);
    let ev = (|| -> R<Option<Value>> {
        let c = app.db.lock();
        let mut p = playback(&c, room)?;
        let before = (p.host.clone(), p.holding.len(), p.paused, p.starters.len());
        // Whoever is left starts together as planned; there is nobody to wait for any more.
        if counting(&p, steady_ms()) && p.starters.len() > 1 {
            p.starters.retain(|u| u != user);
        }
        if p.holding.iter().any(|u| u == user) {
            release(&mut p, user, lead(app, room));
        }
        if p.host.as_deref() == Some(user) {
            // Longest-standing, highest-ranked person still in the room takes over.
            let mut ranked: Vec<(Role, i64, String)> = others
                .iter()
                .filter_map(|u| {
                    c.query_row("SELECT role,joined FROM members WHERE room=? AND user=?", [room, u], |r| {
                        Ok((Role::parse(&r.get::<_, String>(0)?), -r.get::<_, i64>(1)?, u.clone()))
                    })
                    .ok()
                })
                .collect();
            ranked.sort();
            p.host = ranked.pop().map(|x| x.2);
        }
        let pol: bool = c.query_row("SELECT pause_on_leave FROM rooms WHERE id=?", [room], |r| r.get(0))?;
        if !p.paused && (others.is_empty() || (dropped && pol)) {
            rebase(&mut p, steady_ms());
            p.paused = true;
        }
        if before == (p.host.clone(), p.holding.len(), p.paused, p.starters.len()) {
            return Ok(None);
        }
        put_playback(app, &c, room, &mut p).map(Some)
    })();
    if let Ok(Some(e)) = ev {
        app.broadcast(room, e);
    }
    app.broadcast(room, json!({"t":"voice","room":room,"user":user,"on":false,"muted":false,"deafened":false}));
    app.changed(room, "members");
    start_when_ready(app, room);
}
fn release(p: &mut Playback, user: &str, lead: i64) {
    p.holding.retain(|u| u != user);
    if p.holding.is_empty() {
        p.at = steady_ms() + lead;
    }
}
/// How far ahead a command has to be scheduled so that it reaches the most distant person in time.
fn lead(app: &App, room: &str) -> i64 {
    let l = app.live.lock();
    let far = l.conns.values().flatten().filter(|c| c.room.as_deref() == Some(room)).filter_map(|c| c.net.as_ref());
    let worst = far.filter_map(|n| Some(n.rtt? / 2.0 + n.jitter.unwrap_or(0.0) * 2.0)).fold(0.0, f64::max);
    LEAD.max(worst.min(1700.0) as i64 + 300)
}
/// Someone who was going to start with the others no longer can. The countdown stops and the room waits
/// again, unless it was started by hand: then the others go on and this person joins them later.
/// Returns whether that changed anything.
fn drop_out(p: &mut Playback, user: &str) -> bool {
    if !counting(p, steady_ms()) || !p.starters.iter().any(|u| u == user) {
        return false;
    }
    p.starters.retain(|u| u != user);
    if !p.by_hand || p.starters.is_empty() {
        p.starters.clear();
        (p.lobby, p.paused, p.by_hand) = (true, true, false);
        p.at = 0;
    }
    true
}
/// Smart pause: a buffering participant holds the room until they recover.
pub fn hold(app: &App, room: &str, user: &str, buffering: bool) {
    let ev = (|| -> R<Option<Value>> {
        let lead = lead(app, room);
        let c = app.db.lock();
        let mut p = playback(&c, room)?;
        if buffering && counting(&p, steady_ms()) {
            return Ok(None); // `fell_behind` deals with a start that is still ahead
        }
        let has = p.holding.iter().any(|u| u == user);
        if buffering == has {
            return Ok(None);
        }
        if buffering {
            let on: bool = c.query_row("SELECT smart_pause FROM rooms WHERE id=?", [room], |r| r.get(0))?;
            if !on || p.paused || p.media.is_none() {
                return Ok(None);
            }
            rebase(&mut p, steady_ms());
            p.holding.push(user.into());
        } else {
            release(&mut p, user, lead);
        }
        put_playback(app, &c, room, &mut p).map(Some)
    })();
    if let Ok(Some(e)) = ev {
        app.broadcast(room, e);
    }
}

/// Someone who had been ready isn't any more. That matters only while a countdown runs.
pub fn fell_behind(app: &App, room: &str, user: &str) {
    let ev = (|| -> R<Option<Value>> {
        let c = app.db.lock();
        let mut p = playback(&c, room)?;
        if drop_out(&mut p, user) { put_playback(app, &c, room, &mut p).map(Some) } else { Ok(None) }
    })();
    if let Ok(Some(e)) = ev {
        app.broadcast(room, e);
    }
}

pub fn cleanup(app: &App) {
    let now = now_ms();
    let stale: Vec<String> = {
        let c = app.db.lock();
        let _ = c.execute("DELETE FROM invites WHERE expires<?", [now]);
        let _ = c.execute("DELETE FROM parties WHERE at<?", [now - 6 * 3_600_000]);
        let mut q = c.prepare("SELECT id FROM rooms WHERE temporary=1 AND created<?").unwrap();
        q.query_map([now - 12 * 3_600_000], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default()
    };
    for r in stale {
        if in_room(app, &r, "").is_empty() {
            let _ = app.db.lock().execute("DELETE FROM rooms WHERE id=?", [&r]);
        }
    }
}

pub(crate) fn current(app: &App, room: &str) -> Option<String> {
    playback(&app.db.lock(), room).ok()?.media
}
fn rules(c: &Connection, room: &str) -> R<Rules> {
    Ok(serde_json::from_str(&c.query_row("SELECT rules FROM rooms WHERE id=?", [room], |r| r.get::<_, String>(0))?)
        .unwrap_or_default())
}
/// A film that waits for everyone starts here, the moment the last person is ready.
pub fn start_when_ready(app: &App, room: &str) {
    let here = ready_now(app, room);
    if here.is_empty() || here.len() != in_room(app, room, "").len() {
        return;
    }
    let ev = (|| -> R<Option<Value>> {
        let c = app.db.lock();
        let mut p = playback(&c, room)?;
        if !p.lobby || p.media.is_none() {
            return Ok(None);
        }
        begin(&mut p, here, lead(app, room), false);
        put_playback(app, &c, room, &mut p).map(Some)
    })();
    if let Ok(Some(e)) = ev {
        app.broadcast(room, e);
    }
}
/// Sets the one moment at which everyone in `starters` begins, with a countdown when there is someone to
/// count down with. Until then every player, the host's included, waits on the first frame.
fn begin(p: &mut Playback, mut starters: Vec<String>, lead: i64, by_hand: bool) {
    starters.sort();
    let wait = if starters.len() > 1 { COUNTDOWN.max(lead) } else { lead };
    p.at = (steady_ms() + wait).max(p.at);
    (p.lobby, p.paused, p.by_hand) = (false, false, by_hand);
    p.starters = starters;
    p.holding.clear();
}
/// People in the room whose player has the film open and buffered.
fn ready_now(app: &App, room: &str) -> Vec<String> {
    let mut v = in_room(app, room, "");
    let l = app.live.lock();
    v.retain(|u| l.seats.get(&(room.to_string(), u.clone())).is_some_and(|s| s.ready == Ready::Ready));
    v
}

/// Why a file isn't being handed out right now.
#[derive(Debug, PartialEq)]
pub enum Hold {
    Off(&'static str),
    Update,
    NotAsked,
    Asked,
    Denied,
    Paused,
    Full,
}
impl Hold {
    pub fn code(&self) -> &'static str {
        match self {
            Hold::Off(_) => "off",
            Hold::Update => "update",
            Hold::NotAsked | Hold::Asked => "asked",
            Hold::Denied => "denied",
            Hold::Paused => "paused",
            Hold::Full => "full",
        }
    }
    pub fn note(&self) -> &'static str {
        match self {
            Hold::Off(s) => s,
            Hold::Update => "This room needs a newer Afterlight. Install the update, then try again.",
            Hold::NotAsked | Hold::Asked => "Waiting for the host to allow this download.",
            Hold::Denied => "The host didn't allow this download. You can still choose another way to watch.",
            Hold::Paused => "The host paused this download.",
            Hold::Full => "Waiting for a free download slot in this room.",
        }
    }
}
/// The people who may say yes to a download, and never need to ask.
fn decides(c: &Connection, room: &str, media: &str, user: &str) -> R<bool> {
    Ok(role(c, room, user)? >= perms(c, room)?.manage
        || c.query_row("SELECT uploader=? FROM media WHERE id=?", [user, media], |r| r.get(0))?)
}
/// Permission to fetch a file, for watching or for keeping. `keep` is missing from versions that can't tell the two
/// apart, and those get only what the room allows for both.
pub fn ticket(app: &App, user: &str, media: &str, keep: Option<bool>) -> R<Result<(String, String), Hold>> {
    let c = app.db.lock();
    let (room, hash): (String, String) =
        c.query_row("SELECT room,hash FROM media WHERE id=?", [media], |r| Ok((r.get(0)?, r.get(1)?)))?;
    allow(&c, &room, user, |p| p.download, "stream or download files")?;
    let (r, boss) = (rules(&c, &room)?, decides(&c, &room, media, user)?);
    let state: Option<String> =
        c.query_row("SELECT state FROM grants WHERE media=? AND user=?", [media, user], |r| r.get(0)).optional()?;
    let yes = boss || !r.approve || matches!(state.as_deref(), Some("granted" | "done"));
    if !boss {
        let kept = keep == Some(true);
        if kept && !r.download {
            return Ok(Err(Hold::Off("Downloads are turned off in this room.")));
        }
        if keep == Some(false) && !r.stream {
            return Ok(Err(Hold::Off("Streaming is turned off in this room.")));
        }
        if keep.is_none() && !(r.stream && r.download && yes) {
            return Ok(Err(Hold::Update));
        }
        if kept {
            match state.as_deref() {
                Some("denied") => return Ok(Err(Hold::Denied)),
                Some("paused") => return Ok(Err(Hold::Paused)),
                Some("asked") if !yes => return Ok(Err(Hold::Asked)),
                _ if !yes => return Ok(Err(Hold::NotAsked)),
                _ => {}
            }
        }
    }
    if keep == Some(true) {
        let mut l = app.live.lock();
        l.keeping.retain(|_, k| k.seen.elapsed().as_secs() < 45);
        let me = (media.to_string(), user.to_string());
        if r.max_downloads > 0 && !boss && !l.keeping.contains_key(&me) {
            let ids: Vec<String> = c
                .prepare_cached("SELECT id FROM media WHERE room=?")?
                .query_map([&room], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            if l.keeping.keys().filter(|k| ids.contains(&k.0)).count() >= r.max_downloads as usize {
                return Ok(Err(Hold::Full));
            }
        }
        l.keeping.entry(me).or_insert(Keeping { seen: std::time::Instant::now(), done: 0.0, speed: 0.0 }).seen =
            std::time::Instant::now();
    }
    // Permission can be taken back, so it has to be renewed often. Apps ask again every few seconds.
    let life = 120_000;
    let t = auth::sign_ticket(
        &app.key,
        &auth::Ticket {
            hash: hash.clone(),
            user: user.into(),
            exp: now_ms() + life,
            keep: keep == Some(true),
            from: Some(sources(&c, media)?),
            iat: now_ms(),
        },
    );
    Ok(Ok((hash, t)))
}
/// Room members who hold a file and may send it: everyone with a copy, or only whoever shared it.
pub fn sources(c: &Connection, media: &str) -> R<Vec<String>> {
    let (room, by): (String, String) =
        c.query_row("SELECT room,uploader FROM media WHERE id=?", [media], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let all = rules(c, &room)?.share_copies;
    let mut q = c.prepare_cached("SELECT s.user FROM holders s JOIN members m ON m.user=s.user AND m.room=? WHERE s.media=?")?;
    let v: Vec<String> = q.query_map([room.as_str(), media], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v.into_iter().filter(|u| all || *u == by).collect())
}

fn media_rows(app: &App, c: &Connection, user: &str, cond: &str, arg: &str, limit: u32) -> R<Vec<Media>> {
    let mut q = c.prepare(&format!("SELECT m.id,m.room,m.hash,m.size,m.name,m.kind,m.title,m.season,m.episode,m.year,m.info,m.uploader,m.created,m.intro_a,m.intro_b,m.credits,
        (SELECT avg(stars) FROM ratings WHERE media=m.id),(SELECT stars FROM ratings WHERE media=m.id AND user=?1),m.credits_end,m.intro_sure,m.credits_sure,m.intro_hand,m.credits_hand FROM media m WHERE {cond} ORDER BY m.created DESC LIMIT {limit}"))?;
    let rows = q
        .query_map([user, arg], |r| {
            Ok(Media {
                id: r.get(0)?,
                room: r.get(1)?,
                hash: r.get(2)?,
                size: r.get::<_, i64>(3)? as u64,
                name: r.get(4)?,
                kind: r.get(5)?,
                title: r.get(6)?,
                season: r.get(7)?,
                episode: r.get(8)?,
                year: r.get(9)?,
                info: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
                uploader: r.get(11)?,
                created: r.get(12)?,
                online_sources: vec![],
                all_sources: vec![],
                subs: vec![],
                intro: r.get::<_, Option<f64>>(13)?.zip(r.get(14)?),
                credits: r.get(15)?,
                marks: Marks {
                    credits_end: r.get(18)?,
                    intro_sure: r.get(19)?,
                    credits_sure: r.get(20)?,
                    intro_by_hand: r.get(21)?,
                    credits_by_hand: r.get(22)?,
                },
                rating: r.get(16)?,
                my_rating: r.get(17)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut bq = c.prepare_cached("SELECT id,lang,format,origin,detail,flagged,cues,by_user,rev,pieces,shift,confidence,part FROM subs WHERE media=? ORDER BY created")?;
    rows.into_iter()
        .map(|mut m| {
            m.all_sources = sources(c, &m.id)?;
            m.online_sources = m.all_sources.iter().filter(|u| app.online(u)).cloned().collect();
            m.subs = bq
                .query_map([&m.id], |r| {
                    Ok(SubMeta {
                        id: r.get(0)?,
                        lang: r.get(1)?,
                        format: r.get(2)?,
                        origin: r.get(3)?,
                        detail: r.get(4)?,
                        flagged: r.get(5)?,
                        cues: r.get(6)?,
                        by: r.get(7)?,
                        rev: r.get(8)?,
                        pieces: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
                        shift: r.get(10)?,
                        confidence: r.get(11)?,
                        part: r.get(12)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            Ok(m)
        })
        .collect()
}

fn messages(app: &App, c: &Connection, cond: &str, args: &[&dyn ToSql]) -> R<Vec<Message>> {
    let mut q = c.prepare(&format!("SELECT id,room,author,text,reply_to,media_time,media,image,attachment,created,edited FROM messages WHERE {cond} ORDER BY created DESC LIMIT 60"))?;
    let mut rx = c.prepare_cached("SELECT emoji,user FROM reactions WHERE message=? ORDER BY rowid")?;
    let rows: Vec<(Message, String)> = q
        .query_map(args, |r| {
            Ok((
                Message {
                    id: r.get(0)?,
                    room: r.get(1)?,
                    author: User {
                        id: String::new(),
                        username: String::new(),
                        display_name: String::new(),
                        avatar: None,
                        status: String::new(),
                        online: false,
                    },
                    text: r.get(3)?,
                    reply_to: r.get(4)?,
                    media_time: r.get(5)?,
                    media: r.get(6)?,
                    image: r.get(7)?,
                    attachment: r.get(8)?,
                    created: r.get(9)?,
                    edited: r.get(10)?,
                    reactions: vec![],
                },
                r.get(2)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (mut m, a) in rows {
        m.author = user(app, c, &a)?;
        for x in rx.query_map([&m.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (e, u) = x?;
            match m.reactions.iter_mut().find(|r| r.emoji == e) {
                Some(r) => r.users.push(u),
                None => m.reactions.push(Reaction { emoji: e, users: vec![u] }),
            }
        }
        out.push(m);
    }
    out.reverse();
    Ok(out)
}
fn queue(c: &Connection, room: &str) -> R<Vec<String>> {
    let mut q = c.prepare_cached("SELECT media FROM queue WHERE room=? ORDER BY pos")?;
    let v = q.query_map([room], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v)
}
fn write_queue(c: &Connection, room: &str, ids: &[String]) -> R<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM queue WHERE room=?", [room])?;
    for (i, m) in ids.iter().enumerate() {
        tx.execute(
            "INSERT OR IGNORE INTO queue SELECT ?,id,? FROM media WHERE id=? AND room=?",
            params![room, i as i64, m, room],
        )?;
    }
    tx.commit()?;
    Ok(())
}
fn load(app: &App, room: &str, p: &mut Playback, media: String, host: &str, at: i64, wait: bool) {
    // Everyone starts over: being ready for the last film says nothing about this one.
    for (k, s) in app.live.lock().seats.iter_mut().filter(|x| x.0.0 == room) {
        let _ = k;
        s.ready = Ready::Idle;
        s.progress = 0.0;
        s.watch = Default::default();
        s.primed = false;
    }
    let stay = p.host.clone().unwrap_or(host.into());
    *p = Playback {
        media: Some(media),
        position: 0.0,
        paused: wait,
        speed: 1.0,
        at,
        rev: p.rev,
        host: Some(stay),
        holding: vec![],
        lobby: wait,
        starters: if wait { vec![] } else { in_room(app, room, "") },
        by_hand: !wait,
    };
}

#[derive(Deserialize)]
struct RoomArg {
    room: String,
}
#[derive(Deserialize)]
struct IdArg {
    id: String,
}

pub fn call(app: &App, me: &str, method: &str, v: Value) -> R<Value> {
    let ok = || Ok(json!({}));
    match method {
        "me" => js(user(app, &app.db.lock(), me)?),
        "server.info" => js(
            json!({"name": app.db.lock().query_row("SELECT display_name FROM users ORDER BY created LIMIT 1", [], |r| r.get::<_, String>(0))?, "ticket_key": auth::public_key(&app.key), "version": env!("CARGO_PKG_VERSION"), "addrs": *app.addrs.lock()}),
        ),
        "profile.update" => {
            #[derive(Deserialize)]
            struct A {
                display_name: String,
                status: String,
                avatar: Option<String>,
            }
            let a: A = de(v)?;
            app.db.lock().execute(
                "UPDATE users SET display_name=?,status=?,avatar=? WHERE id=?",
                params![
                    need(&a.display_name, 40, "Display name")?,
                    text(&a.status, 80, "Status")?,
                    picture(a.avatar, 90_000)?,
                    me
                ],
            )?;
            presence(app, me);
            ok()
        }
        "friends" => {
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT DISTINCT b.user FROM members a JOIN members b ON a.room=b.room WHERE a.user=?1 AND b.user<>?1",
            )?;
            let ids: Vec<String> = q.query_map([me], |r| r.get(0))?.collect::<Result<_, _>>()?;
            let mut out = vec![];
            for id in ids {
                let mut q = c.prepare_cached("SELECT r.id,r.name FROM rooms r JOIN members a ON a.room=r.id AND a.user=? JOIN members b ON b.room=r.id AND b.user=?")?;
                let shared: Vec<Value> = q
                    .query_map([me, &id], |r| Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?})))?
                    .collect::<Result<_, _>>()?;
                let at = app
                    .live
                    .lock()
                    .conns
                    .get(&id)
                    .and_then(|v| v.iter().find_map(|c| c.room.clone()))
                    .filter(|r| shared.iter().any(|s| s["id"] == **r));
                let watching = at
                    .as_ref()
                    .and_then(|r| playback(&c, r).ok())
                    .filter(|p| !halted(p))
                    .and_then(|p| p.media)
                    .and_then(|m| c.query_row("SELECT title FROM media WHERE id=?", [m], |r| r.get::<_, String>(0)).ok());
                out.push(json!({"user": user(app, &c, &id)?, "rooms": shared, "room": at, "watching": watching}));
            }
            js(out)
        }

        // ── Rooms ──────────────────────────────────────────────────────────────
        "room.create" => {
            #[derive(Deserialize)]
            struct A {
                name: String,
                #[serde(default)]
                description: String,
                #[serde(default)]
                temporary: bool,
                password: Option<String>,
                /// Whether someone lets each new person in. On unless they say otherwise.
                ask: Option<bool>,
            }
            let a: A = de(v)?;
            let may = |c: &Connection| -> R<()> {
                let (rooms, own): (i64, i64) =
                    c.query_row("SELECT count(*),coalesce(sum(role='owner'),0) FROM members WHERE user=?", [me], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                // Having an account isn't being let in: a stranger with a leaked link can't settle here.
                if rooms == 0 && account::admin(c)? != me {
                    return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "Join a room here first. After that you can make your own.".into(),
                    ));
                }
                if own >= 50 {
                    return Err(ApiError::bad("You already have 50 rooms here. Delete one first."));
                }
                Ok(())
            };
            may(&app.db.lock())?;
            let pass = a.password.filter(|p| !p.is_empty()).map(|p| auth::hash_password(&p));
            let (id, c) = (auth::random_id(), app.db.lock());
            may(&c)?;
            c.execute(
                "INSERT INTO rooms(id,name,description,temporary,pass,perms,playback,created,rules,ask) VALUES(?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    need(&a.name, 60, "Room name")?,
                    text(&a.description, 300, "Description")?,
                    a.temporary,
                    pass,
                    serde_json::to_string(&Perms::default()).unwrap(),
                    serde_json::to_string(&Playback::default()).unwrap(),
                    now_ms(),
                    serde_json::to_string(&Rules::for_new_rooms()).unwrap(),
                    a.ask.unwrap_or(true),
                ],
            )?;
            c.execute(
                "INSERT INTO members(room,user,role,joined,read_at) VALUES(?,?,'owner',?,?)",
                params![id, me, now_ms(), now_ms()],
            )?;
            activity(&c, &id, me, "created the room")?;
            js(json!({"id": id}))
        }
        "room.list" => {
            let c = app.db.lock();
            let mut q = c.prepare("SELECT r.id,r.name,r.description,r.artwork,r.temporary,r.playback,m.read_at,(SELECT count(*) FROM messages x WHERE x.room=r.id AND x.created>m.read_at AND x.author<>?1),(SELECT count(*) FROM members y WHERE y.room=r.id),
                (SELECT count(*) FROM knocks k WHERE k.room=r.id AND k.state='asked'),m.role,r.perms
                FROM rooms r JOIN members m ON m.room=r.id AND m.user=?1 ORDER BY r.created DESC")?;
            let rows: Vec<(RoomSummary, Playback)> = q
                .query_map([me], |r| {
                    Ok((
                        RoomSummary {
                            id: r.get(0)?,
                            name: r.get(1)?,
                            description: r.get(2)?,
                            artwork: r.get(3)?,
                            temporary: r.get(4)?,
                            unread: r.get(7)?,
                            member_count: r.get(8)?,
                            online: vec![],
                            now_playing: None,
                            now_playing_media: None,
                            playing: false,
                            waiting: {
                                // Only for those who can let them in.
                                let p: Perms = serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default();
                                if Role::parse(&r.get::<_, String>(10)?) >= p.manage { r.get(9)? } else { 0 }
                            },
                        },
                        serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                    ))
                })?
                .collect::<Result<_, _>>()?;
            let mut out = vec![];
            for (mut s, p) in rows {
                for u in in_room(app, &s.id, "") {
                    s.online.push(user(app, &c, &u)?);
                }
                s.playing = !p.paused && p.media.is_some();
                if let Some(m) = p.media {
                    s.now_playing = c.query_row("SELECT title FROM media WHERE id=?", [&m], |r| r.get(0)).optional()?;
                    s.now_playing_media = Some(m);
                }
                out.push(s);
            }
            js(out)
        }
        "room.get" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            let my_role = role(&c, &a.room, me)?;
            let mut q = c.prepare_cached("SELECT user,role FROM members WHERE room=? ORDER BY joined")?;
            let ms: Vec<(String, String)> = q.query_map([&a.room], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let here = in_room(app, &a.room, "");
            let members = ms
                .into_iter()
                .map(|(u, r)| {
                    let (s, lost, net): (Seat, _, _) = {
                        let (l, k) = (app.live.lock(), (a.room.clone(), u.clone()));
                        let net = l.conns.get(&u).and_then(|c| c.iter().rev().find_map(|c| c.net.clone()));
                        (l.seats.get(&k).cloned().unwrap_or_default(), l.lost.get(&k).copied(), net)
                    };
                    Ok(Member {
                        in_room: here.contains(&u),
                        user: user(app, &c, &u)?,
                        role: Role::parse(&r),
                        ready: s.ready,
                        watch: s.watch,
                        net,
                        lost,
                        progress: s.progress,
                        in_voice: s.voice,
                        muted: s.muted,
                        deafened: s.deafened,
                    })
                })
                .collect::<R<Vec<_>>>()?;
            let (perms, playback, queue, rules) =
                (perms(&c, &a.room)?, playback(&c, &a.room)?, queue(&c, &a.room)?, rules(&c, &a.room)?);
            js(c.query_row("SELECT name,description,artwork,temporary,pass IS NOT NULL,member_limit,autoplay,smart_pause,pause_on_leave,ask FROM rooms WHERE id=?", [&a.room], |r| Ok(Room {
                id: a.room.clone(), name: r.get(0)?, description: r.get(1)?, artwork: r.get(2)?, temporary: r.get(3)?, has_password: r.get(4)?, member_limit: r.get(5)?, autoplay: r.get(6)?, smart_pause: r.get(7)?, pause_on_leave: r.get(8)?, ask: r.get(9)?,
                perms, my_role, rules, members, playback, queue, server_time: steady_ms() }))?)
        }
        "room.update" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                name: String,
                description: String,
                artwork: Option<String>,
                member_limit: u32,
                autoplay: bool,
                smart_pause: bool,
                pause_on_leave: bool,
                temporary: bool,
                perms: Perms,
                password: Option<String>,
                /// Missing from older versions, which then leave the rules alone.
                rules: Option<Rules>,
                ask: Option<bool>,
            }
            let a: A = de(v)?;
            allow(&app.db.lock(), &a.room, me, |p| p.manage, "change room settings")?;
            if a.rules.as_ref().is_some_and(|rules| !(rules.stream || rules.download || rules.local)) {
                return Err(ApiError::bad("Leave at least one way to watch turned on."));
            }
            // Slow on purpose, so everybody else goes on meanwhile.
            let pass = a.password.map(|p| if p.is_empty() { None } else { Some(auth::hash_password(&p)) });
            let mut c = app.db.lock();
            let r = allow(&c, &a.room, me, |p| p.manage, "change room settings")?;
            let old = perms(&c, &a.room)?;
            // Only the owner may hand out rights, otherwise a moderator could lower `manage` for everyone.
            if r != Role::Owner && serde_json::to_value(&a.perms).unwrap() != serde_json::to_value(&old).unwrap() {
                return Err(ApiError::denied("change permissions"));
            }
            let (temporary, ask): (bool, bool) =
                c.query_row("SELECT temporary,ask FROM rooms WHERE id=?", [&a.room], |r| Ok((r.get(0)?, r.get(1)?)))?;
            // A temporary room deletes itself, and an open one lets in whoever has a link.
            if r != Role::Owner && (a.temporary != temporary || a.ask.is_some_and(|x| x != ask)) {
                return Err(ApiError::denied("change who gets in, or how long the room lasts"));
            }
            let tx = c.transaction()?;
            tx.execute("UPDATE rooms SET name=?,description=?,artwork=?,member_limit=?,autoplay=?,smart_pause=?,pause_on_leave=?,temporary=?,perms=?,ask=? WHERE id=?", params![need(&a.name, 60, "Room name")?, text(&a.description, 300, "Description")?, picture(a.artwork, 700_000)?, a.member_limit.clamp(2, 50), a.autoplay, a.smart_pause, a.pause_on_leave, a.temporary, serde_json::to_string(&a.perms).unwrap(), a.ask.unwrap_or(ask), a.room])?;
            if let Some(mut x) = a.rules {
                x.max_downloads = x.max_downloads.min(50);
                tx.execute("UPDATE rooms SET rules=? WHERE id=?", params![serde_json::to_string(&x).unwrap(), a.room])?;
            }
            if let Some(p) = pass {
                tx.execute("UPDATE rooms SET pass=? WHERE id=?", params![p, a.room])?;
            }
            activity(&tx, &a.room, me, "updated the room settings")?;
            tx.commit()?;
            drop(c);
            app.changed(&a.room, "room");
            ok()
        }
        "room.delete" => {
            let a: RoomArg = de(v)?;
            if role(&app.db.lock(), &a.room, me)? != Role::Owner {
                return Err(ApiError::denied("delete it"));
            }
            app.changed(&a.room, "deleted");
            app.db.lock().execute("DELETE FROM rooms WHERE id=?", [&a.room])?;
            ok()
        }
        "room.join" => {
            #[derive(Deserialize)]
            struct A {
                code: String,
                password: Option<String>,
                /// The app knows about waiting to be let in. Versions before 0.6 get it explained instead.
                #[serde(default)]
                knock: bool,
            }
            let a: A = de(v)?;
            if !app.limiter.lock().allow(&format!("join:{me}"), 10.0, 0.1) {
                return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a minute and try again.".into()));
            }
            // The app joins right after making an account. The owner's setup code leads to no room: there may be none yet.
            if app.setup.lock().is(&a.code) && account::admin(&app.db.lock())? == me {
                return ok();
            }
            // The same answer for a wrong code, one that ran out, and one that isn't for this person any more.
            let bad = || ApiError(StatusCode::NOT_FOUND, "That invitation is invalid or has expired. Ask for a new one.".into());
            let waiting = || {
                if a.knock {
                    return Ok(json!({"waiting": true}));
                }
                Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "The people who run this room were asked to let you in. Use the invitation again once they have.".into(),
                ))
            };
            enum Now {
                In(String),
                Waiting,
                Try(String, Option<String>),
            }
            let look = |c: &Connection| -> R<Now> {
                let (room, left) = invite(c, &a.code)?.ok_or_else(bad)?;
                if role(c, &room, me).is_ok() {
                    return Ok(Now::In(room));
                }
                let state: Option<(String, i64)> = c
                    .query_row("SELECT state,at FROM knocks WHERE room=? AND user=?", [&room, me], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                match state {
                    Some((s, _)) if s == "asked" => return Ok(Now::Waiting),
                    // A no stands for a day, so nobody can be pestered.
                    Some((_, at)) if now_ms() - at < 86_400_000 => return Err(bad()),
                    _ => {}
                }
                let banned: bool =
                    c.query_row("SELECT count(*)>0 FROM bans WHERE room=? AND user=?", [&room, me], |r| r.get(0))?;
                if banned || left.is_some_and(|n| n <= 0) {
                    return Err(bad());
                }
                let pass = c.query_row("SELECT pass FROM rooms WHERE id=?", [&room], |r| r.get(0))?;
                Ok(Now::Try(room, pass))
            };
            let first = look(&app.db.lock())?;
            let pass = match first {
                Now::In(room) => return js(json!({"id": room})),
                Now::Waiting => return waiting(),
                Now::Try(room, Some(h)) => {
                    let Some(p) = a.password.as_deref().filter(|p| !p.is_empty()) else {
                        return Err(ApiError(StatusCode::FORBIDDEN, "This room needs a password.".into()));
                    };
                    // Several accounts together guess no faster than one.
                    if !app.limiter.lock().allow(&format!("roompass:{room}"), 20.0, 0.05) {
                        return Err(ApiError(
                            StatusCode::TOO_MANY_REQUESTS,
                            "Too many attempts. Wait a minute and try again.".into(),
                        ));
                    }
                    if !auth::check_password(p, &h) {
                        return Err(ApiError(StatusCode::FORBIDDEN, "Wrong room password.".into()));
                    }
                    Some(h)
                }
                Now::Try(_, None) => None,
            };
            let (room, bosses) = {
                let c = app.db.lock();
                // Looked at again: the password took a moment, and things may have changed.
                let room = match look(&c)? {
                    Now::Try(room, now) if now == pass => room,
                    Now::In(room) => return js(json!({"id": room})),
                    Now::Waiting => return waiting(),
                    _ => return Err(bad()),
                };
                let (limit, n, ask): (u32, u32, bool) = c.query_row(
                    "SELECT member_limit,(SELECT count(*) FROM members WHERE room=r.id),ask FROM rooms r WHERE id=?",
                    [&room],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                if n >= limit {
                    return Err(ApiError::bad("This room is full."));
                }
                // Before the invitation is used up, so it still works later.
                let waits: i64 =
                    c.query_row("SELECT count(*) FROM knocks WHERE room=? AND state='asked'", [&room], |r| r.get(0))?;
                if ask && waits >= 50 {
                    return Err(ApiError::bad("Too many people are waiting to be let in. Try again later."));
                }
                c.execute(
                    "UPDATE invites SET uses_left=uses_left-1 WHERE code=? AND uses_left IS NOT NULL",
                    [a.code.trim().to_uppercase()],
                )?;
                c.execute("DELETE FROM arrivals WHERE user=?", [me])?;
                if !ask {
                    enter_room(&c, &room, me)?;
                    (room, None)
                } else {
                    c.execute("INSERT OR REPLACE INTO knocks VALUES(?,?,'asked',?)", params![room, me, now_ms()])?;
                    let who: Vec<String> = c
                        .prepare("SELECT user FROM members WHERE room=?")?
                        .query_map([&room], |r| r.get(0))?
                        .collect::<Result<_, _>>()?;
                    let most = perms(&c, &room)?.manage;
                    let l = who.into_iter().filter(|u| role(&c, &room, u).is_ok_and(|r| r >= most)).collect::<Vec<_>>();
                    let name: String = c.query_row("SELECT name FROM rooms WHERE id=?", [&room], |r| r.get(0))?;
                    let ev = json!({"t":"knock","room":room,"name":name,"user":user(app, &c, me)?});
                    (room, Some((l, ev)))
                }
            };
            if let Some((l, ev)) = bosses {
                for u in l {
                    app.send(&u, &ev);
                }
                return waiting();
            }
            app.changed(&room, "members");
            js(json!({"id": room}))
        }
        "room.knocks" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            allow(&c, &a.room, me, |p| p.manage, "let people in")?;
            let mut q = c.prepare("SELECT user,at FROM knocks WHERE room=? AND state='asked' ORDER BY at")?;
            let l: Vec<(String, i64)> = q.query_map([&a.room], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            js(l.into_iter().map(|(u, at)| Ok(Knock { user: user(app, &c, &u)?, at })).collect::<R<Vec<_>>>()?)
        }
        "room.admit" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                user: String,
                yes: bool,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                allow(&c, &a.room, me, |p| p.manage, "let people in")?;
                let n = if a.yes {
                    let (limit, n): (u32, u32) = c.query_row(
                        "SELECT member_limit,(SELECT count(*) FROM members WHERE room=r.id) FROM rooms r WHERE id=?",
                        [&a.room],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    if n >= limit {
                        return Err(ApiError::bad("This room is full."));
                    }
                    c.execute("DELETE FROM knocks WHERE room=? AND user=? AND state='asked'", [&a.room, &a.user])?
                } else {
                    c.execute(
                        "UPDATE knocks SET state='denied',at=? WHERE room=? AND user=? AND state='asked'",
                        params![now_ms(), a.room, a.user],
                    )?
                };
                if n == 0 {
                    return Err(ApiError::bad("They aren't waiting any more."));
                }
                if a.yes {
                    enter_room(&c, &a.room, &a.user)?;
                }
            }
            app.send(&a.user, &json!({"t":"admitted","room":a.room,"yes":a.yes}));
            app.changed(&a.room, "members");
            ok()
        }
        "room.leave" => {
            let a: RoomArg = de(v)?;
            if role(&app.db.lock(), &a.room, me)? == Role::Owner {
                return Err(ApiError::bad("Transfer ownership or delete the room first."));
            }
            remove_member(app, &a.room, me)?;
            ok()
        }
        "room.activity" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            role(&c, &a.room, me)?;
            let mut q = c.prepare("SELECT a.at,u.display_name,a.what FROM activity a JOIN users u ON u.id=a.user WHERE a.room=? ORDER BY a.at DESC LIMIT 100")?;
            js(q.query_map([&a.room], |r| {
                Ok(json!({"at": r.get::<_, i64>(0)?, "who": r.get::<_, String>(1)?, "what": r.get::<_, String>(2)?}))
            })?
            .collect::<Result<Vec<_>, _>>()?)
        }
        "invite.create" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                hours: Option<u32>,
                uses: Option<u32>,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            allow(&c, &a.room, me, |p| p.invite, "invite people")?;
            // Every invitation ends: after a week unless they choose, and after thirty days at the latest.
            let hours = a.hours.unwrap_or(24 * 7).clamp(1, 24 * 30);
            let (code, expires) = (auth::invite_code(), now_ms() + i64::from(hours) * 3_600_000);
            let n: i64 = c.query_row("SELECT count(*) FROM invites WHERE room=? AND by=?", [&a.room, me], |r| r.get(0))?;
            if n >= 100 {
                return Err(ApiError::bad("You have a lot of invitations open already. Revoke some first."));
            }
            let uses = a.uses.map(|u| u.clamp(1, 50));
            c.execute("INSERT INTO invites VALUES(?,?,?,?,?)", params![code, a.room, me, expires, uses])?;
            js(json!({"code": code, "expires": expires}))
        }
        "invite.list" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            // Whoever runs the room sees them all, others only their own.
            let r = allow(&c, &a.room, me, |p| p.invite, "see invitations")?;
            let all = r >= perms(&c, &a.room)?.manage;
            let mut q = c.prepare("SELECT code,expires,uses_left FROM invites WHERE room=? AND expires>? AND (?3 OR by=?4)")?;
            js(q.query_map(params![a.room, now_ms(), all, me], |r| Ok(json!({"code": r.get::<_, String>(0)?, "expires": r.get::<_, Option<i64>>(1)?, "uses_left": r.get::<_, Option<i64>>(2)?})))?.collect::<Result<Vec<_>, _>>()?)
        }
        "invite.revoke" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                code: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            let all = role(&c, &a.room, me)? >= perms(&c, &a.room)?.manage;
            c.execute("DELETE FROM invites WHERE code=? AND room=? AND (?3 OR by=?4)", params![a.code, a.room, all, me])?;
            ok()
        }
        "member.role" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                user: String,
                role: Role,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                if role(&c, &a.room, me)? != Role::Owner {
                    return Err(ApiError::denied("change roles"));
                }
                role(&c, &a.room, &a.user)?;
                if a.user == me {
                    return Err(ApiError::bad("Transfer ownership to someone else instead."));
                }
                let tx = c.unchecked_transaction()?;
                if a.role == Role::Owner {
                    tx.execute("UPDATE members SET role='moderator' WHERE room=? AND user=?", [&a.room, me])?;
                }
                tx.execute("UPDATE members SET role=? WHERE room=? AND user=?", [a.role.as_str(), &a.room, &a.user])?;
                tx.commit()?;
                activity(
                    &c,
                    &a.room,
                    me,
                    if a.role == Role::Owner { "transferred ownership" } else { "changed a member's role" },
                )?;
            }
            app.changed(&a.room, "room");
            ok()
        }
        "member.remove" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                user: String,
                /// Keep them out from now on, whatever invitation they find.
                #[serde(default)]
                ban: bool,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                let mine = allow(&c, &a.room, me, |p| p.manage, "remove people")?;
                let waits: bool =
                    c.query_row("SELECT count(*)>0 FROM knocks WHERE room=? AND user=?", [&a.room, &a.user], |r| r.get(0))?;
                // Someone who only knocks can be kept out as well.
                match role(&c, &a.room, &a.user) {
                    Ok(r) if r >= mine => return Err(ApiError::denied("remove that person")),
                    Err(e) if !(a.ban && waits) => return Err(e),
                    _ => {}
                }
                if a.ban {
                    c.execute("INSERT OR IGNORE INTO bans VALUES(?,?,?,?)", params![a.room, a.user, me, now_ms()])?;
                }
                c.execute("DELETE FROM knocks WHERE room=? AND user=?", [&a.room, &a.user])?;
                account::note(&c, if a.ban { "banned" } else { "removed" }, Some(&a.user), "", "");
                activity(&c, &a.room, me, if a.ban { "banned someone" } else { "removed someone" })?;
            }
            remove_member(app, &a.room, &a.user)?;
            ok()
        }
        "room.bans" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            allow(&c, &a.room, me, |p| p.manage, "see who is banned")?;
            let mut q = c.prepare("SELECT user FROM bans WHERE room=? ORDER BY at DESC")?;
            let l: Vec<String> = q.query_map([&a.room], |r| r.get(0))?.collect::<Result<_, _>>()?;
            js(l.into_iter().map(|u| user(app, &c, &u)).collect::<R<Vec<_>>>()?)
        }
        "room.unban" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                user: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            allow(&c, &a.room, me, |p| p.manage, "lift a ban")?;
            c.execute("DELETE FROM bans WHERE room=? AND user=?", [&a.room, &a.user])?;
            ok()
        }

        // ── Shared media ───────────────────────────────────────────────────────
        "media.add" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                hash: String,
                size: u64,
                name: String,
                kind: String,
                title: String,
                season: Option<u32>,
                episode: Option<u32>,
                year: Option<u32>,
                info: MediaInfo,
                thumb: Option<String>,
                manifest: String,
            }
            let a: A = de(v)?;
            // A whole series at once is fine; filling the host's disk isn't.
            if !app.limiter.lock().allow(&format!("media:{me}"), 600.0, 1.0) {
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    "That's a lot of files at once. Try again in a minute.".into(),
                ));
            }
            let about = serde_json::to_string(&a.info).unwrap();
            if about.len() > 100_000 {
                return Err(ApiError::bad("That file describes itself at too great a length."));
            }
            let man = B64S.decode(&a.manifest).map_err(|_| ApiError::bad("Damaged manifest."))?;
            if !is_hash(&a.hash) || a.size == 0 || man.len() as u64 != a.size.div_ceil(CHUNK) * 32 {
                return Err(ApiError::bad("Damaged manifest."));
            }
            let thumb = a
                .thumb
                .map(|t| B64S.decode(t))
                .transpose()
                .map_err(|_| ApiError::bad("Damaged thumbnail."))?
                .filter(|t| t.len() < 300_000);
            let name = need(&a.name.replace(['/', '\\'], "_"), 255, "File name")?;
            let kind = match a.kind.as_str() {
                "video" => "video",
                "audio" => "audio",
                "image" => "image",
                _ => "file",
            };
            let id = {
                let c = app.db.lock();
                allow(&c, &a.room, me, |p| p.upload, "share files")?;
                has_space(&c, me, man.len())?;
                c.execute("INSERT INTO media(id,room,hash,size,name,kind,title,season,episode,year,info,uploader,created,thumb,manifest) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(room,hash) DO NOTHING",
                    params![auth::random_id(), a.room, a.hash, a.size as i64, name, kind, need(&a.title, 200, "Title")?, a.season, a.episode, a.year, about, me, now_ms(), thumb, man])?;
                activity(&c, &a.room, me, &format!("shared {name}"))?;
                let id =
                    c.query_row("SELECT id FROM media WHERE room=? AND hash=?", [&a.room, &a.hash], |r| r.get::<_, String>(0))?;
                c.execute("INSERT OR IGNORE INTO holders VALUES(?,?)", [&id, me])?;
                id
            };
            app.changed(&a.room, "media");
            js(json!({"id": id}))
        }
        "media.list" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            role(&c, &a.room, me)?;
            js(media_rows(app, &c, me, "m.room=?2", &a.room, 1000)?)
        }
        "media.get" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            role(&c, &media_room(&c, &a.id)?, me)?;
            js(media_rows(app, &c, me, "m.id=?2", &a.id, 1)?.pop())
        }
        "media.recent" => {
            let c = app.db.lock();
            js(media_rows(
                app,
                &c,
                me,
                "m.kind IN ('video','audio') AND m.room IN (SELECT room FROM members WHERE user=?2)",
                me,
                16,
            )?)
        }
        "media.thumb" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            role(&c, &media_room(&c, &a.id)?, me)?;
            let t: Option<Vec<u8>> = c.query_row("SELECT thumb FROM media WHERE id=?", [&a.id], |r| r.get(0))?;
            js(t.map(|t| format!("data:image/jpeg;base64,{}", B64S.encode(t))))
        }
        // A larger still for wide banners. Made by whoever shared the file, since only they surely have it.
        "media.frame" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            role(&c, &media_room(&c, &a.id)?, me)?;
            let t: Option<Vec<u8>> =
                c.query_row("SELECT jpeg FROM media_frames WHERE media=?", [&a.id], |r| r.get(0)).optional()?;
            js(t.map(|t| format!("data:image/jpeg;base64,{}", B64S.encode(t))))
        }
        "media.frame.set" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                jpeg: String,
            }
            let a: A = de(v)?;
            let b = B64S.decode(&a.jpeg).ok().filter(|b| b.starts_with(&[0xff, 0xd8]) && b.len() < 900_000);
            let b = b.ok_or_else(|| ApiError::bad("Damaged picture."))?;
            let c = app.db.lock();
            role(&c, &media_room(&c, &a.id)?, me)?;
            let by: String = c.query_row("SELECT uploader FROM media WHERE id=?", [&a.id], |r| r.get(0))?;
            if by != me {
                return Err(ApiError::denied("change that picture"));
            }
            c.execute("INSERT OR REPLACE INTO media_frames VALUES(?,?)", params![a.id, b])?;
            ok()
        }
        "media.manifest" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            allow(&c, &media_room(&c, &a.id)?, me, |p| p.download, "stream or download files")?;
            let t: Vec<u8> = c.query_row("SELECT manifest FROM media WHERE id=?", [&a.id], |r| r.get(0))?;
            js(B64S.encode(t))
        }
        "media.update" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                title: String,
                season: Option<u32>,
                episode: Option<u32>,
                year: Option<u32>,
                intro: Option<(f64, f64)>,
                credits: Option<f64>,
                credits_end: Option<f64>,
            }
            let mut a: A = de(v)?;
            let good = |x: &f64| x.is_finite() && (0.0..=1e6).contains(x);
            if a.intro.iter().any(|x| !good(&x.0) || !good(&x.1) || x.1 <= x.0)
                || a.credits.iter().chain(&a.credits_end).any(|x| !good(x))
            {
                return Err(ApiError::bad("Those times don't fit together."));
            }
            let room = {
                let c = app.db.lock();
                let room = media_room(&c, &a.id)?;
                allow(&c, &room, me, |p| p.upload, "edit details")?;
                // The form shows whole seconds. What comes back the same was not touched, and stays exact.
                let old = media_rows(app, &c, me, "m.id=?2", &a.id, 1)?
                    .into_iter()
                    .next()
                    .ok_or(ApiError::bad("That file was removed."))?;
                let near = |x: f64, y: f64| (x - y).abs() < 1.0;
                let intro_same = match (a.intro, old.intro) {
                    (None, None) => true,
                    (Some(x), Some(y)) => near(x.0, y.0) && near(x.1, y.1),
                    _ => false,
                };
                let same = |x: Option<f64>, y: Option<f64>| x == y || x.zip(y).is_some_and(|(x, y)| near(x, y));
                // An older app doesn't know about the end of the credits, and so doesn't send one.
                let credits_same =
                    same(a.credits, old.credits) && (a.credits_end.is_none() || same(a.credits_end, old.marks.credits_end));
                if intro_same {
                    a.intro = old.intro;
                }
                if credits_same {
                    (a.credits, a.credits_end) = (old.credits, old.marks.credits_end);
                }
                c.execute(
                    "UPDATE media SET credits_end=?2, intro_hand=intro_hand OR ?3, intro_sure=iif(?3,NULL,intro_sure), credits_hand=credits_hand OR ?4, credits_sure=iif(?4,NULL,credits_sure) WHERE id=?1",
                    params![a.id, a.credits_end.filter(|e| a.credits.is_some_and(|c| *e > c)), !intro_same, !credits_same],
                )?;
                c.execute(
                    "UPDATE media SET title=?,season=?,episode=?,year=?,intro_a=?,intro_b=?,credits=? WHERE id=?",
                    params![
                        need(&a.title, 200, "Title")?,
                        a.season,
                        a.episode,
                        a.year,
                        a.intro.map(|x| x.0),
                        a.intro.map(|x| x.1),
                        a.credits,
                        a.id
                    ],
                )?;
                room
            };
            app.changed(&room, "media");
            ok()
        }
        // Found by the PC of whoever shared the file. What a person set stays.
        "media.marks" => {
            #[derive(Deserialize)]
            struct Found {
                from: f64,
                to: f64,
                sure: u32,
            }
            #[derive(Deserialize)]
            struct A {
                id: String,
                intro: Option<Found>,
                credits: Option<Found>,
            }
            let a: A = de(v)?;
            let (room, n) = {
                let c = app.db.lock();
                let room = media_room(&c, &a.id)?;
                role(&c, &room, me)?;
                let (by, info): (String, String) =
                    c.query_row("SELECT uploader,info FROM media WHERE id=?", [&a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                if by != me {
                    return Err(ApiError(StatusCode::FORBIDDEN, "Only whoever shared the file can do that.".into()));
                }
                let long = serde_json::from_str::<MediaInfo>(&info).unwrap_or_default().duration;
                let ok = |f: &Found| f.from >= 0.0 && f.to > f.from + 5.0 && f.to <= long + 1.0 && f.sure <= 100;
                if a.intro.iter().chain(&a.credits).any(|f| !ok(f)) {
                    return Err(ApiError::bad("Those times don't fit together."));
                }
                let mut n = 0;
                if let Some(f) = &a.intro {
                    n += c.execute("UPDATE media SET intro_a=?2,intro_b=?3,intro_sure=?4 WHERE id=?1 AND intro_hand=0 AND coalesce(intro_sure,0)<=?4 AND (intro_a IS NOT ?2 OR intro_b IS NOT ?3 OR intro_sure IS NOT ?4)", params![a.id, f.from, f.to, f.sure])?;
                }
                if let Some(f) = &a.credits {
                    // Whatever comes after is worth staying for.
                    let after = (f.to < long - 12.0).then_some(f.to);
                    n += c.execute("UPDATE media SET credits=?2,credits_end=?3,credits_sure=?4 WHERE id=?1 AND credits_hand=0 AND coalesce(credits_sure,0)<=?4 AND (credits IS NOT ?2 OR credits_end IS NOT ?3 OR credits_sure IS NOT ?4)", params![a.id, f.from, after, f.sure])?;
                }
                (room, n)
            };
            if n > 0 {
                app.changed(&room, "media");
            }
            js(json!({"changed": n > 0}))
        }
        "media.remove" => {
            let a: IdArg = de(v)?;
            let (room, ev) = {
                let c = app.db.lock();
                let (room, by): (String, String) =
                    c.query_row("SELECT room,uploader FROM media WHERE id=?", [&a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                if by != me {
                    allow(&c, &room, me, |p| p.delete_media, "remove other people's files")?;
                } else {
                    role(&c, &room, me)?;
                }
                let mut p = playback(&c, &room)?;
                let ev = if p.media.as_deref() == Some(&a.id) {
                    p = Playback { rev: p.rev, host: p.host, ..Default::default() };
                    Some(put_playback(app, &c, &room, &mut p)?)
                } else {
                    None
                };
                c.execute("DELETE FROM media WHERE id=?", [&a.id])?;
                (room, ev)
            };
            if let Some(e) = ev {
                app.broadcast(&room, e);
            }
            app.changed(&room, "media");
            app.changed(&room, "room");
            ok()
        }
        "media.rate" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                stars: u32,
            }
            let a: A = de(v)?;
            let room = {
                let c = app.db.lock();
                let r = media_room(&c, &a.id)?;
                role(&c, &r, me)?;
                c.execute("INSERT OR REPLACE INTO ratings VALUES(?,?,?)", params![a.id, me, a.stars.clamp(1, 5)])?;
                r
            };
            app.changed(&room, "media");
            ok()
        }
        "source.set" => {
            #[derive(Deserialize)]
            struct A {
                hash: String,
                on: bool,
                /// The one entry it is about. Versions before 0.6 leave it out and mean every room they are in.
                media: Option<String>,
            }
            let a: A = de(v)?;
            let rooms: Vec<String> = {
                let c = app.db.lock();
                let mut q = c.prepare(
                    "SELECT m.id,m.room FROM media m JOIN members b ON b.room=m.room AND b.user=? WHERE m.hash=? AND (?3 IS NULL OR m.id=?3)",
                )?;
                let v: Vec<(String, String)> =
                    q.query_map(params![me, a.hash, a.media], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
                if v.is_empty() && a.on {
                    return Err(ApiError::hidden());
                }
                for (id, room) in &v {
                    if a.on {
                        // Only what this person may fetch can be passed on by them.
                        if allow(&c, room, me, |p| p.download, "share this file").is_ok() {
                            c.execute("INSERT OR IGNORE INTO holders VALUES(?,?)", [id, me])?;
                        }
                    } else {
                        c.execute("DELETE FROM holders WHERE media=? AND user=?", [id, me])?;
                    }
                }
                v.into_iter().map(|x| x.1).collect()
            };
            for r in rooms {
                app.changed(&r, "media");
            }
            ok()
        }
        "source.list" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                keep: Option<bool>,
                #[serde(default)]
                done: f64,
                #[serde(default)]
                speed: f64,
            }
            let a: A = de(v)?;
            let t = match ticket(app, me, &a.id, a.keep)? {
                Ok(t) => t.1,
                Err(h) if a.keep.is_none() => return Err(ApiError::bad(h.note())),
                Err(h) => return js(json!({"hold": h.code(), "note": h.note(), "sources": []})),
            };
            let ids = sources(&app.db.lock(), &a.id)?;
            let mut l = app.live.lock();
            if let Some(k) = l.keeping.get_mut(&(a.id.clone(), me.to_string())) {
                (k.done, k.speed) = (a.done.clamp(0.0, 1.0), a.speed.max(0.0));
            }
            let sources: Vec<Source> = ids
                .into_iter()
                .filter(|u| u != me)
                .filter_map(|u| {
                    l.conns
                        .get(&u)
                        .filter(|c| !c.is_empty())
                        .map(|c| Source { endpoint: c.iter().rev().find_map(|x| x.endpoint.clone()), user: u })
                })
                .collect();
            js(json!({"ticket": t, "sources": sources}))
        }
        // Asking to keep a copy. Those who decide, and rooms that don't mind, get a yes at once.
        "dl.ask" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                how: How,
            }
            let a: A = de(v)?;
            let (room, state, title, bosses) = {
                let c = app.db.lock();
                let room = media_room(&c, &a.media)?;
                allow(&c, &room, me, |p| p.download, "stream or download files")?;
                let (r, boss) = (rules(&c, &room)?, decides(&c, &room, &a.media, me)?);
                if !boss && (!r.download || (a.how == How::Progressive && !r.progressive)) {
                    return Err(ApiError::denied(if r.download {
                        "watch while downloading here"
                    } else {
                        "download files here"
                    }));
                }
                let old: Option<(String, i64)> = c
                    .query_row("SELECT state,at FROM grants WHERE media=? AND user=?", [&a.media, me], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .optional()?;
                let state = match old.as_ref().map(|x| (x.0.as_str(), x.1)) {
                    _ if boss => "granted",
                    Some(("paused", _)) => "paused",
                    // A no stands for a while, so nobody can be pestered.
                    Some(("denied", at)) if now_ms() - at < 300_000 => "denied",
                    Some(("granted" | "done", _)) => "granted",
                    _ if !r.approve => "granted",
                    _ => "asked",
                };
                if old.as_ref().is_none_or(|o| o.0 != state) {
                    c.execute(
                        "INSERT INTO grants VALUES(?1,?2,?3,'',?4) ON CONFLICT(media,user) DO UPDATE SET state=?3,at=?4",
                        params![a.media, me, state, now_ms()],
                    )?;
                }
                let title: String = c.query_row("SELECT title FROM media WHERE id=?", [&a.media], |r| r.get(0))?;
                let who: Vec<String> = c
                    .prepare("SELECT user FROM members WHERE room=?")?
                    .query_map([&room], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                let fresh = state == "asked" && old.as_ref().is_none_or(|o| o.0 != "asked");
                let bosses: Vec<String> =
                    who.into_iter().filter(|u| fresh && u != me && decides(&c, &room, &a.media, u).unwrap_or(false)).collect();
                (room, state, title, bosses)
            };
            for b in bosses {
                app.send(&b, &json!({"t":"ask","room":room,"user":me,"media":a.media,"title":title}));
            }
            app.changed(&room, "downloads");
            js(json!({"state": state}))
        }
        "dl.asks" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            role(&c, &a.room, me)?;
            let mut q = c.prepare("SELECT g.user,g.media,g.state,g.at FROM grants g JOIN media m ON m.id=g.media WHERE m.room=? ORDER BY g.at DESC LIMIT 200")?;
            let l: Vec<(String, String, String, i64)> =
                q.query_map([&a.room], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
            let live = app.live.lock().keeping.clone();
            let mut out = vec![];
            for (user, media, state, at) in l {
                if user != me && !decides(&c, &a.room, &media, me)? {
                    continue;
                }
                let k = live.get(&(media.clone(), user.clone())).filter(|k| k.seen.elapsed().as_secs() < 20);
                out.push(Ask {
                    done: k.map_or(0.0, |k| k.done),
                    speed: k.map_or(0.0, |k| k.speed),
                    active: k.is_some() && state == "granted",
                    user,
                    media,
                    state,
                    at,
                });
            }
            js(out)
        }
        "dl.grant" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                user: String,
                state: String,
            }
            let a: A = de(v)?;
            if !["granted", "denied", "paused"].contains(&a.state.as_str()) {
                return Err(ApiError::bad("Unknown answer."));
            }
            let room = {
                let c = app.db.lock();
                let room = media_room(&c, &a.media)?;
                if !decides(&c, &room, &a.media, me)? {
                    return Err(ApiError::denied("decide about downloads here"));
                }
                role(&c, &room, &a.user)?;
                c.execute(
                    "INSERT INTO grants VALUES(?1,?2,?3,?4,?5) ON CONFLICT(media,user) DO UPDATE SET state=?3,by_user=?4,at=?5",
                    params![a.media, a.user, a.state, me, now_ms()],
                )?;
                room
            };
            if a.state != "granted" {
                app.live.lock().keeping.remove(&(a.media.clone(), a.user.clone()));
                cut_off(app, &sources(&app.db.lock(), &a.media)?, &a.user);
            }
            app.send(&a.user, &json!({"t":"grant","media":a.media,"state":a.state}));
            app.changed(&room, "downloads");
            ok()
        }
        // The copy is complete, or was given up. Either way its place is free for someone else.
        "dl.end" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                done: bool,
            }
            let a: A = de(v)?;
            let room = {
                let c = app.db.lock();
                let room = media_room(&c, &a.media)?;
                role(&c, &room, me)?;
                if a.done {
                    c.execute(
                        "UPDATE grants SET state='done',at=? WHERE media=? AND user=? AND state='granted'",
                        params![now_ms(), a.media, me],
                    )?;
                } else {
                    c.execute("DELETE FROM grants WHERE media=? AND user=? AND state='asked'", [&a.media, me])?;
                }
                room
            };
            app.live.lock().keeping.remove(&(a.media, me.to_string()));
            app.changed(&room, "downloads");
            ok()
        }
        // Who is connected and how, for the person whose PC this is.
        "host.people" => {
            let c = app.db.lock();
            if account::admin(&c)? != me {
                return Err(ApiError::denied("see this"));
            }
            type One = (String, Option<String>, Option<Net>, Watching, f64);
            let l: Vec<One> = {
                let live = app.live.lock();
                live.conns
                    .iter()
                    .filter(|x| !x.1.is_empty())
                    .map(|(u, v)| {
                        let room = v.iter().rev().find_map(|x| x.room.clone());
                        let s = room.as_ref().and_then(|r| live.seats.get(&(r.clone(), u.clone()))).cloned().unwrap_or_default();
                        (u.clone(), room, v.iter().rev().find_map(|x| x.net.clone()), s.watch, s.progress)
                    })
                    .collect()
            };
            let mut out = vec![];
            for (u, room, net, watch, progress) in l {
                let media = room.as_ref().and_then(|r| playback(&c, r).ok()).and_then(|p| p.media);
                let film = media.as_ref().and_then(|m| {
                    c.query_row("SELECT title,hash,size,info FROM media WHERE id=?", [m], |r| {
                        let i: MediaInfo = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
                        let kbps = (r.get::<_, i64>(2)? as f64 * 8.0 / 1000.0 / i.duration.max(1.0)).round();
                        let height = i.height.max(i.width * 9 / 16);
                        Ok(json!({"title": r.get::<_, String>(0)?, "hash": r.get::<_, String>(1)?, "height": height, "kbps": kbps}))
                    })
                    .ok()
                });
                out.push(json!({"user": user(app, &c, &u)?, "room": room, "media": media, "film": film, "net": net, "watch": watch, "progress": progress}));
            }
            js(out)
        }
        // A sketch of a film's sound, so a different file of the same film can be recognised.
        "print.get" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            let room = media_room(&c, &a.id)?;
            role(&c, &room, me)?;
            let hash: String = c.query_row("SELECT hash FROM media WHERE id=?", [&a.id], |r| r.get(0))?;
            let d: Option<Vec<u8>> =
                c.query_row("SELECT data FROM media_prints WHERE media=?", [&a.id], |r| r.get(0)).optional()?;
            if d.is_none() {
                let who = sources(&c, &a.id)?;
                drop(c);
                if let Some(u) = who.iter().find(|u| *u != me && app.online(u)) {
                    app.send(u, &json!({"t":"print","media":a.id,"hash":hash}));
                }
            }
            js(d.map(|d| B64S.encode(d)))
        }
        "print.set" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                data: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            media_room(&c, &a.id)?;
            if !sources(&c, &a.id)?.iter().any(|u| u == me) {
                return Err(ApiError::hidden());
            }
            let d = B64S
                .decode(&a.data)
                .ok()
                .filter(|d| (16..=400_000).contains(&d.len()))
                .ok_or_else(|| ApiError::bad("That isn't usable."))?;
            c.execute("INSERT OR IGNORE INTO media_prints VALUES(?,?,?)", params![a.id, d, now_ms()])?;
            ok()
        }

        // ── Subtitles ──────────────────────────────────────────────────────────
        "sub.put" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                lang: String,
                format: String,
                origin: String,
                detail: String,
                flagged: u32,
                cues: u32,
                body: String,
                replace: Option<String>,
                #[serde(default)]
                pieces: Vec<Piece>,
                #[serde(default)]
                shift: f64,
                confidence: Option<u32>,
                part: Option<f64>,
            }
            let a: A = de(v)?;
            let part = a.part.filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 1.0));
            if a.body.len() > 4_000_000
                || a.body.trim().is_empty()
                || !["srt", "ass"].contains(&a.format.as_str())
                || !["embedded", "sidecar", "asr", "translated", "edited", "imported"].contains(&a.origin.as_str())
            {
                return Err(ApiError::bad("Unsupported subtitle file."));
            }
            good_timing(&a.pieces, a.shift)?;
            if !app.limiter.lock().allow(&format!("subs:{me}"), 60.0, 0.5) {
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    "That's a lot of subtitles at once. Try again in a minute.".into(),
                ));
            }
            let hash = crate::sha256_hex(a.body.as_bytes());
            let (lang, detail) = (need(&a.lang, 12, "Language")?, text(&a.detail, 120, "Detail")?);
            let (pieces, shift, sure) = (serde_json::to_string(&a.pieces).unwrap(), a.shift, a.confidence.map(|c| c.min(100)));
            let id = auth::random_id();
            let (room, id) = {
                let c = app.db.lock();
                let room = media_room(&c, &a.media)?;
                let r = allow(&c, &room, me, |p| p.upload, "add subtitles")?;
                has_space(&c, me, a.body.len())?;
                // The same file twice is one track.
                let twin: Option<String> = c
                    .query_row("SELECT id FROM subs WHERE media=? AND hash=? AND lang=?", [&a.media, &hash, &lang], |r| r.get(0))
                    .optional()?;
                if let Some(t) = twin.filter(|t| a.replace.as_ref() != Some(t)) {
                    return js(json!({"id": t, "same": true}));
                }
                let old: Option<(String, String)> = match &a.replace {
                    Some(x) => c
                        .query_row("SELECT by_user,origin FROM subs WHERE id=? AND media=?", [x, &a.media], |r| {
                            Ok((r.get(0)?, r.get(1)?))
                        })
                        .optional()?,
                    None => None,
                };
                match (old, a.replace) {
                    // Keeps its id, so everyone who chose this track simply sees the new text.
                    (Some((by, was)), Some(x)) => {
                        let made = |o: &str| matches!(o, "asr" | "translated");
                        // Making a track again never overwrites one that a person added or corrected.
                        if made(&a.origin) != made(&was) || !(made(&was) || by == me || r >= Role::Moderator) {
                            return Err(ApiError::denied("replace subtitles that someone else added"));
                        }
                        c.execute("UPDATE subs SET lang=?,format=?,origin=?,detail=?,flagged=?,cues=?,body=?,hash=?,by_user=?,pieces=?,shift=?,confidence=?,part=?,rev=rev+1 WHERE id=?",
                            params![lang, a.format, a.origin, detail, a.flagged, a.cues, a.body, hash, me, pieces, shift, sure, part, x])?;
                        (room, x)
                    }
                    _ => {
                        let n: u32 = c.query_row("SELECT count(*) FROM subs WHERE media=?", [&a.media], |r| r.get(0))?;
                        if n >= 40 {
                            return Err(ApiError::bad("This video already has 40 subtitle tracks. Remove one first."));
                        }
                        c.execute("INSERT INTO subs(id,media,lang,format,origin,detail,flagged,cues,body,created,hash,by_user,pieces,shift,confidence,part) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                            params![id, a.media, lang, a.format, a.origin, detail, a.flagged, a.cues, a.body, now_ms(), hash, me, pieces, shift, sure, part])?;
                        (room, id)
                    }
                }
            };
            app.changed(&room, "media");
            js(json!({"id": id, "part": part}))
        }
        // Timing for the whole room. Only what is sent changes; an empty list of pieces is the original timing.
        "sub.time" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                pieces: Option<Vec<Piece>>,
                shift: Option<f64>,
                confidence: Option<u32>,
            }
            let a: A = de(v)?;
            good_timing(a.pieces.as_deref().unwrap_or(&[]), a.shift.unwrap_or(0.0))?;
            let room = {
                let c = app.db.lock();
                let m: String = c.query_row("SELECT media FROM subs WHERE id=?", [&a.id], |r| r.get(0))?;
                let room = media_room(&c, &m)?;
                allow(&c, &room, me, |p| p.upload, "change subtitle timing for everyone")?;
                if let Some(p) = &a.pieces {
                    let sure = a.confidence.map(|c| c.min(100));
                    c.execute(
                        "UPDATE subs SET pieces=?,confidence=? WHERE id=?",
                        params![serde_json::to_string(p).unwrap(), sure, a.id],
                    )?;
                }
                if let Some(s) = a.shift {
                    c.execute("UPDATE subs SET shift=? WHERE id=?", params![s, a.id])?;
                }
                room
            };
            app.changed(&room, "media");
            ok()
        }
        "sub.get" => {
            let a: IdArg = de(v)?;
            let c = app.db.lock();
            let (m, f, b, l): (String, String, String, String) =
                c.query_row("SELECT media,format,body,lang FROM subs WHERE id=?", [&a.id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?;
            role(&c, &media_room(&c, &m)?, me)?;
            js(json!({"format": f, "body": b, "lang": l, "media": m}))
        }
        "sub.remove" => {
            let a: IdArg = de(v)?;
            let room = {
                let c = app.db.lock();
                let m: String = c.query_row("SELECT media FROM subs WHERE id=?", [&a.id], |r| r.get(0))?;
                let room = media_room(&c, &m)?;
                allow(&c, &room, me, |p| p.upload, "remove subtitles")?;
                c.execute("DELETE FROM subs WHERE id=?", [&a.id])?;
                room
            };
            app.changed(&room, "media");
            ok()
        }

        // ── Playback authority and queue ───────────────────────────────────────
        "play" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                action: String,
                media: Option<String>,
                position: Option<f64>,
                speed: Option<f64>,
                expect_rev: Option<u64>,
            }
            let a: A = de(v)?;
            let ev = {
                let c = app.db.lock();
                let mut p = playback(&c, &a.room)?;
                let need = |f: fn(&Perms) -> Role, w: &str| allow(&c, &a.room, me, f, w);
                role(&c, &a.room, me)?;
                // Two people pressing "next" together must advance once.
                if a.expect_rev.is_some_and(|r| r != p.rev) {
                    return js(p);
                }
                let (now, wait, lead) = (steady_ms(), rules(&c, &a.room)?.wait_ready, lead(app, &a.room));
                match a.action.as_str() {
                    "load" => {
                        need(|p| p.play, "start playback")?;
                        let m = a.media.ok_or_else(|| ApiError::bad("Choose something to play."))?;
                        if media_room(&c, &m)? != a.room {
                            return Err(ApiError::hidden());
                        }
                        let title: String = c.query_row("SELECT title FROM media WHERE id=?", [&m], |r| r.get(0))?;
                        load(app, &a.room, &mut p, m, me, now + if wait { 0 } else { COUNTDOWN }, wait);
                        p.position = a.position.unwrap_or(0.0).max(0.0);
                        activity(&c, &a.room, me, &format!("started {title}"))?;
                    }
                    "play" => {
                        need(|p| p.play, "start playback")?;
                        if p.media.is_none() {
                            return Err(ApiError::bad("Choose something to play."));
                        }
                        if p.lobby {
                            // Started by hand: whoever isn't ready joins at the right place when they are.
                            p.at = now;
                            begin(&mut p, ready_now(app, &a.room), lead, true);
                        } else if p.paused && !p.starters.is_empty() {
                            // The countdown was stopped; it runs again from the top.
                            p.at = now;
                            let hand = p.by_hand;
                            begin(&mut p, ready_now(app, &a.room), lead, hand);
                        } else if p.paused {
                            p.paused = false;
                            p.at = now + lead;
                        }
                        p.holding.clear();
                    }
                    "pause" => {
                        need(|p| p.pause, "pause")?;
                        p.lobby = false;
                        if !p.paused {
                            // Remembered only while it hasn't begun, so that Play counts down again.
                            if !counting(&p, now) {
                                p.starters.clear();
                            }
                            rebase(&mut p, now);
                            if let Some(x) = a.position
                                && (x - p.position).abs() < 1.0
                            {
                                p.position = x;
                            }
                            p.paused = true;
                            p.holding.clear();
                        }
                    }
                    "seek" => {
                        need(|p| p.seek, "seek")?;
                        let x = a.position.filter(|x| x.is_finite()).ok_or_else(|| ApiError::bad("Missing position."))?;
                        p.position = x.max(0.0);
                        p.at = if p.paused {
                            now
                        } else if counting(&p, now) {
                            p.at.max(now + lead)
                        } else {
                            now + lead
                        };
                        p.holding.clear();
                    }
                    "speed" => {
                        need(|p| p.play, "change speed")?;
                        rebase(&mut p, now);
                        p.speed = a.speed.filter(|x| x.is_finite()).unwrap_or(1.0).clamp(0.25, 3.0);
                    }
                    "stop" => {
                        need(|p| p.play, "stop playback")?;
                        p = Playback { rev: p.rev, host: p.host, ..Default::default() };
                    }
                    "next" | "ended" => {
                        let auto: bool = c.query_row("SELECT autoplay FROM rooms WHERE id=?", [&a.room], |r| r.get(0))?;
                        let ended = a.action == "ended";
                        // "ended" is a report, not a control: believe it only near the real end.
                        if ended {
                            let d = p
                                .media
                                .as_ref()
                                .and_then(|m| {
                                    c.query_row("SELECT info FROM media WHERE id=?", [m], |r| r.get::<_, String>(0)).ok()
                                })
                                .and_then(|s| serde_json::from_str::<MediaInfo>(&s).ok())
                                .map_or(0.0, |i| i.duration);
                            if expected(&p, now as f64) < d - 15.0 {
                                return js(p);
                            }
                        } else {
                            need(|p| p.queue, "skip")?;
                        }
                        let mut q = queue(&c, &a.room)?;
                        if let Some(cur) = &p.media {
                            q.retain(|x| x != cur);
                        }
                        if q.is_empty() || (ended && !auto) {
                            rebase(&mut p, now);
                            p.paused = true;
                            p.holding.clear();
                        } else {
                            let m = q.remove(0);
                            load(
                                app,
                                &a.room,
                                &mut p,
                                m,
                                me,
                                now + if ended {
                                    NEXT
                                } else if wait {
                                    0
                                } else {
                                    COUNTDOWN
                                },
                                wait,
                            );
                        }
                        write_queue(&c, &a.room, &q)?;
                    }
                    "host" => {
                        let u = a.media.ok_or_else(ApiError::hidden)?;
                        if p.host.as_deref() != Some(me) {
                            need(|p| p.manage, "choose the host")?;
                        }
                        role(&c, &a.room, &u)?;
                        p.host = Some(u);
                    }
                    _ => return Err(ApiError::bad("Unknown action.")),
                }
                if a.action == "load" {
                    let mut q = queue(&c, &a.room)?;
                    q.retain(|x| Some(x) != p.media.as_ref());
                    write_queue(&c, &a.room, &q)?;
                }
                put_playback(app, &c, &a.room, &mut p)?
            };
            app.broadcast(&a.room, ev.clone());
            if matches!(a.action.as_str(), "load" | "next" | "ended") {
                app.changed(&a.room, "room");
            }
            Ok(ev["playback"].clone())
        }
        "queue.set" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                media: Vec<String>,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                allow(&c, &a.room, me, |p| p.queue, "change the queue")?;
                write_queue(&c, &a.room, &a.media)?;
            }
            app.changed(&a.room, "room");
            ok()
        }

        // ── Chat ───────────────────────────────────────────────────────────────
        "chat.send" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                #[serde(default)]
                text: String,
                reply_to: Option<String>,
                media_time: Option<f64>,
                media: Option<String>,
                image: Option<String>,
                attachment: Option<String>,
            }
            let a: A = de(v)?;
            let (t, img) = (text(&a.text, 4000, "Messages")?, picture(a.image, 2_000_000)?);
            if t.is_empty() && img.is_none() && a.attachment.is_none() {
                return Err(ApiError::bad("Write something first."));
            }
            let short = |x: &Option<String>| x.as_ref().is_none_or(|x| x.len() <= 64);
            if !short(&a.reply_to) || !short(&a.media) || !short(&a.attachment) {
                return Err(ApiError::bad("Invalid request."));
            }
            if img.is_some() && !app.limiter.lock().allow(&format!("pictures:{me}"), 20.0, 0.2) {
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    "That's a lot of pictures at once. Try again in a minute.".into(),
                ));
            }
            if !app.limiter.lock().allow(&format!("chat:{me}"), 60.0, 1.0) {
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    "That's a lot of messages at once. Try again in a moment.".into(),
                ));
            }
            let id = auth::random_id();
            let m = {
                let c = app.db.lock();
                role(&c, &a.room, me)?;
                has_space(&c, me, t.len() + img.as_ref().map_or(0, |i| i.len()))?;
                c.execute("INSERT INTO messages(id,room,author,text,reply_to,media_time,media,image,attachment,created) VALUES(?,?,?,?,?,?,?,?,?,?)", params![id, a.room, me, t, a.reply_to, a.media_time, a.media, img, a.attachment, now_ms()])?;
                c.execute("UPDATE members SET read_at=? WHERE room=? AND user=?", params![now_ms(), a.room, me])?;
                messages(app, &c, "id=?", &[&id])?.remove(0)
            };
            app.broadcast(&a.room, json!({"t":"message","room":a.room,"message":m}));
            js(m)
        }
        "chat.list" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                before: Option<i64>,
                search: Option<String>,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            role(&c, &a.room, me)?;
            let like =
                format!("%{}%", a.search.unwrap_or_default().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            js(messages(
                app,
                &c,
                "room=? AND created<? AND text LIKE ? ESCAPE '\\'",
                &[&a.room, &a.before.unwrap_or(i64::MAX), &like],
            )?)
        }
        "chat.edit" | "chat.remove" | "chat.react" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                #[serde(default)]
                text: String,
                #[serde(default)]
                emoji: String,
            }
            let a: A = de(v)?;
            let (room, ev) = {
                let c = app.db.lock();
                let (room, by): (String, String) =
                    c.query_row("SELECT room,author FROM messages WHERE id=?", [&a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                let r = role(&c, &room, me)?;
                match method {
                    "chat.remove" => {
                        if by != me && r < Role::Moderator {
                            return Err(ApiError::denied("delete other people's messages"));
                        }
                        c.execute("DELETE FROM messages WHERE id=?", [&a.id])?;
                        (room.clone(), json!({"t":"unsend","room":room,"id":a.id}))
                    }
                    m => {
                        if m == "chat.edit" {
                            if by != me {
                                return Err(ApiError::denied("edit other people's messages"));
                            }
                            c.execute(
                                "UPDATE messages SET text=?,edited=1 WHERE id=?",
                                [&need(&a.text, 4000, "Messages")?, &a.id],
                            )?;
                        } else {
                            if a.emoji.is_empty() || a.emoji.chars().count() > 8 {
                                return Err(ApiError::bad("Unknown reaction."));
                            }
                            if c.execute("DELETE FROM reactions WHERE message=? AND user=? AND emoji=?", [&a.id, me, &a.emoji])?
                                == 0
                            {
                                c.execute("INSERT INTO reactions VALUES(?,?,?)", [&a.id, me, &a.emoji])?;
                            }
                        }
                        (
                            room.clone(),
                            json!({"t":"message","room":room,"message":messages(app, &c, "id=?", &[&a.id])?.remove(0)}),
                        )
                    }
                }
            };
            app.broadcast(&room, ev);
            ok()
        }
        "chat.read" => {
            let a: RoomArg = de(v)?;
            app.db.lock().execute("UPDATE members SET read_at=? WHERE room=? AND user=?", params![now_ms(), a.room, me])?;
            ok()
        }

        // ── Watchlist, history, schedule ───────────────────────────────────────
        "watch.list" => {
            let a: RoomArg = de(v)?;
            let c = app.db.lock();
            role(&c, &a.room, me)?;
            let mut q = c.prepare("SELECT id,title,kind,genre,year,minutes,note,added_by,watched FROM watchlist WHERE room=? ORDER BY watched,(SELECT count(*) FROM votes WHERE item=watchlist.id) DESC,created")?;
            let mut items: Vec<WatchItem> = q
                .query_map([&a.room], |r| {
                    Ok(WatchItem {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        kind: r.get(2)?,
                        genre: r.get(3)?,
                        year: r.get(4)?,
                        minutes: r.get(5)?,
                        note: r.get(6)?,
                        added_by: r.get(7)?,
                        watched: r.get(8)?,
                        votes: vec![],
                    })
                })?
                .collect::<Result<_, _>>()?;
            let mut vq = c.prepare("SELECT user FROM votes WHERE item=?")?;
            for i in &mut items {
                i.votes = vq.query_map([&i.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            }
            js(items)
        }
        "watch.add" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                title: String,
                kind: String,
                #[serde(default)]
                genre: String,
                year: Option<u32>,
                minutes: Option<u32>,
                #[serde(default)]
                note: String,
            }
            let a: A = de(v)?;
            let id = auth::random_id();
            {
                let c = app.db.lock();
                role(&c, &a.room, me)?;
                room_for_more(&c, "watchlist", &a.room)?;
                let kind = if ["movie", "tv", "anime"].contains(&a.kind.as_str()) { a.kind } else { "movie".into() };
                c.execute(
                    "INSERT INTO watchlist VALUES(?,?,?,?,?,?,?,?,?,0,?)",
                    params![
                        id,
                        a.room,
                        need(&a.title, 200, "Title")?,
                        kind,
                        text(&a.genre, 40, "Genre")?,
                        a.year,
                        a.minutes,
                        text(&a.note, 300, "Note")?,
                        me,
                        now_ms()
                    ],
                )?;
                c.execute("INSERT INTO votes VALUES(?,?)", [&id, me])?;
            }
            app.changed(&a.room, "watchlist");
            js(json!({"id": id}))
        }
        "watch.vote" | "watch.done" | "watch.remove" => {
            let a: IdArg = de(v)?;
            let room = {
                let c = app.db.lock();
                let (room, by): (String, String) =
                    c.query_row("SELECT room,added_by FROM watchlist WHERE id=?", [&a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                let r = role(&c, &room, me)?;
                match method {
                    "watch.vote" => {
                        if c.execute("DELETE FROM votes WHERE item=? AND user=?", [&a.id, me])? == 0 {
                            c.execute("INSERT INTO votes VALUES(?,?)", [&a.id, me])?;
                        }
                    }
                    "watch.done" => {
                        c.execute("UPDATE watchlist SET watched=1-watched WHERE id=?", [&a.id])?;
                    }
                    _ => {
                        if by != me && r < Role::Moderator {
                            return Err(ApiError::denied("remove other people's suggestions"));
                        }
                        c.execute("DELETE FROM watchlist WHERE id=?", [&a.id])?;
                    }
                }
                room
            };
            app.changed(&room, "watchlist");
            ok()
        }
        "watch.picked" => {
            // everyone sees the same roulette result
            let a: IdArg = de(v)?;
            let (room, title): (String, String) = {
                let c = app.db.lock();
                let x: (String, String) =
                    c.query_row("SELECT room,title FROM watchlist WHERE id=?", [&a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                role(&c, &x.0, me)?;
                x
            };
            app.broadcast(&room, json!({"t":"roulette","room":room,"by":me,"id":a.id,"title":title}));
            ok()
        }
        "party.list" => {
            let c = app.db.lock();
            let mut q = c.prepare("SELECT p.id,p.room,r.name,p.title,p.at FROM parties p JOIN rooms r ON r.id=p.room JOIN members m ON m.room=p.room AND m.user=? WHERE p.at>? ORDER BY p.at")?;
            js(q.query_map(params![me, now_ms() - 3_600_000], |r| {
                Ok(Party { id: r.get(0)?, room: r.get(1)?, room_name: r.get(2)?, title: r.get(3)?, at: r.get(4)? })
            })?
            .collect::<Result<Vec<_>, _>>()?)
        }
        "party.add" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                title: String,
                at: i64,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                allow(&c, &a.room, me, |p| p.play, "schedule a watch party")?;
                if a.at < now_ms() {
                    return Err(ApiError::bad("Pick a time in the future."));
                }
                room_for_more(&c, "parties", &a.room)?;
                c.execute(
                    "INSERT INTO parties VALUES(?,?,?,?)",
                    params![auth::random_id(), a.room, need(&a.title, 120, "Title")?, a.at],
                )?;
            }
            app.changed(&a.room, "parties");
            ok()
        }
        "party.remove" => {
            let a: IdArg = de(v)?;
            let room: String = {
                let c = app.db.lock();
                let r: String = c.query_row("SELECT room FROM parties WHERE id=?", [&a.id], |r| r.get(0))?;
                allow(&c, &r, me, |p| p.play, "cancel a watch party")?;
                c.execute("DELETE FROM parties WHERE id=?", [&a.id])?;
                r
            };
            app.changed(&room, "parties");
            ok()
        }
        "history.add" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                seconds: f64,
                position: f64,
                completed: bool,
                /// Watched alone, outside the room; versions before 0.5 don't say.
                #[serde(default)]
                solo: bool,
                /// When it was watched, for time spent away from the host.
                at: Option<i64>,
            }
            let a: A = de(v)?;
            if !a.seconds.is_finite() || !a.position.is_finite() {
                return Err(ApiError::bad("That time isn't valid."));
            }
            let mut g = app.db.lock();
            let c = g.transaction()?;
            let room = media_room(&c, &a.media)?;
            role(&c, &room, me)?;
            let s = a.seconds.clamp(0.0, 120.0);
            let tog = if a.solo || in_room(app, &room, me).is_empty() { 0.0 } else { s };
            let before: bool = c
                .query_row("SELECT completed FROM history WHERE user=? AND room=? AND media=?", [me, &room, &a.media], |r| {
                    r.get(0)
                })
                .optional()?
                .unwrap_or(false);
            c.execute("INSERT INTO history VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(user,room,media) DO UPDATE SET seconds=seconds+?4,together=together+?5,position=?6,completed=max(completed,?7),last=?8", params![me, room, a.media, s, tog, a.position, a.completed, now_ms()])?;
            let now = now_ms();
            let at = if a.solo { a.at.unwrap_or(now).clamp(now - 400 * 86_400_000, now) } else { now };
            crate::together::record(
                &c,
                &crate::together::Report {
                    user: me,
                    room: &room,
                    media: &a.media,
                    solo: a.solo,
                    at,
                    seconds: s,
                    position: a.position.max(0.0),
                    completed: a.completed,
                },
            )?;
            c.commit()?;
            drop(g);
            if a.completed && !before {
                app.send(me, &json!({"t":"finished","media":a.media,"room":room}));
            }
            ok()
        }
        "history.list" => {
            let c = app.db.lock();
            let mut q = c.prepare("SELECT h.media,h.room,r.name,m.title,m.season,m.episode,m.info,h.seconds,h.together,h.position,h.completed,h.last,h.first,m.name FROM history h JOIN media m ON m.id=h.media JOIN rooms r ON r.id=h.room WHERE h.user=? ORDER BY h.last DESC LIMIT 500")?;
            js(q.query_map([me], |r| Ok(json!({"media": r.get::<_, String>(0)?, "room": r.get::<_, String>(1)?, "room_name": r.get::<_, String>(2)?, "title": r.get::<_, String>(3)?, "season": r.get::<_, Option<u32>>(4)?, "episode": r.get::<_, Option<u32>>(5)?,
                "duration": serde_json::from_str::<MediaInfo>(&r.get::<_, String>(6)?).unwrap_or_default().duration, "seconds": r.get::<_, f64>(7)?, "together": r.get::<_, f64>(8)?, "position": r.get::<_, f64>(9)?, "completed": r.get::<_, bool>(10)?, "last": r.get::<_, i64>(11)?, "first": r.get::<_, i64>(12)?})))?.collect::<Result<Vec<_>, _>>()?)
        }
        "history.clear" => {
            let mut g = app.db.lock();
            let c = g.transaction()?;
            c.execute("DELETE FROM history WHERE user=?", [me])?;
            crate::together::forget_all(&c, me)?;
            c.commit()?;
            ok()
        }
        "lib.wrapped" => crate::wrapped::wrapped(app, me, v),
        m if m.starts_with("group.") => crate::together::call(app, me, m, v),
        m if m.starts_with("lib.") => crate::library::call(app, me, m, v),
        _ => Err(ApiError(StatusCode::NOT_FOUND, format!("Unknown method {method}."))),
    }
}

fn good_timing(p: &[Piece], shift: f64) -> R<()> {
    let ok = p.len() <= 300
        && p.iter().all(|p| p.from.is_finite() && (0.5..=2.0).contains(&p.scale) && p.offset.abs() <= 36_000.0)
        && shift.abs() <= 3600.0;
    if ok { Ok(()) } else { Err(ApiError::bad("That timing isn't valid.")) }
}
fn enter_room(c: &Connection, room: &str, user: &str) -> R<()> {
    c.execute(
        "INSERT OR IGNORE INTO members(room,user,role,joined,read_at) VALUES(?,?,'member',?,?)",
        params![room, user, now_ms(), now_ms()],
    )?;
    c.execute("DELETE FROM knocks WHERE room=? AND user=?", [room, user])?;
    activity(c, room, user, "joined")
}
/// What one person may keep in this PC's database: far more than anyone shares, far less than a full disk.
const SHARE: i64 = 1 << 30;
fn has_space(c: &Connection, me: &str, more: usize) -> R<()> {
    let n: i64 = c.query_row(
        "SELECT (SELECT coalesce(sum(length(manifest)+coalesce(length(thumb),0)+length(info)),0) FROM media WHERE uploader=?1)
              + (SELECT coalesce(sum(length(jpeg)),0) FROM media_frames WHERE media IN (SELECT id FROM media WHERE uploader=?1))
              + (SELECT coalesce(sum(length(cast(image AS BLOB))),0)+coalesce(sum(length(cast(text AS BLOB))),0)+count(*)*200 FROM messages WHERE author=?1)
              + (SELECT coalesce(sum(length(cast(body AS BLOB))),0) FROM subs WHERE by_user=?1)",
        [me],
        |r| r.get(0),
    )?;
    if n + more as i64 > SHARE {
        return Err(ApiError::bad("You've used all the space you have on the host's PC. Remove some files or pictures first."));
    }
    Ok(())
}
/// Short lists stay short enough to read, and to keep.
fn room_for_more(c: &Connection, table: &'static str, room: &str) -> R<()> {
    let n: i64 = c.query_row(&format!("SELECT count(*) FROM {table} WHERE room=?"), [room], |r| r.get(0))?;
    if n >= 1000 { Err(ApiError::bad("This list is full. Remove something first.")) } else { Ok(()) }
}
/// Tells the PCs that send films to stop sending to this person now, instead of when a ticket runs out. Whoever still
/// has a right to something asks again and gets a new ticket.
fn cut_off(app: &App, holders: &[String], user: &str) {
    let ev = json!({"t":"cut","user":user,"at":now_ms()});
    for h in holders.iter().filter(|h| *h != user) {
        app.send(h, &ev);
    }
    // Relays run through this PC, so they end here.
    app.live.lock().flows.retain(|_, f| f.0 != user);
}
/// The same in every room they are in.
pub fn cut_everywhere(app: &App, user: &str) -> R<()> {
    let l: Vec<String> = {
        let c = app.db.lock();
        let mut q = c.prepare_cached(
            "SELECT DISTINCT h.user FROM holders h JOIN media m ON m.id=h.media JOIN members b ON b.room=m.room AND b.user=?",
        )?;
        q.query_map([user], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    cut_off(app, &l, user);
    Ok(())
}
/// Everyone who sends files in a room.
fn room_holders(c: &Connection, room: &str) -> R<Vec<String>> {
    let mut q = c.prepare_cached("SELECT DISTINCT h.user FROM holders h JOIN media m ON m.id=h.media WHERE m.room=?")?;
    let v = q.query_map([room], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v)
}
pub fn remove_member(app: &App, room: &str, user: &str) -> R<()> {
    let holders = {
        let c = app.db.lock();
        c.execute("DELETE FROM members WHERE room=? AND user=?", [room, user])?;
        // Links they handed out go with them, and so does a yes to keep a copy.
        c.execute("DELETE FROM invites WHERE room=? AND by=?", [room, user])?;
        c.execute("DELETE FROM grants WHERE user=? AND media IN (SELECT id FROM media WHERE room=?)", [user, room])?;
        room_holders(&c, room)?
    };
    cut_off(app, &holders, user);
    // Tell the removed person too, and evict their open windows from the room.
    app.send(user, &json!({"t":"changed","room":room,"part":"deleted"}));
    if let Some(v) = app.live.lock().conns.get_mut(user) {
        for c in v {
            if c.room.as_deref() == Some(room) {
                c.room = None;
            }
        }
    }
    left_room(app, user, room, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth;
    fn app() -> App {
        crate::test_app()
    }
    fn from(ip: &str, here: bool) -> account::From {
        account::From { ip: ip.parse().unwrap(), here }
    }
    fn login(a: &App, v: Value) -> R<Value> {
        account::login(a, &from("192.168.1.9", false), v)
    }
    fn reg(a: &App, n: &str, code: &str) -> R<String> {
        register(a, &from("127.0.0.1", false), json!({"username": n, "display_name": n, "password": "long enough", "code": code}))
            .map(|v| v["user"].as_str().unwrap().into())
    }
    fn setup() -> (App, String, String, String) {
        let a = app();
        let own = reg(&a, "owner", "SETUP").unwrap();
        // Tests about something else let people straight in.
        let room = call(&a, &own, "room.create", json!({"name": "R", "ask": false})).unwrap()["id"].as_str().unwrap().to_string();
        let code = call(&a, &own, "invite.create", json!({"room": room})).unwrap()["code"].as_str().unwrap().to_string();
        let m = reg(&a, "member", &code).unwrap();
        call(&a, &m, "room.join", json!({"code": code})).unwrap();
        (a, own, m, room)
    }
    fn media(a: &App, who: &str, room: &str, h: char, dur: f64) -> String {
        call(a, who, "media.add", json!({"room": room, "hash": h.to_string().repeat(64), "size": 10, "name": "a.mkv", "kind": "video", "title": "A", "info": {"duration": dur}, "manifest": B64S.encode([0u8; 32])})).unwrap()["id"].as_str().unwrap().into()
    }

    #[test]
    fn registration_needs_an_invitation() {
        let (a, own, _, room) = setup();
        assert!(reg(&a, "again", "SETUP").is_err(), "the setup code works once");
        assert!(reg(&a, "nobody", "AAAA-AAAA").is_err());
        let c = call(&a, &own, "invite.create", json!({"room": room, "hours": 1, "uses": 1})).unwrap()["code"]
            .as_str()
            .unwrap()
            .to_string();
        a.db.lock().execute("UPDATE invites SET expires=? WHERE code=?", params![now_ms() - 1, c]).unwrap();
        assert!(reg(&a, "tardy", &c).is_err(), "expired");
        assert!(reg(&a, "bad name!", "x").is_err());
        assert!(login(&a, json!({"username": "member", "password": "wrong password"})).is_err());
        assert!(login(&a, json!({"username": "MEMBER", "password": "long enough"})).is_ok(), "usernames ignore case");
    }
    fn title(a: &App, id: &str, kind: &str, series: bool, doc: Value) {
        a.db.lock()
            .execute(
                "INSERT INTO titles(id,kind,series,title,norm,norm_original,genres,doc,source,fetched) VALUES(?,?,?,?,'','',?,?,'local',1)",
                params![id, kind, series, doc["card"]["title"].as_str(), doc["card"]["genres"].to_string(), doc.to_string()],
            )
            .unwrap();
        a.db.lock().execute("INSERT INTO title_ids VALUES(?1,?1)", [id]).unwrap();
    }
    #[allow(clippy::too_many_arguments)]
    fn watched(a: &App, who: &str, room: &str, media: &str, at: i64, from: f64, minutes: f64, done: bool) {
        let (c, n) = (a.db.lock(), (minutes * 2.0) as i64);
        for i in 1..=n {
            let r = crate::together::Report {
                user: who,
                room,
                media,
                solo: false,
                at: at + i * 30_000,
                seconds: 30.0,
                position: from + i as f64 * 30.0,
                completed: done && i == n,
            };
            crate::together::record(&c, &r).unwrap();
        }
    }
    /// Reports from several people arrive interleaved, as they do in a room.
    fn evening(a: &App, who: &[&str], room: &str, media: &str, at: i64, minutes: i64, done: bool) {
        for i in 0..minutes {
            for (k, u) in who.iter().enumerate() {
                watched(a, u, room, media, at + i * 60_000 + k as i64, i as f64 * 60.0, 1.0, done && i == minutes - 1);
            }
        }
    }
    const HOUR: i64 = 3_600_000;

    #[test]
    fn sittings_are_counted_once() {
        let (a, own, m, room) = setup();
        let id = media(&a, &own, &room, 'a', 6000.0);
        let t0 = now_ms() - 40 * HOUR;
        let list = |u: &str| call(&a, u, "group.list", json!({})).unwrap();
        evening(&a, &[&own, &m], &room, &id, t0, 20, false);
        // One of them drops out for an hour and comes back: still the same evening.
        watched(&a, &m, &room, &id, t0 + 80 * 60_000, 1200.0, 5.0, false);
        let l = list(&own);
        assert_eq!(l["total"], 1, "{l}");
        assert_eq!(l["items"][0]["people"].as_array().unwrap().len(), 2);
        assert!((l["items"][0]["seconds"].as_f64().unwrap() - 1200.0).abs() < 5.0, "{l}");
        // The same person playing on a second PC doesn't double their time.
        for i in 0..20 {
            for late in [0, 9_000] {
                watched(&a, &own, &room, &id, t0 + 90 * 60_000 + i * 30_000 + late, 1500.0 + i as f64 * 30.0, 0.5, false);
            }
        }
        let s = list(&own)["items"][0]["seconds"].as_f64().unwrap();
        assert!((1790.0..1845.0).contains(&s), "{s}");
        // Finished, then started again the same night: a rewatch, so a second record, and a straggling report stays in the first.
        evening(&a, &[&own, &m], &room, &id, t0 + 102 * 60_000, 100, true);
        let again = t0 + 203 * 60_000;
        watched(&a, &own, &room, &id, again, 0.0, 1.0, false);
        watched(&a, &m, &room, &id, again + 1000, 5970.0, 0.5, true);
        for i in 1..5 {
            watched(&a, &m, &room, &id, again + i * 60_000, i as f64 * 60.0, 1.0, false);
            watched(&a, &own, &room, &id, again + i * 60_000, i as f64 * 60.0, 1.0, false);
        }
        let l = list(&m);
        assert_eq!(l["total"], 2, "{l}");
        assert_eq!(l["items"][0]["people"][0]["completed"], false, "{l}");
        // The next day is another evening.
        evening(&a, &[&own, &m], &room, &id, t0 + 27 * HOUR, 5, false);
        assert_eq!(list(&own)["total"], 3);
        // Watching the same film in the same room at different times isn't watching together.
        let b = media(&a, &own, &room, 'b', 6000.0);
        watched(&a, &own, &room, &b, t0, 0.0, 20.0, false);
        watched(&a, &m, &room, &b, t0 + HOUR, 0.0, 20.0, false);
        assert_eq!(list(&own)["total"], 3);
        // Records outlive the file and the room.
        call(&a, &own, "media.remove", json!({"id": id})).unwrap();
        a.db.lock().execute("DELETE FROM rooms WHERE id=?", [&room]).unwrap();
        assert_eq!(list(&own)["total"], 3);
    }

    #[test]
    fn group_history_keeps_what_people_keep_private() {
        let (a, own, m, room) = setup();
        let code = call(&a, &own, "invite.create", json!({"room": room})).unwrap()["code"].as_str().unwrap().to_string();
        let absent = reg(&a, "absent", &code).unwrap();
        call(&a, &absent, "room.join", json!({"code": code})).unwrap();
        let far = reg(&a, "outsider", &code).unwrap();
        a.db.lock().execute("DELETE FROM members WHERE user=?", [&far]).unwrap();
        let id = media(&a, &own, &room, 'a', 600.0);
        title(
            &a,
            "t1",
            "movie",
            false,
            json!({"card": {"key": "t1", "kind": "movie", "series": false, "title": "Film", "genres": ["Drama"]}}),
        );
        a.db.lock().execute("INSERT INTO media_titles VALUES(?,'t1',1)", [&id]).unwrap();
        evening(&a, &[&own, &m], &room, &id, now_ms() - 5 * HOUR, 10, true);
        let play = call(&a, &own, "group.list", json!({})).unwrap()["items"][0].clone();
        let pid = play["id"].clone();
        assert_eq!((&play["average"], &play["card"]["title"]), (&json!(null), &json!("Film")), "nothing rates itself");
        let lib: i64 = a.db.lock().query_row("SELECT count(*) FROM library", [], |r| r.get(0)).unwrap();
        assert_eq!(lib, 0, "watching never writes a rating");

        let save = |u: &str, v: Value| crate::library::save(&a, u, "t1", &v).unwrap();
        save(&own, json!({"rating": 9, "review": "Loved it", "visibility": "friends"}));
        save(&m, json!({"rating": 3, "review": "My secret", "visibility": "private"}));
        let g = call(&a, &own, "group.get", json!({"id": pid})).unwrap();
        assert!(!g.to_string().contains("secret") && g["play"]["average"] == 9.0, "{g}");
        let g = call(&a, &m, "group.get", json!({"id": pid})).unwrap();
        assert!(g.to_string().contains("secret") && g["play"]["average"] == 6.0, "{g}");
        save(&m, json!({"visibility": "friends"}));
        let s = call(&a, &own, "group.stats", json!({})).unwrap();
        assert_eq!(
            (&s["best"][0]["average"], &s["split"][0]["gap"], &s["between"][0]["gap"]),
            (&json!(6.0), &json!(6), &json!(6.0))
        );
        assert_eq!((&s["spread"][2], &s["spread"][8], &s["sessions"]), (&json!(1), &json!(1), &json!(1)));

        // Someone in the room who wasn't there, and someone outside it, learn nothing.
        for u in [&absent, &far] {
            assert_eq!(call(&a, u, "group.list", json!({})).unwrap()["all"], 0);
            assert_eq!(call(&a, u, "group.stats", json!({})).unwrap()["sessions"], 0);
            assert_eq!(call(&a, u, "group.get", json!({"id": pid})).unwrap_err().0, StatusCode::NOT_FOUND);
            assert_eq!(call(&a, u, "group.leave", json!({"id": pid})).unwrap_err().0, StatusCode::NOT_FOUND);
        }
        // Filters.
        let n = |v: Value| call(&a, &own, "group.list", v).unwrap()["total"].clone();
        assert_eq!((n(json!({"genre": "Drama"})), n(json!({"genre": "Horror"}))), (json!(1), json!(0)));
        assert_eq!((n(json!({"kind": "movie"})), n(json!({"kind": "tv"}))), (json!(1), json!(0)));
        assert_eq!((n(json!({"user": m})), n(json!({"user": absent}))), (json!(1), json!(0)));
        assert_eq!((n(json!({"from": now_ms() - HOUR})), n(json!({"to": now_ms() - HOUR, "q": "fil"}))), (json!(0), json!(1)));

        // Taking yourself out leaves no trace of you for the others, and doesn't touch your own time.
        call(&a, &m, "group.leave", json!({"id": pid})).unwrap();
        assert_eq!(n(json!({})), 0);
        call(&a, &m, "group.privacy", json!({"hidden": true})).unwrap();
        evening(&a, &[&own, &m], &room, &id, now_ms() - 30 * HOUR, 10, true);
        assert_eq!(n(json!({})), 0);
        let edges = |y: i64| (0..13).map(|i| now_ms() + (i - 12 + y) * 720 * HOUR + 1).collect::<Vec<_>>();
        let w = call(&a, &m, "lib.wrapped", json!({"year": 2026, "edges": edges(0)})).unwrap();
        assert!(w["seconds"].as_f64().unwrap() > 1190.0 && w["together"]["seconds"] == 0.0, "{w}");
        assert!(call(&a, &m, "lib.wrapped", json!({"year": 2026, "edges": [1, 2]})).is_err());
        call(&a, &m, "history.clear", json!({})).unwrap();
        assert_eq!(call(&a, &m, "lib.wrapped", json!({"year": 2026, "edges": edges(0)})).unwrap()["seconds"], 0.0);
    }

    #[test]
    fn a_year_adds_up() {
        let (a, own, m, room) = setup();
        let y = 1_704_067_200_000i64; // 1 January 2024, UTC
        let days = [0i64, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335, 366];
        let edges: Vec<i64> = days.iter().map(|d| y + d * 24 * HOUR).collect();
        let person = |n: &str, r: &str| json!({"name": n, "role": r, "photo": null});
        for (t, dir) in [("t1", "Ann"), ("t2", "Ann")] {
            title(
                &a,
                t,
                "movie",
                false,
                json!({"card": {"key": t, "kind": "movie", "series": false, "title": t, "genres": ["Drama"]}, "cast": [person("Sam", "x")], "makers": [person(dir, "Director")]}),
            );
        }
        title(
            &a,
            "s1",
            "anime",
            true,
            json!({"card": {"key": "s1", "kind": "anime", "series": true, "title": "s1", "genres": ["Action"]}}),
        );
        let (f1, f2, e1, e2, none) = (
            media(&a, &own, &room, 'a', 3600.0),
            media(&a, &own, &room, 'b', 3600.0),
            media(&a, &own, &room, 'c', 1200.0),
            media(&a, &own, &room, 'd', 1200.0),
            media(&a, &own, &room, 'e', 1200.0),
        );
        for (id, t) in [(&f1, "t1"), (&f2, "t2"), (&e1, "s1"), (&e2, "s1")] {
            a.db.lock().execute("INSERT INTO media_titles VALUES(?,?,1)", [id.as_str(), t]).unwrap();
        }
        a.db.lock().execute("UPDATE media SET season=1,episode=unicode(hash)-98 WHERE id IN (?,?)", [&e1, &e2]).unwrap();
        // March: two films back to back. April: two episodes, one of them twice. December 2023 and 2025 stay out.
        let march = edges[2] + 20 * HOUR;
        evening(&a, &[&own, &m], &room, &f1, march, 60, true);
        evening(&a, &[&own, &m], &room, &f2, march + 70 * 60_000, 60, true);
        for (e, d) in [(&e1, 1), (&e2, 2), (&e1, 3)] {
            watched(&a, &own, &room, e, edges[3] + d * 24 * HOUR, 0.0, 20.0, true);
        }
        watched(&a, &own, &room, &none, edges[5], 0.0, 10.0, false);
        watched(&a, &own, &room, &f1, y - 5 * HOUR, 0.0, 60.0, true);
        watched(&a, &own, &room, &f1, edges[12] + HOUR, 0.0, 60.0, true);
        // The rating window logged the first film the same evening: not a second viewing.
        crate::library::save(&a, &own, "t1", &json!({"rating": 9, "watched": true, "day": "2024-03-01"})).unwrap();
        crate::library::save(&a, &m, "t1", &json!({"rating": 4})).unwrap();
        // An old running total that crosses the new year can't be placed, and says so.
        a.db.lock()
            .execute_batch(&format!(
                "INSERT INTO plays VALUES('old','{room}','R','x',NULL,'Old','movie',NULL,NULL,0,1,1,{},{}); INSERT INTO seats VALUES('old','{own}',500,0,0,0,{0},{1},0);",
                y - 9 * HOUR,
                y + 9 * HOUR
            ))
            .unwrap();
        let w = call(&a, &own, "lib.wrapped", json!({"year": 2024, "edges": edges})).unwrap();
        let secs = w["seconds"].as_f64().unwrap();
        assert!((secs - (7200.0 + 3600.0 + 600.0)).abs() < 5.0, "{w}");
        assert_eq!((&w["films"], &w["tv"], &w["anime"], &w["unmatched"]), (&json!(2), &json!(0), &json!(2), &json!(1)), "{w}");
        assert_eq!(w["rewatches"], 2, "the film was seen the year before, one episode twice: {w}");
        assert_eq!((&w["busiest"], &w["undated"]), (&json!(2), &json!(500.0)), "{w}");
        assert!((w["longest"]["seconds"].as_f64().unwrap() - 7200.0).abs() < 5.0 && w["longest"]["plays"] == 2, "{w}");
        assert_eq!((&w["directors"][0], &w["cast"][0]["count"]), (&json!({"name": "Ann", "count": 2}), &json!(2)));
        assert_eq!(w["best"][0]["rating"], 9);
        let t = &w["together"];
        assert!((t["seconds"].as_f64().unwrap() - 7200.0).abs() < 150.0, "{t}");
        assert_eq!(
            (&t["sessions"], &t["friends"][0]["user"]["id"], &t["split"]["gap"]),
            (&json!(2), &json!(m), &json!(5)),
            "{t}"
        );
        assert_eq!(call(&a, &m, "lib.wrapped", json!({"year": 2024, "edges": edges})).unwrap()["films"], 2);
    }
    #[test]
    fn roles_are_enforced() {
        let (a, own, m, room) = setup();
        let id = media(&a, &own, &room, 'a', 60.0);
        let r: Value = call(&a, &own, "room.get", json!({"room": room})).unwrap();
        let mut set = json!({"room": room, "name": "R", "description": "", "artwork": null, "member_limit": 20, "autoplay": true, "smart_pause": true, "pause_on_leave": false, "temporary": false, "perms": r["perms"], "password": null});
        assert_eq!(call(&a, &m, "room.update", set.clone()).unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(call(&a, &m, "media.remove", json!({"id": id})).unwrap_err().0, StatusCode::FORBIDDEN);
        for k in ["upload", "download", "play", "pause", "seek", "queue", "invite"] {
            set["perms"][k] = json!("moderator");
        }
        call(&a, &own, "room.update", set.clone()).unwrap();
        for (k, v) in [
            ("play", json!({"room": room, "action": "load", "media": id})),
            ("play", json!({"room": room, "action": "pause"})),
            ("play", json!({"room": room, "action": "seek", "position": 1.0})),
            ("queue.set", json!({"room": room, "media": [id]})),
            ("invite.create", json!({"room": room})),
            ("source.list", json!({"id": id})),
            ("media.manifest", json!({"id": id})),
        ] {
            assert_eq!(call(&a, &m, k, v.clone()).unwrap_err().0, StatusCode::FORBIDDEN, "{k} {v}");
        }
        // Moderators manage the room but can't grant themselves more.
        call(&a, &own, "member.role", json!({"room": room, "user": m, "role": "moderator"})).unwrap();
        set["perms"]["manage"] = json!("member");
        assert!(call(&a, &m, "room.update", set).is_err());
        assert!(call(&a, &m, "member.remove", json!({"room": room, "user": own})).is_err());
        call(&a, &own, "member.role", json!({"room": room, "user": m, "role": "owner"})).unwrap();
        assert!(call(&a, &own, "room.delete", json!({"room": room})).is_err(), "ownership moved");
        call(&a, &m, "room.delete", json!({"room": room})).unwrap();
    }
    #[test]
    fn found_openings_never_overrule_a_person() {
        let (a, own, m, room) = setup();
        let id = media(&a, &own, &room, 'a', 1400.0);
        let see = || -> Media { serde_json::from_value(call(&a, &m, "media.get", json!({"id": id})).unwrap()).unwrap() };
        let found = |who: &str, from: f64, to: f64, sure: u32| {
            let f = json!({"from": from, "to": to, "sure": sure});
            call(&a, who, "media.marks", json!({"id": id, "intro": f, "credits": {"from": 1290.0, "to": 1380.0, "sure": sure}}))
        };
        let edit = |v: Value| {
            let mut x = json!({"id": id, "title": "A", "season": 1, "episode": 1, "year": null, "intro": null, "credits": null});
            v.as_object().unwrap().iter().for_each(|(k, y)| x[k] = y.clone());
            call(&a, &m, "media.update", x)
        };
        assert_eq!(found(&own, 60.4, 150.2, 82).unwrap()["changed"], true);
        assert_eq!((see().intro, see().marks.intro_sure, see().marks.credits_end), (Some((60.4, 150.2)), Some(82), Some(1380.0)));
        assert_eq!(found(&own, 10.0, 90.0, 62).unwrap()["changed"], false, "less sure than before");
        assert_eq!(found(&own, 60.4, 150.2, 82).unwrap()["changed"], false, "nothing new");
        // Only from whoever has the file, and only what makes sense.
        assert_eq!(found(&m, 60.0, 150.0, 99).unwrap_err().0, StatusCode::FORBIDDEN);
        for (x, y) in [(150.0, 60.0), (-5.0, 60.0), (1390.0, 1500.0), (60.0, 61.0)] {
            assert!(found(&own, x, y, 99).is_err());
        }
        // Editing the title keeps the exact times. The form knows only whole seconds, an older app no end of credits.
        edit(json!({"title": "B", "intro": [60.0, 150.0], "credits": 1290.0})).unwrap();
        assert_eq!(
            (see().title.as_str(), see().intro, see().marks.intro_sure, see().marks.credits_end),
            ("B", Some((60.4, 150.2)), Some(82), Some(1380.0))
        );
        // Corrected, and then removed, by a person.
        edit(json!({"intro": [70.0, 150.0], "credits": 1290.0})).unwrap();
        assert_eq!((see().intro, see().marks.intro_sure, see().marks.intro_by_hand), (Some((70.0, 150.0)), None, true));
        found(&own, 60.0, 150.0, 99).unwrap();
        assert_eq!(see().intro, Some((70.0, 150.0)));
        edit(json!({"credits": null})).unwrap();
        found(&own, 60.0, 150.0, 99).unwrap();
        assert_eq!((see().intro, see().credits, see().marks.credits_end), (None, None, None), "no means no");
        for bad in [json!({"intro": [90.0, 20.0]}), json!({"intro": [-1.0, 20.0]}), json!({"credits": 1e9})] {
            assert!(edit(bad).is_err());
        }
        let code = {
            let r2 = call(&a, &own, "room.create", json!({"name": "S"})).unwrap()["id"].as_str().unwrap().to_string();
            call(&a, &own, "invite.create", json!({"room": r2})).unwrap()["code"].as_str().unwrap().to_string()
        };
        let out = reg(&a, "outsider", &code).unwrap();
        assert_eq!(found(&out, 60.0, 150.0, 99).unwrap_err().0, StatusCode::NOT_FOUND);
    }
    #[test]
    fn shared_subtitles() {
        let (a, own, m, room) = setup();
        let id = media(&a, &own, &room, 'a', 60.0);
        let put = |who: &str, body: &str, extra: Value| {
            let mut v = json!({"media": id, "lang": "ar", "format": "srt", "origin": "imported", "detail": "a.srt", "flagged": 0, "cues": 1, "body": body});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            call(&a, who, "sub.put", v)
        };
        let subs = |who: &str| -> Vec<SubMeta> {
            serde_json::from_value(call(&a, who, "media.get", json!({"id": id})).unwrap()["subs"].clone()).unwrap()
        };
        let s = put(&m, "one", json!({})).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(put(&own, "one", json!({})).unwrap()["id"], json!(s), "the same file is one track");
        assert!(
            put(&m, "", json!({})).is_err()
                && put(&m, &"x".repeat(4_000_001), json!({})).is_err()
                && put(&m, "z", json!({"format": "exe"})).is_err()
        );
        // Timing travels beside the untouched text.
        let p = json!([{"from": 0.0, "scale": 1.0, "offset": -5.0}]);
        call(&a, &m, "sub.time", json!({"id": s, "pieces": p, "confidence": 92})).unwrap();
        call(&a, &own, "sub.time", json!({"id": s, "shift": 0.3})).unwrap();
        let t = subs(&own).remove(0);
        assert_eq!((t.pieces.len(), t.shift, t.confidence, t.rev, t.by.as_str()), (1, 0.3, Some(92), 1, m.as_str()));
        assert_eq!(call(&a, &own, "sub.get", json!({"id": s})).unwrap()["body"], "one");
        call(&a, &m, "sub.time", json!({"id": s, "pieces": [], "shift": 0.0})).unwrap();
        assert!(subs(&m)[0].pieces.is_empty() && subs(&m)[0].confidence.is_none(), "back to the original");
        for bad in [json!({"id": s, "shift": 1e9}), json!({"id": s, "pieces": [{"from": 0.0, "scale": 90.0, "offset": 0.0}]})] {
            assert!(call(&a, &m, "sub.time", bad).is_err());
        }
        // Replacing keeps the track's place, and other people's tracks are theirs.
        assert_eq!(put(&m, "two", json!({"replace": s})).unwrap()["id"], json!(s));
        assert_eq!(subs(&own)[0].rev, 2);
        let o = put(&own, "owner's", json!({})).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(put(&m, "mine now", json!({"replace": o})).unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(
            put(&own, "machine", json!({"replace": o, "origin": "asr"})).is_err(),
            "automatic work never replaces a person's"
        );
        // Outside the room nothing is visible, and members without permission can't change it.
        let r2 = call(&a, &own, "room.create", json!({"name": "S"})).unwrap()["id"].as_str().unwrap().to_string();
        let code = call(&a, &own, "invite.create", json!({"room": r2})).unwrap()["code"].as_str().unwrap().to_string();
        let out = reg(&a, "outsider", &code).unwrap();
        for (k, v) in
            [("sub.get", json!({"id": s})), ("sub.time", json!({"id": s, "shift": 1.0})), ("sub.remove", json!({"id": s}))]
        {
            assert_eq!(call(&a, &out, k, v).unwrap_err().0, StatusCode::NOT_FOUND, "{k}");
        }
        a.db.lock().execute("UPDATE rooms SET perms=json_set(perms,'$.upload','moderator') WHERE id=?", [&room]).unwrap();
        assert_eq!(call(&a, &m, "sub.time", json!({"id": s, "shift": 1.0})).unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(call(&a, &m, "sub.get", json!({"id": s})).is_ok(), "reading stays open to members");
        for i in 0..80 {
            let _ = put(&own, &format!("n{i}"), json!({}));
        }
        assert_eq!(put(&own, "more", json!({})).unwrap_err().0, StatusCode::TOO_MANY_REQUESTS);
    }
    /// Puts someone in the room as their open app would, and reports them ready or not.
    fn sit(a: &App, who: &str, room: &str) {
        let (tx, rx) = tokio::sync::mpsc::channel(4096);
        Box::leak(Box::new(rx));
        a.live.lock().conns.entry(who.into()).or_default().push(crate::Conn {
            id: 1,
            session: String::new(),
            from: String::new(),
            tx,
            room: Some(room.into()),
            endpoint: None,
            net: None,
            flow: (0, 0),
        });
        entered_room(a, who, room);
    }
    fn seat(a: &App, who: &str, room: &str, st: Ready) {
        {
            let mut l = a.live.lock();
            let s = l.seats.entry((room.into(), who.into())).or_default();
            s.ready = st;
            s.primed |= st == Ready::Ready;
        }
        start_when_ready(a, room);
    }
    #[test]
    fn a_film_waits_until_everyone_is_ready() {
        let (a, own, m, room) = setup();
        let (x, y) = (media(&a, &own, &room, 'a', 60.0), media(&a, &own, &room, 'b', 60.0));
        let pb = || playback(&a.db.lock(), &room).unwrap();
        sit(&a, &own, &room);
        sit(&a, &m, &room);
        call(&a, &own, "play", json!({"room": room, "action": "load", "media": x})).unwrap();
        assert!(pb().lobby && pb().paused);
        seat(&a, &own, &room, Ready::Ready);
        assert!(pb().lobby, "one is still getting ready");
        seat(&a, &m, &room, Ready::Buffering);
        assert!(pb().lobby);
        seat(&a, &m, &room, Ready::Ready);
        let p = pb();
        assert!(!p.lobby && !p.paused && p.at > now_ms() + 2000, "starts with a countdown");
        // The next film: nobody is ready just because they were ready before.
        call(&a, &own, "play", json!({"room": room, "action": "load", "media": y})).unwrap();
        start_when_ready(&a, &room);
        assert!(pb().lobby);
        seat(&a, &own, &room, Ready::Ready);
        // Started by hand while someone is still downloading; they don't hold it up.
        call(&a, &own, "play", json!({"room": room, "action": "play"})).unwrap();
        assert!(!pb().lobby && !pb().paused);
        // Waiting can be cancelled, and it ends when the last unready person leaves.
        call(&a, &own, "play", json!({"room": room, "action": "load", "media": x})).unwrap();
        seat(&a, &own, &room, Ready::Ready);
        a.live.lock().conns.remove(&m);
        left_room(&a, &m, &room, true);
        assert!(!pb().lobby);
        let r: Room = serde_json::from_value(call(&a, &own, "room.get", json!({"room": room})).unwrap()).unwrap();
        assert!(r.members.iter().find(|u| u.user.id == m).unwrap().lost.is_some(), "shown as having dropped");
    }
    /// One start for everyone: nobody begins early, whatever happens during the countdown.
    #[test]
    fn a_countdown_holds_everyone_until_the_same_moment() {
        let (a, own, m, room) = setup();
        let x = media(&a, &own, &room, 'a', 60.0);
        let pb = || playback(&a.db.lock(), &room).unwrap();
        let play = |v: Value| {
            let mut q = json!({"room": room});
            v.as_object().unwrap().iter().for_each(|(k, x)| q[k] = x.clone());
            call(&a, &own, "play", q).unwrap();
        };
        let lost = |who: &str| {
            seat(&a, who, &room, Ready::Buffering);
            fell_behind(&a, &room, who);
            hold(&a, &room, who, true);
        };
        let both = || {
            play(json!({"action": "load", "media": x, "position": 12.0}));
            seat(&a, &own, &room, Ready::Ready);
            seat(&a, &m, &room, Ready::Ready);
        };
        sit(&a, &own, &room);
        sit(&a, &m, &room);
        both();
        let p = pb();
        let mut all = vec![own.clone(), m.clone()];
        all.sort();
        assert_eq!((p.starters.clone(), p.position), (all, 12.0));
        assert!((4500..=5100).contains(&(p.at - steady_ms())));
        // Pressing play again, or changing the speed, neither restarts nor shortens it.
        play(json!({"action": "play"}));
        play(json!({"action": "speed", "speed": 1.25}));
        assert_eq!((pb().at, pb().position), (p.at, 12.0));
        play(json!({"action": "seek", "position": 20.0}));
        assert_eq!((pb().at, pb().position), (p.at, 20.0));
        // Stopped by hand it stays stopped; play counts down again from the top.
        play(json!({"action": "pause"}));
        seat(&a, &m, &room, Ready::Ready);
        assert!(pb().paused && !pb().lobby);
        play(json!({"action": "play"}));
        assert!(pb().at - steady_ms() > 4500 && pb().starters.len() == 2 && pb().position == 20.0);
        // Someone falls behind: back to waiting, and a new countdown for all once they recover.
        lost(&m);
        assert!(pb().lobby && pb().paused && pb().starters.is_empty() && pb().holding.is_empty());
        seat(&a, &m, &room, Ready::Ready);
        assert!(!pb().lobby && pb().at - steady_ms() > 4500 && pb().starters.len() == 2);
        // Started by hand: only those who are ready count down, and one of them dropping out doesn't stop it.
        play(json!({"action": "load", "media": x}));
        seat(&a, &own, &room, Ready::Ready);
        play(json!({"action": "play"}));
        assert_eq!(pb().starters, vec![own.clone()], "whoever isn't ready joins later");
        both();
        play(json!({"action": "pause"}));
        play(json!({"action": "load", "media": x}));
        for s in a.live.lock().seats.values_mut() {
            (s.ready, s.primed) = (Ready::Ready, true);
        }
        play(json!({"action": "play"}));
        let p = pb();
        assert_eq!(p.starters.len(), 2);
        lost(&m);
        assert_eq!((pb().at, pb().starters, pb().lobby, pb().paused), (p.at, vec![own.clone()], false, false));
        // Once it has begun, a late arrival or a departure moves nothing for the others.
        a.db.lock()
            .execute("UPDATE rooms SET playback=json_set(playback,'$.at',?) WHERE id=?", params![steady_ms() - 5000, room])
            .unwrap();
        let at = pb().at;
        entered_room(&a, &m, &room);
        seat(&a, &m, &room, Ready::Ready);
        assert_eq!((pb().at, pb().paused), (at, false));
        // A distant friend gets the command in time too.
        a.live.lock().conns.get_mut(&m).unwrap()[0].net =
            Some(Net { rtt: Some(1200.0), jitter: Some(100.0), ..Default::default() });
        play(json!({"action": "seek", "position": 30.0}));
        assert!(pb().at - steady_ms() > 1000);
    }
    #[test]
    fn keeping_a_copy_needs_a_yes() {
        let (a, own, m, room) = setup();
        let (x, y) = (media(&a, &own, &room, 'a', 60.0), media(&a, &own, &room, 'b', 60.0));
        call(&a, &own, "source.set", json!({"hash": "a".repeat(64), "on": true})).unwrap();
        let get = |who: &str, id: &str, keep: Value| call(&a, who, "source.list", json!({"id": id, "keep": keep}));
        let hold = |who: &str, id: &str| get(who, id, json!(true)).unwrap()["hold"].as_str().map(String::from);
        // Watching is open; keeping isn't, not even for a version that doesn't say which it wants.
        assert!(get(&m, &x, json!(false)).unwrap()["ticket"].is_string());
        assert_eq!(hold(&m, &x).as_deref(), Some("asked"));
        assert!(get(&m, &x, Value::Null).is_err());
        assert!(hold(&own, &x).is_none(), "whoever runs the room needn't ask");
        call(&a, &own, "dl.end", json!({"media": x, "done": true})).unwrap();
        assert_eq!(call(&a, &m, "dl.ask", json!({"media": x, "how": "download"})).unwrap()["state"], "asked");
        assert!(call(&a, &m, "dl.grant", json!({"media": x, "user": m, "state": "granted"})).is_err(), "not your own judge");
        let asks = call(&a, &own, "dl.asks", json!({"room": room})).unwrap();
        assert_eq!((asks.as_array().unwrap().len(), asks[0]["state"].as_str()), (1, Some("asked")));
        let grant = |s: &str| call(&a, &own, "dl.grant", json!({"media": x, "user": m, "state": s})).unwrap();
        grant("denied");
        assert_eq!(hold(&m, &x).as_deref(), Some("denied"));
        assert_eq!(call(&a, &m, "dl.ask", json!({"media": x, "how": "download"})).unwrap()["state"], "denied", "no pestering");
        grant("granted");
        let t = get(&m, &x, json!(true)).unwrap();
        let t = auth::verify_ticket(&auth::public_key(&a.key), t["ticket"].as_str().unwrap(), now_ms()).unwrap();
        assert!(t.keep && t.exp < now_ms() + 130_000);
        grant("paused");
        assert_eq!(hold(&m, &x).as_deref(), Some("paused"));
        assert_eq!(call(&a, &m, "dl.ask", json!({"media": x, "how": "download"})).unwrap()["state"], "paused");
        grant("granted");
        // One download at a time, and the place is given back afterwards.
        let set = |r: Value| {
            a.db.lock().execute("UPDATE rooms SET rules=? WHERE id=?", params![r.to_string(), room]).unwrap();
        };
        set(json!({"approve": false, "max_downloads": 1}));
        assert!(hold(&m, &x).is_none());
        assert!(hold(&m, &x).is_none(), "the same download keeps its place");
        assert_eq!(hold(&m, &y).as_deref(), Some("full"));
        call(&a, &m, "dl.end", json!({"media": x, "done": true})).unwrap();
        assert!(hold(&m, &y).is_none());
        // Each way can be turned off, and copies can be kept from spreading.
        set(json!({"stream": false}));
        assert_eq!(get(&m, &x, json!(false)).unwrap()["hold"], "off");
        set(json!({"download": false}));
        assert_eq!(hold(&m, &x).as_deref(), Some("off"));
        assert!(call(&a, &m, "dl.ask", json!({"media": x, "how": "download"})).is_err());
        set(json!({"progressive": false}));
        assert!(call(&a, &m, "dl.ask", json!({"media": y, "how": "progressive"})).is_err());
        call(&a, &m, "source.set", json!({"hash": "a".repeat(64), "on": true})).unwrap();
        assert_eq!(sources(&a.db.lock(), &x).unwrap().len(), 2);
        set(json!({"share_copies": false}));
        assert_eq!(sources(&a.db.lock(), &x).unwrap(), vec![own.clone()]);
        // Nobody outside the room learns anything.
        let r2 = call(&a, &own, "room.create", json!({"name": "S"})).unwrap()["id"].as_str().unwrap().to_string();
        let code = call(&a, &own, "invite.create", json!({"room": r2})).unwrap()["code"].as_str().unwrap().to_string();
        let out = reg(&a, "outsider", &code).unwrap();
        for (k, v) in [
            ("dl.ask", json!({"media": x, "how": "download"})),
            ("dl.asks", json!({"room": room})),
            ("dl.grant", json!({"media": x, "user": m, "state": "granted"})),
            ("source.list", json!({"id": x, "keep": true})),
            ("print.get", json!({"id": x})),
            ("print.set", json!({"id": x, "data": "AAAA"})),
        ] {
            assert_eq!(call(&a, &out, k, v).unwrap_err().0, StatusCode::NOT_FOUND, "{k}");
        }
        assert!(call(&a, &m, "room.update", json!({})).is_err());
    }
    /// Knowing a film's fingerprint, from a room they were in once, gets nobody the film.
    #[test]
    fn a_fingerprint_opens_nothing_elsewhere() {
        let (a, own, m, room) = setup();
        let x = media(&a, &own, &room, 'a', 60.0);
        // They have a room of their own, get the sharer into it, and claim to have the same file.
        let mine =
            call(&a, &m, "room.create", json!({"name": "Trap", "ask": false})).unwrap()["id"].as_str().unwrap().to_string();
        call(&a, &own, "member.remove", json!({"room": room, "user": m})).unwrap();
        assert_eq!(call(&a, &m, "source.list", json!({"id": x, "keep": true})).unwrap_err().0, StatusCode::NOT_FOUND);
        let code = call(&a, &m, "invite.create", json!({"room": mine})).unwrap()["code"].as_str().unwrap().to_string();
        call(&a, &own, "room.join", json!({"code": code})).unwrap();
        let y = media(&a, &m, &mine, 'a', 60.0);
        assert_eq!(sources(&a.db.lock(), &y).unwrap(), vec![m.clone()], "the sharer offers it in one room only");
        let v = call(&a, &m, "source.list", json!({"id": y, "keep": true})).unwrap();
        let t = auth::verify_ticket(&auth::public_key(&a.key), v["ticket"].as_str().unwrap(), now_ms()).unwrap();
        assert_eq!(t.from, Some(vec![m.clone()]), "the ticket names who it is for");
        // Nor can they plant a false sound print for the real entry.
        call(&a, &m, "print.set", json!({"id": y, "data": B64S.encode([1u8; 64])})).unwrap();
        assert!(call(&a, &own, "print.get", json!({"id": x})).unwrap().is_null());
        // The sharer turning copies on for the first room says nothing about the second.
        call(&a, &own, "source.set", json!({"hash": "a".repeat(64), "on": true, "media": x})).unwrap();
        assert_eq!(sources(&a.db.lock(), &y).unwrap(), vec![m.clone()]);
    }
    #[test]
    fn nobody_walks_in() {
        let (a, own, m, _) = setup();
        let room = call(&a, &own, "room.create", json!({"name": "Q"})).unwrap()["id"].as_str().unwrap().to_string();
        let link = |v: Value| {
            let mut q = json!({"room": room});
            v.as_object().unwrap().iter().for_each(|(k, x)| q[k] = x.clone());
            call(&a, &own, "invite.create", q).unwrap()["code"].as_str().unwrap().to_string()
        };
        let (code, one) = (link(json!({})), link(json!({"uses": 1})));
        let ends: i64 = a.db.lock().query_row("SELECT max(expires) FROM invites WHERE code=?", [&code], |r| r.get(0)).unwrap();
        assert!(ends < now_ms() + 8 * 86_400_000, "invitations end by themselves");
        // One for a single person makes a single account, even before that person has joined.
        let g = reg(&a, "guest", &one).unwrap();
        assert!(reg(&a, "second", &one).is_err());
        let join = |u: &str, c: &str| call(&a, u, "room.join", json!({"code": c, "knock": true}));
        assert_eq!(join(&g, &one).unwrap(), json!({"waiting": true}));
        assert_eq!(join(&g, &one).unwrap(), json!({"waiting": true}), "asking twice is one question");
        assert!(reg(&a, "third", &one).is_err(), "and it is used up");
        let old = call(&a, &g, "room.join", json!({"code": one})).unwrap_err();
        assert!(old.0 == StatusCode::FORBIDDEN && old.1.contains("let you in"), "older versions get it explained");
        // Waiting is being outside, also for making rooms.
        for (k, v) in [
            ("room.get", json!({"room": room})),
            ("media.list", json!({"room": room})),
            ("room.knocks", json!({"room": room})),
            ("room.admit", json!({"room": room, "user": g, "yes": true})),
            ("room.bans", json!({"room": room})),
            ("room.unban", json!({"room": room, "user": g})),
        ] {
            assert_eq!(call(&a, &g, k, v).unwrap_err().0, StatusCode::NOT_FOUND, "{k}");
        }
        assert_eq!(call(&a, &g, "room.create", json!({"name": "Mine"})).unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(
            call(&a, &m, "room.admit", json!({"room": room, "user": g, "yes": true})).is_err(),
            "nor someone from another room"
        );
        let l = call(&a, &own, "room.knocks", json!({"room": room})).unwrap();
        assert_eq!((l.as_array().unwrap().len(), &l[0]["user"]["id"]), (1, &json!(g)));
        call(&a, &own, "room.admit", json!({"room": room, "user": g, "yes": true})).unwrap();
        assert_eq!(join(&g, &one).unwrap()["id"], json!(room));
        // An ordinary member lets nobody in.
        assert_eq!(join(&m, &code).unwrap(), json!({"waiting": true}));
        assert_eq!(
            call(&a, &g, "room.admit", json!({"room": room, "user": m, "yes": true})).unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        call(&a, &own, "room.admit", json!({"room": room, "user": m, "yes": false})).unwrap();
        assert_eq!(join(&m, &code).unwrap_err().1, join(&m, "WRONG").unwrap_err().1, "a no looks like a dead link");
        // A ban holds against every link, until it is lifted.
        call(&a, &own, "member.remove", json!({"room": room, "user": g, "ban": true})).unwrap();
        assert!(join(&g, &link(json!({}))).is_err());
        assert_eq!(call(&a, &own, "room.bans", json!({"room": room})).unwrap()[0]["id"], json!(g));
        call(&a, &own, "room.unban", json!({"room": room, "user": g})).unwrap();
        assert_eq!(join(&g, &code).unwrap(), json!({"waiting": true}));
        call(&a, &own, "room.admit", json!({"room": room, "user": g, "yes": true})).unwrap();
        // Members see and end only their own links. Only the owner decides who gets in and whether the room lasts.
        call(&a, &g, "invite.create", json!({"room": room})).unwrap();
        assert_eq!(call(&a, &g, "invite.list", json!({"room": room})).unwrap().as_array().unwrap().len(), 1);
        call(&a, &g, "invite.revoke", json!({"room": room, "code": code})).unwrap();
        assert!(invite(&a.db.lock(), &code).unwrap().is_some());
        call(&a, &own, "member.role", json!({"room": room, "user": g, "role": "moderator"})).unwrap();
        let mut r = call(&a, &g, "room.get", json!({"room": room})).unwrap();
        r["room"] = json!(room);
        assert!(call(&a, &g, "room.update", r.clone()).is_ok());
        for (k, x) in [("ask", false), ("temporary", true)] {
            let mut r = r.clone();
            r[k] = json!(x);
            assert_eq!(call(&a, &g, "room.update", r).unwrap_err().0, StatusCode::FORBIDDEN, "{k}");
        }
        r.as_object_mut().unwrap().remove("ask");
        call(&a, &own, "room.update", r).unwrap();
        assert_eq!(call(&a, &own, "room.get", json!({"room": room})).unwrap()["ask"], true, "an older version changes nothing");
    }
    #[test]
    fn everyone_has_a_share_of_the_disk() {
        let (a, own, m, room) = setup();
        media(&a, &m, &room, 'a', 60.0);
        a.db.lock().execute("UPDATE media SET thumb=zeroblob(900000000)", []).unwrap();
        a.db.lock().execute("INSERT INTO media_frames SELECT id,zeroblob(173741824) FROM media", []).unwrap();
        let add = |u: &str| {
            call(
                &a,
                u,
                "media.add",
                json!({"room": room, "hash": "b".repeat(64), "size": 10, "name": "a.mkv", "kind": "video", "title": "A", "info": {}, "manifest": B64S.encode([0u8; 32])}),
            )
        };
        assert!(add(&m).unwrap_err().1.contains("space"));
        assert!(add(&own).is_ok(), "only for whoever used it up");
    }
    #[test]
    fn leaving_takes_links_and_permissions_along() {
        let (a, own, m, room) = setup();
        let x = media(&a, &own, &room, 'a', 60.0);
        let code = call(&a, &m, "invite.create", json!({"room": room})).unwrap()["code"].as_str().unwrap().to_string();
        call(&a, &own, "dl.grant", json!({"media": x, "user": m, "state": "granted"})).unwrap();
        call(&a, &own, "member.remove", json!({"room": room, "user": m})).unwrap();
        assert!(call(&a, &m, "room.join", json!({"code": code})).is_err(), "their own link doesn't bring them back");
        let n: i64 = a.db.lock().query_row("SELECT count(*) FROM grants", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
    #[test]
    fn playback_authority() {
        let (a, own, m, room) = setup();
        a.db.lock().execute("UPDATE rooms SET rules=? WHERE id=?", [r#"{"wait_ready":false}"#, &room]).unwrap();
        let (x, y) = (media(&a, &own, &room, 'a', 60.0), media(&a, &own, &room, 'b', 60.0));
        let p = |v: Value| -> Playback {
            let mut q = json!({"room": room});
            for (k, x) in v.as_object().unwrap() {
                q[k] = x.clone();
            }
            serde_json::from_value(call(&a, &m, "play", q).unwrap()).unwrap()
        };
        call(&a, &own, "queue.set", json!({"room": room, "media": [x, y]})).unwrap();
        let l = p(json!({"action": "load", "media": x}));
        assert_eq!((l.media.as_ref(), l.paused), (Some(&x), false));
        assert_eq!(queue(&a.db.lock(), &room).unwrap(), vec![y.clone()], "what's playing leaves the queue");
        // A false "ended" report far from the end changes nothing.
        assert_eq!(p(json!({"action": "ended", "expect_rev": l.rev})).media, Some(x.clone()));
        let s = p(json!({"action": "seek", "position": 59.0}));
        let e = p(json!({"action": "ended", "expect_rev": s.rev}));
        assert_eq!(e.media, Some(y.clone()));
        assert!(e.at > now_ms() + 6000, "autoplay counts down");
        // Several players report the same ending; the room advances once.
        assert_eq!(p(json!({"action": "ended", "expect_rev": s.rev})).rev, e.rev);
        assert!(call(&a, &m, "play", json!({"room": room, "action": "seek", "position": f64::NAN})).is_err());
        assert_eq!(p(json!({"action": "speed", "speed": 99.0})).speed, 3.0);
        // Smart pause: held while someone buffers, released when they recover.
        a.db.lock()
            .execute("UPDATE rooms SET playback=json_set(playback,'$.at',?) WHERE id=?", params![now_ms() - 5000, room])
            .unwrap();
        hold(&a, &room, &m, true);
        let h = playback(&a.db.lock(), &room).unwrap();
        assert!(h.holding == vec![m.clone()] && !h.paused && h.position > 10.0);
        hold(&a, &room, &m, false);
        let r = playback(&a.db.lock(), &room).unwrap();
        assert!(r.holding.is_empty() && r.at > now_ms() && (r.position - h.position).abs() < 1e-9);
        call(&a, &own, "media.remove", json!({"id": y})).unwrap();
        assert_eq!(playback(&a.db.lock(), &room).unwrap().media, None, "removing the playing file stops it");
    }
    #[test]
    fn nobody_fills_the_disk() {
        let (a, own, m, room) = setup();
        let send = |text: &str, more: Value| {
            let mut v = json!({"room": room, "text": text});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            call(&a, &m, "chat.send", v)
        };
        assert_eq!(send("hi", json!({"media": "x".repeat(5000)})).unwrap_err().0, StatusCode::BAD_REQUEST);
        let pic = json!({"image": "data:image/png;base64,AAAA"});
        let sent = (0..40).filter(|_| send("", pic.clone()).is_ok()).count();
        assert!((20..=21).contains(&sent), "{sent} pictures at once");
        assert!(send("words still go through", json!({})).is_ok());
        let sent = (0..100).filter(|_| send("again", json!({})).is_ok()).count();
        assert!((35..=42).contains(&sent), "{sent} more messages at once");
        // Words take space too, and counting it doesn't read them all.
        a.db.lock().execute("UPDATE messages SET text=cast(zeroblob(1073741824/60) AS TEXT) WHERE author=?", [&m]).unwrap();
        assert!(has_space(&a.db.lock(), &m, 0).is_err());
        let plan: String = a.db.lock().query_row("EXPLAIN QUERY PLAN SELECT sum(length(cast(text AS BLOB))),sum(length(cast(image AS BLOB))) FROM messages WHERE author='x'", [], |r| r.get(3)).unwrap();
        assert!(plan.contains("COVERING INDEX messages_size"), "{plan}");
        let long = json!({"room": room, "hash": "a".repeat(64), "size": 10, "name": "a.mkv", "kind": "video", "title": "A", "manifest": B64S.encode([0u8; 32]),
            "info": {"duration": 9.0, "vcodec": "x".repeat(200_000)}});
        assert_eq!(call(&a, &own, "media.add", long).unwrap_err().0, StatusCode::BAD_REQUEST);
    }
    #[test]
    fn hostile_input() {
        let (a, own, m, room) = setup();
        for t in ["'; DROP TABLE users;--", "%", "\\", "_"] {
            call(&a, &m, "chat.send", json!({"room": room, "text": t})).unwrap();
        }
        assert_eq!(
            call(&a, &own, "chat.list", json!({"room": room, "search": "%"})).unwrap().as_array().unwrap().len(),
            1,
            "wildcards are literal"
        );
        assert!(
            call(&a, &m, "chat.send", json!({"room": room, "text": "", "image": "data:image/svg+xml;base64,AAAA"})).is_err(),
            "no scriptable images"
        );
        assert!(call(&a, &m, "media.add", json!({"room": room, "hash": "../../etc", "size": 10, "name": "x", "kind": "video", "title": "x", "info": {}, "manifest": ""})).is_err());
        let id = call(&a, &own, "chat.send", json!({"room": room, "text": "mine"})).unwrap()["id"].clone();
        assert!(call(&a, &m, "chat.edit", json!({"id": id, "text": "forged"})).is_err());
        assert!(call(&a, &m, "chat.remove", json!({"id": id})).is_err());
    }
}
