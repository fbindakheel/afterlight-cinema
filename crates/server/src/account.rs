//! Signing in, the sessions that come from it, two-step sign-in, and what only the host's own PC may do.
use crate::{ApiError, App, R, Who, auth, rpc, rpc::de};
use afterlight_protocol::now_ms;
use axum::http::StatusCode;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant},
};

const DAY: i64 = 86_400_000;
/// A sign-in ends after this long at the latest, and sooner when nobody uses it.
const LIFE: i64 = 30 * DAY;
const UNUSED: i64 = 14 * DAY;
/// The host's own account is worth the most to a thief, so away from the host's PC it lasts a day.
const OWNER_AWAY: i64 = DAY;
/// After a token was exchanged for a new one, requests already on their way may still show the old one for this long.
const OVERLAP: i64 = 2 * 60_000;
/// Old sign-ins give way, so a stolen password can't pile them up unseen.
const SESSIONS: usize = 12;

/// Whom an address stands for when counting: one IPv4 address, or one IPv6 network, since a single line gets a whole one.
pub fn network(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V6(a) => {
            let s = a.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        v4 => v4.to_string(),
    }
}

/// Wrong passwords, by account and network, and by account alone. Each one makes the next wait longer.
#[derive(Default)]
pub struct Wrong(HashMap<String, (u32, Instant, Instant)>);
impl Wrong {
    const FORGET: Duration = Duration::from_secs(3600);
    const MOST: usize = 20_000;
    fn keys(name: &str, net: &str) -> [(String, u32, u64); 2] {
        // The second one is for guessing from many places. It stays short, so nobody can lock a friend out for long.
        [(format!("{name}@{net}"), 5, 900), (format!("{name}@"), 25, 30)]
    }
    /// Seconds this one still has to wait. `known` networks only answer for themselves.
    pub fn wait(&self, name: &str, net: &str, known: bool) -> u64 {
        let now = Instant::now();
        let left = |k: &str| self.0.get(k).map_or(0, |x| x.2.saturating_duration_since(now).as_secs_f64().ceil() as u64);
        let [one, all] = Self::keys(name, net);
        left(&one.0).max(if known { 0 } else { left(&all.0) })
    }
    pub fn add(&mut self, name: &str, net: &str) {
        let now = Instant::now();
        if self.0.len() > 5000 {
            self.0.retain(|_, x| now.duration_since(x.1) < Self::FORGET);
        }
        for (k, free, most) in Self::keys(name, net) {
            // Invented names never crowd out the counting: whoever was wrong least and longest ago makes room.
            if self.0.len() >= Self::MOST
                && !self.0.contains_key(&k)
                && let Some(old) = self.0.iter().min_by_key(|x| (x.1.0, x.1.1)).map(|x| x.0.clone())
            {
                self.0.remove(&old);
            }
            let e = self.0.entry(k).or_insert((0, now, now));
            if now.duration_since(e.1) > Self::FORGET {
                e.0 = 0;
            }
            (e.0, e.1) = (e.0 + 1, now);
            if e.0 >= free {
                e.2 = now + Duration::from_secs((2u64 << (e.0 - free).min(10)).min(most));
            }
        }
    }
    pub fn clear(&mut self, name: &str, net: &str) {
        for (k, ..) in Self::keys(name, net) {
            self.0.remove(&k);
        }
    }
}

/// Something worth remembering, for the Security page. Never holds a password, code, token or invitation.
pub fn note(c: &Connection, kind: &str, user: Option<&str>, addr: &str, detail: &str) {
    let r = c
        .execute("INSERT INTO security(at,kind,user,addr,detail) VALUES(?,?,?,?,?)", params![now_ms(), kind, user, addr, detail]);
    if let Err(e) = r {
        tracing::warn!("security history: {e}");
    }
}
/// The history stays short: ninety days, and at most five thousand entries.
pub fn cleanup(c: &Connection) {
    let _ = c.execute("DELETE FROM security WHERE at<?", [now_ms() - 90 * DAY]);
    let _ = c.execute("DELETE FROM security WHERE id<=(SELECT max(id) FROM security)-5000", []);
    let _ = c.execute("DELETE FROM sessions WHERE expires<? OR seen<?", [now_ms(), now_ms() - UNUSED]);
}

/// Whether the account that rules over this host has two-step sign-in.
pub fn owner_two(c: &Connection) -> bool {
    c.query_row("SELECT totp IS NOT NULL FROM users ORDER BY created LIMIT 1", [], |r| r.get(0)).unwrap_or(false)
}
/// What the interface looks for to have the owner set up two-step sign-in.
pub const TWO_FIRST: &str = "Turn on two-step sign-in first. The owner of this server needs it.";
/// What an owner may do before two-step sign-in is on: turn it on, or leave.
pub fn before_two(m: &str) -> bool {
    matches!(m, "me" | "server.info" | "logout" | "two.status" | "two.begin" | "two.confirm" | "session.renew")
}
/// On a server that runs by itself, the owner's account does nothing until it has two-step sign-in.
pub fn settled(app: &App, user: &str) -> R<()> {
    let c = app.db.lock();
    if app.standalone && admin(&c)? == user && !owner_two(&c) {
        return Err(ApiError(StatusCode::FORBIDDEN, TWO_FIRST.into()));
    }
    Ok(())
}
pub fn admin(c: &Connection) -> R<String> {
    Ok(c.query_row("SELECT id FROM users ORDER BY created LIMIT 1", [], |r| r.get(0))?)
}

pub fn open_session(c: &Connection, user: &str, from: &From, device: &str) -> R<Value> {
    let t = auth::random_token();
    let life = if !from.here && admin(c)? == user { OWNER_AWAY } else { LIFE };
    c.execute(
        "INSERT INTO sessions(hash,user,expires,id,created,seen,device,addr,here) VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            auth::token_hash(&t),
            user,
            now_ms() + life,
            auth::random_id(),
            now_ms(),
            now_ms(),
            device,
            from.shown(),
            from.here
        ],
    )?;
    c.execute(
        "DELETE FROM sessions WHERE user=?1 AND id NOT IN (SELECT id FROM sessions WHERE user=?1 ORDER BY seen DESC, created DESC LIMIT ?2)",
        params![user, SESSIONS as i64],
    )?;
    Ok(json!({"token": t, "user": user}))
}
/// Where a request comes from.
#[derive(Clone, Debug)]
pub struct From {
    pub ip: IpAddr,
    /// It proved to be the app this server runs inside, on the same PC.
    pub here: bool,
}
impl From {
    pub fn shown(&self) -> String {
        if self.here { "this PC".into() } else { self.ip.to_canonical().to_string() }
    }
}
fn gone() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "Your session has expired. Sign in again.".into())
}
/// What a token turned out to be.
pub enum Token {
    Good(Who),
    /// It was exchanged a while ago, so two have it. That session has to end.
    Copied(String),
}
/// The session behind a token, if it still counts. Apps exchange their token now and then. Whoever shows one that was
/// exchanged a while ago, or more than one exchange ago, has a copy: the session ends for both, and its owner signs in
/// again.
pub fn session(c: &Connection, hash: &[u8], from: &From) -> R<Token> {
    let copied = |id: String, user: &str| {
        note(c, "copied", Some(user), &from.shown(), "");
        Ok(Token::Copied(id))
    };
    let spent: Option<(String, String)> = c
        .query_row("SELECT s.id,s.user FROM spent x JOIN sessions s ON s.id=x.session WHERE x.hash=?", [hash], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    if let Some((id, user)) = spent {
        return copied(id, &user);
    }
    let (id, user, now_, old, turned): (String, String, bool, bool, i64) = c
        .query_row(
            "SELECT id,user,hash=?1,coalesce(prev=?1,0),turned FROM sessions WHERE hash=?1 OR next=?1 OR prev=?1",
            [hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|_| gone())?;
    if old && now_ms() - turned > OVERLAP {
        return copied(id, &user);
    }
    let who = alive(c, &id, from)?;
    if !now_ && !old {
        // Its first use: from now on it is the token, and the one before has had its time. All earlier ones are kept
        // in mind, so exchanging a stolen token twice doesn't hide the theft.
        c.execute("INSERT OR IGNORE INTO spent SELECT prev,id FROM sessions WHERE id=? AND prev IS NOT NULL", [&id])?;
        c.execute("UPDATE sessions SET prev=hash,hash=next,next=NULL,turned=? WHERE id=?", params![now_ms(), id])?;
    }
    Ok(Token::Good(who))
}
/// Ends a session whose token two people have, with everything opened through it.
pub fn end_copied(app: &App, id: &str) -> R<Who> {
    end(app, "id=?", &[&id])?;
    Err(gone())
}
/// Whether a session still counts. One opened by the host's own app only works there.
pub fn alive(c: &Connection, id: &str, from: &From) -> R<Who> {
    let now = now_ms();
    let (user, seen, bound): (String, i64, bool) = c
        .query_row(
            "SELECT s.user,s.seen,s.here FROM sessions s JOIN users u ON u.id=s.user WHERE s.id=? AND s.expires>? AND s.seen>? AND u.blocked=0",
            params![id, now, now - UNUSED],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| gone())?;
    if bound && !from.here {
        note(c, "misplaced", Some(&user), &from.shown(), "");
        return Err(gone());
    }
    if now - seen > 5 * 60_000 {
        c.execute("UPDATE sessions SET seen=?,addr=? WHERE id=?", params![now, from.shown(), id])?;
    }
    Ok(Who { user, session: id.into(), from: from.clone() })
}

/// Ends sessions, and everything that hangs on them: open connections and films on their way.
fn end(app: &App, cond: &str, args: &[&dyn rusqlite::types::ToSql]) -> R<usize> {
    let gone: Vec<(String, String)> = {
        let c = app.db.lock();
        let mut q = c.prepare(&format!("SELECT id,user FROM sessions WHERE {cond}"))?;
        let l = q.query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        c.execute(&format!("DELETE FROM sessions WHERE {cond}"), args)?;
        l
    };
    app.hang_up(|_, s| gone.iter().any(|g| g.0 == s));
    let mut who: Vec<_> = gone.iter().map(|g| &g.1).collect();
    who.sort();
    who.dedup();
    for u in who {
        // Their other sessions simply ask again and get a new ticket.
        rpc::cut_everywhere(app, u)?;
    }
    Ok(gone.len())
}

fn check_two(c: &Connection, app: &App, user: &str, code: &str) -> R<bool> {
    let (sealed, last): (Option<Vec<u8>>, i64) =
        c.query_row("SELECT totp,totp_step FROM users WHERE id=?", [user], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let Some(secret) = sealed.and_then(|s| auth::unseal(&app.seal, user, &s)) else { return Ok(false) };
    let code: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    if code.len() == 6 {
        // Each code works once, also within its half minute.
        let Some(step) = auth::totp_step(&secret, &code, now_ms() / 1000, last) else { return Ok(false) };
        c.execute("UPDATE users SET totp_step=? WHERE id=?", params![step, user])?;
        return Ok(true);
    }
    let used = c.execute("DELETE FROM recovery WHERE user=? AND hash=?", params![user, auth::token_hash(&code)])? > 0;
    if used {
        let left: i64 = c.query_row("SELECT count(*) FROM recovery WHERE user=?", [user], |r| r.get(0))?;
        note(c, "recovery", Some(user), "", &left.to_string());
    }
    Ok(used)
}
fn has_two(c: &Connection, user: &str) -> R<bool> {
    Ok(c.query_row("SELECT totp IS NOT NULL FROM users WHERE id=?", [user], |r| r.get(0))?)
}
fn new_codes(c: &Connection, user: &str) -> R<Vec<String>> {
    let l: Vec<String> = (0..10).map(|_| auth::code(3)).collect();
    c.execute("DELETE FROM recovery WHERE user=?", [user])?;
    for x in &l {
        c.execute("INSERT INTO recovery VALUES(?,?)", params![user, auth::token_hash(&x.replace('-', ""))])?;
    }
    Ok(l)
}

fn too_many(wait: u64) -> ApiError {
    let t = if wait > 90 { format!("{} minutes", wait.div_ceil(60)) } else { format!("{wait} seconds") };
    ApiError(StatusCode::TOO_MANY_REQUESTS, format!("Too many attempts. Wait {t} and try again."))
}
/// What the interface looks for to ask for the second step.
pub const SECOND: &str = "Enter the six digits from your authenticator app, or a recovery code.";

pub fn login(app: &App, from: &From, v: Value) -> R<Value> {
    #[derive(Deserialize)]
    struct A {
        username: String,
        password: String,
        #[serde(default)]
        second: String,
        #[serde(default)]
        device: String,
    }
    let a: A = de(v)?;
    let (name, net) = (a.username.trim().to_lowercase(), network(from.ip));
    let name: String = name.chars().take(40).collect();
    let (row, known) = {
        let c = app.db.lock();
        let row: Option<(String, String, bool)> = c
            .query_row("SELECT id,pass,blocked FROM users WHERE username=?", [&name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let known = match &row {
            Some(r) => {
                c.query_row("SELECT count(*)>0 FROM sessions WHERE user=? AND addr=?", [&r.0, &from.shown()], |r| r.get(0))?
            }
            None => false,
        };
        (row, known)
    };
    let id = row.as_ref().map(|r| r.0.clone());
    if !from.here {
        let wait = app.wrong.lock().wait(&name, &net, known);
        if wait > 0 {
            note(&app.db.lock(), "slowed", id.as_deref(), &from.shown(), "");
            return Err(too_many(wait));
        }
    }
    let no = |why: &str| {
        app.wrong.lock().add(&name, &net);
        // The name is only written down when there is such an account: people type passwords into the wrong box.
        note(&app.db.lock(), "failed", id.as_deref(), &from.shown(), why);
    };
    // Spend the same time whether or not the account exists.
    let ok = match &row {
        Some(r) => auth::check_password(&a.password, &r.1) && !r.2,
        None => {
            auth::hash_password(&a.password);
            false
        }
    };
    if !ok {
        no("");
        return Err(ApiError(StatusCode::UNAUTHORIZED, "Wrong username or password.".into()));
    }
    let id = row.unwrap().0;
    let two = has_two(&app.db.lock(), &id)?;
    if two {
        if a.second.trim().is_empty() {
            return Err(ApiError(StatusCode::UNAUTHORIZED, SECOND.into()));
        }
        let right = check_two(&app.db.lock(), app, &id, &a.second)?;
        if !right {
            no("second");
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "That code isn't right. Enter the six digits from your authenticator app, or a recovery code.".into(),
            ));
        }
    }
    app.wrong.lock().clear(&name, &net);
    let c = app.db.lock();
    note(&c, "signin", Some(&id), &from.shown(), if known { "" } else { "new" });
    open_session(&c, &id, from, &device(&a.device))
}
pub fn device(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || " .,-()".contains(*c)).take(60).collect()
}

/// Calls that work on a password, which is slow on purpose.
pub fn slow(m: &str) -> bool {
    matches!(m, "password.change" | "room.create" | "room.join" | "room.update") || m.starts_with("two.")
}
pub fn is_ours(m: &str) -> bool {
    matches!(m, "logout" | "password.change") || ["session.", "two.", "host.admin."].iter().any(|p| m.starts_with(p))
}

pub fn call(app: &App, who: &Who, method: &str, v: Value) -> R<Value> {
    let me = who.user.as_str();
    let ok = || Ok(json!({}));
    // Asked again before anything that would let a stranger at an unlocked PC, or with a stolen session, take over.
    let password = |p: &str| -> R<()> {
        let net = network(who.from.ip);
        let key = format!("again:{me}");
        let wait = app.wrong.lock().wait(&key, &net, true);
        if wait > 0 {
            return Err(too_many(wait));
        }
        let h: String = app.db.lock().query_row("SELECT pass FROM users WHERE id=?", [me], |r| r.get(0))?;
        if !auth::check_password(p, &h) {
            app.wrong.lock().add(&key, &net);
            note(&app.db.lock(), "failed", Some(me), &who.from.shown(), "again");
            return Err(ApiError::bad("Your current password is wrong."));
        }
        app.wrong.lock().clear(&key, &net);
        Ok(())
    };
    #[derive(Deserialize)]
    struct Pass {
        password: String,
        #[serde(default)]
        code: String,
    }
    match method {
        "logout" => {
            #[derive(Deserialize)]
            struct A {
                token: String,
            }
            let a: A = de(v)?;
            let h = auth::token_hash(&a.token);
            end(app, "?1 IN (hash,next,prev) AND user=?2", &[&h, &me])?;
            note(&app.db.lock(), "signout", Some(me), &who.from.shown(), "");
            ok()
        }
        "password.change" => {
            #[derive(Deserialize)]
            struct A {
                old: String,
                new: String,
            }
            let a: A = de(v)?;
            good_password(&a.new, "")?;
            password(&a.old)?;
            let h = auth::hash_password(&a.new);
            app.db.lock().execute("UPDATE users SET pass=? WHERE id=?", [&h, me])?;
            end(app, "user=?", &[&me])?;
            let c = app.db.lock();
            note(&c, "password", Some(me), &who.from.shown(), "");
            open_session(&c, me, &who.from, "")
        }

        // The app does this by itself now and then, so a token copied from it is worth little for long. The old one
        // counts until the new one is first used, in case the answer never arrives.
        "session.renew" => {
            // Apps do it twice a day. Anyone in more of a hurry is up to something.
            if !app.limiter.lock().allow(&format!("renew:{}", who.session), 6.0, 0.002) {
                return Err(too_many(600));
            }
            let t = auth::random_token();
            app.db.lock().execute("UPDATE sessions SET next=? WHERE id=?", params![auth::token_hash(&t), who.session])?;
            Ok(json!({"token": t}))
        }
        "session.list" => {
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT id,device,addr,created,seen,id=?2 FROM sessions WHERE user=?1 AND expires>?3 ORDER BY seen DESC",
            )?;
            let l: Vec<Value> = q
                .query_map(params![me, who.session, now_ms()], |r| {
                    Ok(json!({"id": r.get::<_, String>(0)?, "device": r.get::<_, String>(1)?, "addr": r.get::<_, String>(2)?,
                        "created": r.get::<_, i64>(3)?, "seen": r.get::<_, i64>(4)?, "current": r.get::<_, bool>(5)?}))
                })?
                .collect::<Result<_, _>>()?;
            Ok(json!(l))
        }
        // One of them, or all but this one.
        "session.end" => {
            #[derive(Deserialize)]
            struct A {
                id: Option<String>,
            }
            let a: A = de(v)?;
            let n = match &a.id {
                Some(id) => end(app, "user=? AND id=?", &[&me, id])?,
                None => end(app, "user=? AND id<>?", &[&me, &who.session])?,
            };
            note(&app.db.lock(), "ended", Some(me), &who.from.shown(), &n.to_string());
            Ok(json!({"ended": n}))
        }

        "two.status" => {
            let c = app.db.lock();
            let left: i64 = c.query_row("SELECT count(*) FROM recovery WHERE user=?", [me], |r| r.get(0))?;
            Ok(json!({"on": has_two(&c, me)?, "codes": left}))
        }
        "two.begin" => {
            let a: Pass = de(v)?;
            password(&a.password)?;
            let c = app.db.lock();
            if has_two(&c, me)? {
                return Err(ApiError::bad("Two-step sign-in is already on."));
            }
            let secret = auth::totp_secret();
            c.execute("UPDATE users SET totp_new=? WHERE id=?", params![auth::seal(&app.seal, me, &secret), me])?;
            let name: String = c.query_row("SELECT username FROM users WHERE id=?", [me], |r| r.get(0))?;
            let (key, uri) = auth::totp_uri(&name, &secret);
            Ok(json!({"key": key, "uri": uri, "qr": auth::qr(&uri)}))
        }
        // It only counts once their app has shown a right code, so nobody locks themselves out.
        "two.confirm" => {
            #[derive(Deserialize)]
            struct A {
                code: String,
            }
            let a: A = de(v)?;
            if !app.limiter.lock().allow(&format!("two:{me}"), 10.0, 0.1) {
                return Err(too_many(10));
            }
            let codes = {
                let mut g = app.db.lock();
                let c = g.transaction()?;
                let new: Option<Vec<u8>> = c
                    .query_row("SELECT totp_new FROM users WHERE id=? AND totp IS NULL", [me], |r| r.get(0))
                    .optional()?
                    .flatten();
                let secret = new
                    .as_ref()
                    .and_then(|s| auth::unseal(&app.seal, me, s))
                    .ok_or_else(|| ApiError::bad("Start again: that took too long."))?;
                let code: String = a.code.chars().filter(|c| c.is_ascii_digit()).collect();
                let step = auth::totp_step(&secret, &code, now_ms() / 1000, 0).ok_or_else(|| {
                    ApiError::bad("That code isn't right. Check that the clock on your phone is set automatically.")
                })?;
                c.execute("UPDATE users SET totp=totp_new,totp_new=NULL,totp_step=? WHERE id=?", params![step, me])?;
                let codes = new_codes(&c, me)?;
                note(&c, "two-on", Some(me), &who.from.shown(), "");
                c.commit()?;
                codes
            };
            // Whoever got in with the password alone has to come in again.
            end(app, "user=? AND id<>?", &[&me, &who.session])?;
            Ok(json!({"codes": codes}))
        }
        "two.off" | "two.codes" => {
            let a: Pass = de(v)?;
            password(&a.password)?;
            let c = app.db.lock();
            if !has_two(&c, me)? {
                return Err(ApiError::bad("Two-step sign-in isn't on."));
            }
            let (key, net) = (format!("two:{me}"), network(who.from.ip));
            let wait = app.wrong.lock().wait(&key, &net, true);
            if wait > 0 {
                return Err(too_many(wait));
            }
            if !check_two(&c, app, me, &a.code)? {
                app.wrong.lock().add(&key, &net);
                return Err(ApiError::bad(
                    "That code isn't right. Enter the six digits from your authenticator app, or a recovery code.",
                ));
            }
            app.wrong.lock().clear(&key, &net);
            if method == "two.off" && app.standalone && admin(&c)? == me {
                return Err(ApiError::bad("The owner of this server needs two-step sign-in, so it stays on."));
            }
            if method == "two.codes" {
                note(&c, "codes", Some(me), &who.from.shown(), "");
                return Ok(json!({"codes": new_codes(&c, me)?}));
            }
            c.execute("UPDATE users SET totp=NULL,totp_new=NULL WHERE id=?", [me])?;
            c.execute("DELETE FROM recovery WHERE user=?", [me])?;
            note(&c, "two-off", Some(me), &who.from.shown(), "");
            ok()
        }
        m if m.starts_with("host.admin.") => host(app, who, m, v),
        _ => Err(ApiError::bad(format!("Unknown method {method}."))),
    }
}

/// Everything that rules over the whole host. Only its owner may, and only from the app on the host's own PC: a stolen
/// password or session of theirs gives nobody any of this over the network.
fn host(app: &App, who: &Who, method: &str, v: Value) -> R<Value> {
    let me = who.user.as_str();
    if !who.from.here || admin(&app.db.lock())? != me {
        note(&app.db.lock(), "denied", Some(me), &who.from.shown(), "");
        let t = if app.standalone {
            "This server is managed in 123 Server Hub, not from the app."
        } else {
            "Only the host can do that, on the host's own PC."
        };
        return Err(ApiError(StatusCode::FORBIDDEN, t.into()));
    }
    rule(app, Some(who), method, v)
}
/// The same without asking who: `None` is the program that runs this server.
pub(crate) fn rule(app: &App, who: Option<&Who>, method: &str, v: Value) -> R<Value> {
    let ok = || Ok(json!({}));
    let (me, session) = who.map_or(("", ""), |w| (w.user.as_str(), w.session.as_str()));
    let by = if who.is_some() { "" } else { "Server Hub" };
    let mine = who.map(|w| w.user.as_str());
    #[derive(Deserialize)]
    struct U {
        user: String,
        #[serde(default)]
        on: bool,
    }
    match method {
        "host.admin.overview" => {
            let live = app.connected_from();
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT u.id,u.blocked,u.totp IS NOT NULL,u.created,(SELECT count(*) FROM sessions WHERE user=u.id AND expires>?1),
                   (SELECT max(seen) FROM sessions WHERE user=u.id),(SELECT group_concat(r.name,', ') FROM members m JOIN rooms r ON r.id=m.room WHERE m.user=u.id)
                 FROM users u ORDER BY u.created",
            )?;
            type Row = (String, bool, bool, i64, i64, Option<i64>, Option<String>);
            let l: Vec<Row> = q
                .query_map([now_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
                .collect::<Result<_, _>>()?;
            let mut people = vec![];
            for (id, blocked, two, created, sessions, seen, rooms) in l {
                let at: Vec<&String> = live.iter().filter(|x| x.0 == id).map(|x| &x.1).collect();
                people.push(json!({"user": rpc::user(app, &c, &id)?, "blocked": blocked, "two": two, "created": created, "sessions": sessions, "seen": seen, "rooms": rooms, "connected": at}));
            }
            let count = |s: &str| c.query_row(s, params![now_ms() - DAY], |r| r.get::<_, i64>(0));
            let links: i64 = c.query_row(
                "SELECT count(*) FROM invites WHERE expires>? AND (uses_left IS NULL OR uses_left>0)",
                [now_ms()],
                |r| r.get(0),
            )?;
            Ok(json!({"people": people, "links": links,
                "failed": count("SELECT count(*) FROM security WHERE at>? AND kind IN ('failed','slowed')")?,
                "refused": app.gate.view()}))
        }
        "host.admin.events" => {
            #[derive(Deserialize)]
            struct A {
                before: Option<i64>,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT s.id,s.at,s.kind,u.display_name,s.addr,s.detail FROM security s LEFT JOIN users u ON u.id=s.user WHERE s.id<? ORDER BY s.id DESC LIMIT 60",
            )?;
            let l: Vec<Value> = q
                .query_map([a.before.unwrap_or(i64::MAX)], |r| {
                    Ok(json!({"id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "kind": r.get::<_, String>(2)?, "who": r.get::<_, Option<String>>(3)?,
                        "addr": r.get::<_, String>(4)?, "detail": r.get::<_, String>(5)?}))
                })?
                .collect::<Result<_, _>>()?;
            Ok(json!(l))
        }
        // Blocked accounts keep their data, so a mistake can be undone, but nothing lets them in.
        "host.admin.block" => {
            let a: U = de(v)?;
            if a.user == me {
                return Err(ApiError::bad("You can't block yourself."));
            }
            let n = app.db.lock().execute("UPDATE users SET blocked=? WHERE id=?", params![a.on, a.user])?;
            if n == 0 {
                return Err(ApiError::hidden());
            }
            if a.on {
                end(app, "user=?", &[&a.user])?;
                app.db.lock().execute("DELETE FROM invites WHERE by=?", [&a.user])?;
            }
            note(&app.db.lock(), if a.on { "blocked" } else { "unblocked" }, Some(&a.user), by, "");
            rpc::presence(app, &a.user);
            ok()
        }
        "host.admin.signout" => {
            let a: U = de(v)?;
            let n = end(app, "user=? AND id<>?", &[&a.user, &session])?;
            note(&app.db.lock(), "ended", Some(&a.user), by, &n.to_string());
            Ok(json!({"ended": n}))
        }
        // Closes their connections. They may come back with the session they have.
        "host.admin.disconnect" => {
            app.hang_up(|_, s| s != session);
            ok()
        }
        "host.admin.signout_all" => {
            let n = end(app, "id<>?", &[&session])?;
            note(&app.db.lock(), "ended-all", mine, by, &n.to_string());
            Ok(json!({"ended": n}))
        }
        "host.admin.links" => {
            let n = app.db.lock().execute("DELETE FROM invites", [])?;
            note(&app.db.lock(), "links", mine, by, &n.to_string());
            Ok(json!({"removed": n}))
        }
        _ => Err(ApiError::bad(format!("Unknown method {method}."))),
    }
}
/// Everything an emergency stop takes back, before the doors close: sessions, invitations, tickets, connections.
/// Only the host's own session on this PC stays, which never works from anywhere else.
pub fn stop_everything(app: &App) -> R<()> {
    end(app, "here=0", &[])?;
    {
        let c = app.db.lock();
        c.execute("DELETE FROM invites", [])?;
        note(&c, "emergency", None, "", "");
    }
    app.hang_up(|_, _| true);
    let mut l = app.live.lock();
    l.flows.clear();
    l.relays.clear();
    Ok(())
}

/// Length is what matters. The rest only turns away what guessers try first.
pub fn good_password(p: &str, name: &str) -> R<()> {
    let n = p.chars().count();
    if n < 8 {
        return Err(ApiError::bad("Use a password of at least 8 characters."));
    }
    if n > 200 {
        return Err(ApiError::bad("Use a password of at most 200 characters."));
    }
    let low = p.to_lowercase();
    let first = low.chars().next();
    let runs = low.chars().all(|c| Some(c) == first)
        || "01234567890123456789 abcdefghijklmnopqrstuvwxyz qwertyuiopasdfghjklzxcvbnm".contains(&low);
    let common = [
        "password",
        "password1",
        "password123",
        "passw0rd",
        "iloveyou",
        "11223344",
        "12341234",
        "1q2w3e4r",
        "qwerty123",
        "afterlight",
        "letmein123",
        "welcome1",
        "football",
        "baseball",
        "superman",
        "princess",
        "sunshine",
        "trustno1",
        "abcd1234",
        "1234qwer",
    ];
    if runs || common.contains(&low.as_str()) || (!name.is_empty() && low == name.to_lowercase()) {
        return Err(ApiError::bad("That password is among the first a guesser tries. Choose another."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn from(ip: &str, here: bool) -> From {
        From { ip: ip.parse().unwrap(), here }
    }
    fn person(a: &App, name: &str, code: &str, f: &From) -> Who {
        let v = json!({"username": name, "display_name": name, "password": "long enough", "code": code});
        who(a, &rpc::register(a, f, v).unwrap(), f)
    }
    fn who(a: &App, v: &Value, f: &From) -> Who {
        match session(&a.db.lock(), &auth::token_hash(v["token"].as_str().unwrap()), f).unwrap() {
            Token::Good(w) => w,
            Token::Copied(_) => panic!("copied"),
        }
    }
    fn setup() -> (App, Who, Who) {
        let a = crate::test_app();
        let own = person(&a, "owner", "SETUP", &from("127.0.0.1", true));
        let room = rpc::call(&a, &own.user, "room.create", json!({"name": "R", "ask": false})).unwrap()["id"].clone();
        let code =
            rpc::call(&a, &own.user, "invite.create", json!({"room": room})).unwrap()["code"].as_str().unwrap().to_string();
        let m = person(&a, "member", &code, &from("192.168.1.20", false));
        rpc::call(&a, &m.user, "room.join", json!({"code": code})).unwrap();
        (a, own, m)
    }
    fn enter(a: &App, f: &From, name: &str, pass: &str, second: &str) -> R<Value> {
        login(a, f, json!({"username": name, "password": pass, "second": second, "device": "Windows <b>"}))
    }
    fn still(a: &App, w: &Who) -> bool {
        alive(&a.db.lock(), &w.session, &w.from).is_ok()
    }

    #[test]
    fn guessing_gets_slower_and_locks_nobody_out() {
        let (a, ..) = setup();
        let (bad, home) = (from("192.168.1.66", false), from("192.168.1.20", false));
        for _ in 0..5 {
            assert_eq!(enter(&a, &bad, "member", "a wrong guess", "").unwrap_err().0, StatusCode::UNAUTHORIZED);
        }
        // Even the right password has to wait there now, and the answer says for how long.
        let e = enter(&a, &bad, "MEMBER ", "long enough", "").unwrap_err();
        assert!(e.0 == StatusCode::TOO_MANY_REQUESTS && e.1.contains("seconds"), "{e:?}");
        assert!(enter(&a, &home, "member", "long enough", "").is_ok(), "their own PC isn't held up");
        // Guessing from many places slows down as well, but never for long, nor where they already signed in.
        for i in 0..30 {
            let _ = enter(&a, &from(&format!("10.0.{i}.1"), false), "member", "a wrong guess", "");
        }
        assert_eq!(
            enter(&a, &from("10.9.9.9", false), "member", "long enough", "").unwrap_err().0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert!(a.wrong.lock().wait("member", "10.9.9.9", false) <= 30);
        assert!(enter(&a, &home, "member", "long enough", "").is_ok());
        // A name without an account behaves the same, so nobody learns which exist.
        for _ in 0..5 {
            assert_eq!(enter(&a, &bad, "nobody", "a wrong guess", "").unwrap_err().1, "Wrong username or password.");
        }
        assert_eq!(enter(&a, &bad, "nobody", "a wrong guess", "").unwrap_err().0, StatusCode::TOO_MANY_REQUESTS);
        let l: String =
            a.db.lock()
                .query_row("SELECT group_concat(kind||coalesce(user,'')||addr||detail) FROM security", [], |r| r.get(0))
                .unwrap();
        assert!(l.contains("failed") && !l.contains("nobody") && !l.contains("guess"), "{l}");
        // One IPv6 line is one guesser.
        assert_eq!(network("2a01:1:2:3::9".parse().unwrap()), network("2a01:1:2:3:4:5:6:7".parse().unwrap()));
        assert_eq!(network("::ffff:10.0.0.1".parse().unwrap()), "10.0.0.1");
    }
    /// The app joins right after making an account, also when a standalone server's setup code made it.
    #[test]
    fn the_setup_code_makes_one_owner_and_opens_no_room() {
        let (a, own, m) = setup();
        let join = |u: &Who| rpc::call(&a, &u.user, "room.join", json!({"code": "SETUP"}));
        assert_eq!(join(&own).unwrap(), json!({}));
        assert!(join(&m).is_err());
        let v = json!({"username": "thief", "display_name": "T", "password": "long enough", "code": "SETUP"});
        assert!(rpc::register(&a, &from("10.0.0.9", false), v).is_err());
    }
    #[test]
    fn sessions_can_be_seen_and_ended() {
        let (a, _, m) = setup();
        let far = from("100.64.0.9", false);
        let b = who(&a, &enter(&a, &far, "member", "long enough", "").unwrap(), &far);
        let l = call(&a, &m, "session.list", json!({})).unwrap();
        assert_eq!(l.as_array().unwrap().len(), 2);
        let other = l.as_array().unwrap().iter().find(|s| s["current"] == false).unwrap().clone();
        assert_eq!((&other["addr"], &other["device"]), (&json!("100.64.0.9"), &json!("Windows b")));
        assert!(!l.to_string().contains("hash"));
        // Nobody ends somebody else's.
        let (_, own) = (0, who(&a, &enter(&a, &far, "owner", "long enough", "").unwrap(), &far));
        assert_eq!(call(&a, &own, "session.end", json!({"id": other["id"]})).unwrap()["ended"], 0);
        assert!(still(&a, &b));
        assert_eq!(call(&a, &m, "session.end", json!({"id": other["id"]})).unwrap()["ended"], 1);
        assert!(!still(&a, &b) && still(&a, &m));
        // A new password ends every other one, and needs the old one.
        let b = who(&a, &enter(&a, &far, "member", "long enough", "").unwrap(), &far);
        assert!(call(&a, &m, "password.change", json!({"old": "nope nope", "new": "something else"})).is_err());
        assert!(call(&a, &m, "password.change", json!({"old": "long enough", "new": "password123"})).is_err());
        assert!(still(&a, &b));
        let n =
            who(&a, &call(&a, &m, "password.change", json!({"old": "long enough", "new": "something else"})).unwrap(), &m.from);
        assert!(!still(&a, &b) && !still(&a, &m) && still(&a, &n));
        // Unused ones end by themselves.
        a.db.lock().execute("UPDATE sessions SET seen=? WHERE id=?", params![now_ms() - UNUSED - 1, n.session]).unwrap();
        assert!(!still(&a, &n));
        for _ in 0..20 {
            enter(&a, &far, "member", "something else", "").unwrap();
        }
        let n: i64 = a.db.lock().query_row("SELECT count(*) FROM sessions WHERE user=?", [&m.user], |r| r.get(0)).unwrap();
        assert_eq!(n, SESSIONS as i64);
    }
    #[test]
    fn a_copied_token_gives_itself_away() {
        let (a, _, m) = setup();
        let far = from("100.64.0.9", false);
        let t1 = enter(&a, &far, "member", "long enough", "").unwrap()["token"].as_str().unwrap().to_string();
        // As a request does it.
        let try_ = |t: &str| {
            let found = session(&a.db.lock(), &auth::token_hash(t), &far)?;
            match found {
                Token::Good(w) => Ok(w),
                Token::Copied(id) => end_copied(&a, &id),
            }
        };
        let renew = |t: &str| {
            let w = try_(t).unwrap();
            call(&a, &w, "session.renew", json!({})).unwrap()["token"].as_str().unwrap().to_string()
        };
        // An answer that got lost costs nothing: the old one still counts, and the lost one doesn't.
        let lost = renew(&t1);
        let t2 = renew(&t1);
        assert!(try_(&t1).is_ok() && try_(&lost).is_err());
        let w = try_(&t2).unwrap();
        assert!(try_(&t1).is_ok(), "what was on its way still arrives");
        a.db.lock().execute("UPDATE sessions SET turned=turned-?", [OVERLAP + 1]).unwrap();
        assert!(still(&a, &w));
        assert!(try_(&t1).is_err());
        assert!(!still(&a, &w) && try_(&t2).is_err(), "nobody can tell who the thief is, so it ends for both");
        assert!(still(&a, &m), "other sessions stay");
        let n: i64 = a.db.lock().query_row("SELECT count(*) FROM security WHERE kind='copied'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        // A thief who exchanges it twice at once doesn't hide it either, and what they opened is closed.
        let t1 = enter(&a, &far, "member", "long enough", "").unwrap()["token"].as_str().unwrap().to_string();
        let n1 = renew(&t1);
        let n2 = renew(&n1);
        let thief = try_(&n2).unwrap();
        assert!(try_(&t1).is_err());
        assert!(!still(&a, &thief) && try_(&n2).is_err() && try_(&n1).is_err());
        // Signing out works with any of them.
        let t1 = enter(&a, &far, "member", "long enough", "").unwrap()["token"].as_str().unwrap().to_string();
        let t2 = renew(&t1);
        let w = try_(&t2).unwrap();
        call(&a, &w, "logout", json!({"token": t1})).unwrap();
        assert!(!still(&a, &w));
    }
    #[test]
    fn the_hosts_account_away_from_home_lasts_a_day() {
        let (a, own, m) = setup();
        let far = from("100.64.0.9", false);
        let away = who(&a, &enter(&a, &far, "owner", "long enough", "").unwrap(), &far);
        let left = |w: &Who| -> i64 {
            a.db.lock().query_row("SELECT expires-created FROM sessions WHERE id=?", [&w.session], |r| r.get(0)).unwrap()
        };
        assert!(left(&away) <= OWNER_AWAY + 1000 && left(&own) > 20 * DAY && left(&m) > 20 * DAY);
    }
    #[test]
    fn invented_names_dont_stop_the_counting() {
        let mut w = Wrong::default();
        for i in 0..Wrong::MOST / 2 {
            w.add(&format!("nobody{i}"), "a");
        }
        for _ in 0..6 {
            w.add("owner", "b");
        }
        assert!(w.0.len() <= Wrong::MOST && w.0["owner@b"].0 == 6 && w.wait("owner", "b", true) > 0);
        // More of them don't push out the one that counts.
        for i in 0..100 {
            w.add(&format!("more{i}"), "a");
        }
        assert!(w.0.len() <= Wrong::MOST && w.0["owner@b"].0 == 6);
    }
    #[test]
    fn asking_again_for_the_password_is_limited_too() {
        let (a, _, m) = setup();
        for _ in 0..5 {
            assert!(
                call(&a, &m, "password.change", json!({"old": "nope nope", "new": "something else"}))
                    .unwrap_err()
                    .1
                    .contains("wrong")
            );
        }
        let e = call(&a, &m, "password.change", json!({"old": "long enough", "new": "something else"})).unwrap_err();
        assert_eq!(e.0, StatusCode::TOO_MANY_REQUESTS);
    }
    #[test]
    fn two_steps() {
        let (a, _, m) = setup();
        let far = from("100.64.0.9", false);
        let old = who(&a, &enter(&a, &far, "member", "long enough", "").unwrap(), &far);
        assert!(call(&a, &m, "two.begin", json!({"password": "a wrong guess"})).is_err());
        call(&a, &m, "two.begin", json!({"password": "long enough"})).unwrap();
        assert!(enter(&a, &far, "member", "long enough", "").is_ok(), "not on before a code was shown to work");
        let sealed: Vec<u8> = a.db.lock().query_row("SELECT totp_new FROM users WHERE id=?", [&m.user], |r| r.get(0)).unwrap();
        let secret = auth::unseal(&a.seal, &m.user, &sealed).unwrap();
        assert!(!sealed.windows(8).any(|w| secret.windows(8).any(|s| s == w)), "kept locked");
        let step = |off: i64| auth::totp_now(&secret, now_ms() / 1000 + off * 30);
        assert!(call(&a, &m, "two.confirm", json!({"code": "000000"})).is_err());
        let codes = call(&a, &m, "two.confirm", json!({"code": step(-1)})).unwrap()["codes"].clone();
        assert_eq!(codes.as_array().unwrap().len(), 10);
        assert!(!still(&a, &old) && still(&a, &m), "others have to come in again");
        let ask = |second: &str| enter(&a, &far, "member", "long enough", second);
        assert_eq!(ask("").unwrap_err().1, SECOND);
        assert!(ask(&step(-1)).is_err(), "each code works once");
        assert!(ask(&step(0)).is_ok());
        assert!(ask(&step(0)).is_err(), "each code works once");
        let one = codes[0].as_str().unwrap();
        assert!(ask(&one.to_lowercase().replace('-', " ")).is_ok());
        assert!(ask(one).is_err(), "and so does each recovery code");
        assert_eq!(call(&a, &m, "two.status", json!({})).unwrap(), json!({"on": true, "codes": 9}));
        assert!(enter(&a, &far, "member", "a wrong guess", codes[1].as_str().unwrap()).is_err());
        assert!(call(&a, &m, "two.off", json!({"password": "long enough", "code": "123456"})).is_err());
        assert!(call(&a, &m, "two.off", json!({"password": "long enough", "code": codes[1]})).is_ok());
        assert!(ask("").is_ok());
        let l: String = a.db.lock().query_row("SELECT group_concat(kind||detail) FROM security", [], |r| r.get(0)).unwrap();
        assert!(l.contains("two-on") && !l.contains(one));
    }
    #[test]
    fn six_digits_cannot_be_tried_out() {
        let (a, _, m) = setup();
        call(&a, &m, "two.begin", json!({"password": "long enough"})).unwrap();
        a.db.lock().execute("UPDATE users SET totp=totp_new", []).unwrap();
        let far = from("100.64.0.9", false);
        let refused = (0..20)
            .filter(|_| enter(&a, &far, "member", "long enough", "000000").unwrap_err().0 == StatusCode::TOO_MANY_REQUESTS)
            .count();
        assert!(refused >= 15, "{refused}");
    }
    #[test]
    fn only_the_hosts_own_pc_rules_the_host() {
        let (a, own, m) = setup();
        let far = from("100.64.0.9", false);
        let away = who(&a, &enter(&a, &far, "owner", "long enough", "").unwrap(), &far);
        let all = ["overview", "events", "block", "signout", "disconnect", "signout_all", "links", "anything"];
        for w in [&m, &away, &Who { from: from("127.0.0.1", false), ..own.clone() }] {
            for k in all {
                let e = call(&a, w, &format!("host.admin.{k}"), json!({"user": m.user, "on": true})).unwrap_err();
                assert_eq!(e.0, StatusCode::FORBIDDEN, "{k}");
            }
        }
        // Their session from this PC is worth nothing anywhere else.
        assert!(alive(&a.db.lock(), &own.session, &far).is_err());
        assert!(alive(&a.db.lock(), &own.session, &from("127.0.0.1", false)).is_err());
        assert!(still(&a, &own));
        let v = call(&a, &own, "host.admin.overview", json!({})).unwrap();
        assert_eq!(v["people"].as_array().unwrap().len(), 2);
        assert!(
            call(&a, &own, "host.admin.events", json!({})).unwrap().as_array().unwrap().iter().any(|e| e["kind"] == "denied")
        );
        // Blocking ends everything at once, and lifting it brings back nothing but the right to sign in.
        let on = |on: bool| call(&a, &own, "host.admin.block", json!({"user": m.user, "on": on}));
        assert!(call(&a, &own, "host.admin.block", json!({"user": own.user, "on": true})).is_err());
        on(true).unwrap();
        assert!(!still(&a, &m));
        assert_eq!(enter(&a, &far, "member", "long enough", "").unwrap_err().1, "Wrong username or password.");
        on(false).unwrap();
        assert!(!still(&a, &m));
        let m = who(&a, &enter(&a, &far, "member", "long enough", "").unwrap(), &far);
        call(&a, &own, "host.admin.signout_all", json!({})).unwrap();
        assert!(!still(&a, &m) && !still(&a, &away) && still(&a, &own));
        stop_everything(&a).unwrap();
        let n: i64 = a.db.lock().query_row("SELECT count(*) FROM invites", [], |r| r.get(0)).unwrap();
        assert!(n == 0 && still(&a, &own));
    }
}
