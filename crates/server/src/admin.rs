//! What the program that runs a standalone server may ask of it, such as 123 Server Hub.
//!
//! The requests come through standard input and the answers go to standard output, so only the program that started
//! this one can ask: there is no address, no file and no secret that anyone else could find. Whoever runs the program
//! could also open its database, so nothing here is a way to more.
use crate::{ApiError, App, R, Running, account, auth, rpc, rpc::de};
use afterlight_protocol::{InviteLink, now_ms};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::Ordering::Relaxed;

/// Starts every answer. The log goes to the other output then, so nothing in it can pass for an answer.
pub const MARK: &str = "\u{1e}afterlight ";

#[derive(Deserialize)]
struct Ask {
    id: u64,
    #[serde(rename = "do")]
    what: String,
    #[serde(default)]
    with: Value,
}
/// One line in, one line out. Something that isn't a request gets no answer.
pub fn answer(s: &Running, line: &str) -> Option<String> {
    let a: Ask = serde_json::from_str(line).ok()?;
    let r = call(s, &a.what, if a.with.is_null() { json!({}) } else { a.with });
    let v = match r {
        Ok(v) => json!({"id": a.id, "ok": v}),
        Err(e) => json!({"id": a.id, "error": e.1}),
    };
    Some(format!("{MARK}{v}"))
}

fn log(app: &App, kind: &str, user: Option<&str>, detail: &str) {
    account::note(&app.db.lock(), kind, user, "Server Hub", detail);
}

fn call(s: &Running, what: &str, v: Value) -> R<Value> {
    let app = &s.app;
    let ok = || Ok(json!({}));
    #[derive(Deserialize)]
    struct U {
        user: String,
    }
    #[derive(Deserialize)]
    struct Room {
        room: String,
    }
    match what {
        "status" => status(s),
        "people" => account::rule(app, None, "host.admin.overview", v),
        "events" => account::rule(app, None, "host.admin.events", v),
        "block" => account::rule(app, None, "host.admin.block", v),
        "signout" => account::rule(app, None, "host.admin.signout", v),
        "signout_all" => account::rule(app, None, "host.admin.signout_all", v),
        "disconnect" => account::rule(app, None, "host.admin.disconnect", v),
        // A new password that they change afterwards. It is shown once and written down nowhere.
        "password" => {
            let a: U = de(v)?;
            let new = auth::code(4);
            let n = app.db.lock().execute("UPDATE users SET pass=? WHERE id=?", params![auth::hash_password(&new), a.user])?;
            if n == 0 {
                return Err(ApiError::hidden());
            }
            account::rule(app, None, "host.admin.signout", json!({"user": a.user}))?;
            log(app, "password", Some(&a.user), "");
            Ok(json!({"password": new}))
        }
        // For a lost phone. The owner has to set it up again before anything else.
        "two_reset" => {
            let a: U = de(v)?;
            {
                let c = app.db.lock();
                if c.execute("UPDATE users SET totp=NULL,totp_new=NULL WHERE id=?", [&a.user])? == 0 {
                    return Err(ApiError::hidden());
                }
                c.execute("DELETE FROM recovery WHERE user=?", [&a.user])?;
            }
            account::rule(app, None, "host.admin.signout", json!({"user": a.user}))?;
            log(app, "two-off", Some(&a.user), "");
            ok()
        }

        "rooms" => {
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT r.id,r.name,r.created,r.member_limit,r.pass IS NOT NULL,r.ask,(SELECT count(*) FROM members WHERE room=r.id),
                   (SELECT u.display_name FROM members m JOIN users u ON u.id=m.user WHERE m.room=r.id AND m.role='owner'),
                   (SELECT count(*) FROM media WHERE room=r.id) FROM rooms r ORDER BY r.name COLLATE NOCASE",
            )?;
            let mut l: Vec<Value> = q
                .query_map([], |r| {
                    Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "created": r.get::<_, i64>(2)?, "limit": r.get::<_, i64>(3)?,
                        "password": r.get::<_, bool>(4)?, "ask": r.get::<_, bool>(5)?, "members": r.get::<_, i64>(6)?, "owner": r.get::<_, Option<String>>(7)?, "films": r.get::<_, i64>(8)?}))
                })?
                .collect::<Result<_, _>>()?;
            let live = app.live.lock();
            for x in &mut l {
                let id = x["id"].as_str().unwrap_or("").to_string();
                x["here"] = live.conns.values().filter(|v| v.iter().any(|c| c.room.as_deref() == Some(&id))).count().into();
            }
            Ok(json!(l))
        }
        "room_delete" => {
            let a: Room = de(v)?;
            app.changed(&a.room, "deleted");
            let name: Option<String> =
                app.db.lock().query_row("SELECT name FROM rooms WHERE id=?", [&a.room], |r| r.get(0)).optional()?;
            let name = name.ok_or_else(ApiError::hidden)?;
            app.db.lock().execute("DELETE FROM rooms WHERE id=?", [&a.room])?;
            log(app, "room-deleted", None, &name);
            ok()
        }

        "invites" => {
            let c = app.db.lock();
            let mut q = c.prepare(
                "SELECT i.code,i.expires,i.uses_left,r.name,u.display_name FROM invites i JOIN rooms r ON r.id=i.room LEFT JOIN users u ON u.id=i.by
                 WHERE i.expires>? AND (i.uses_left IS NULL OR i.uses_left>0) ORDER BY i.expires",
            )?;
            // Named by a fingerprint of the code: the list is looked at often, and the code itself lets people in.
            let l: Vec<Value> = q
                .query_map([now_ms()], |r| {
                    let code: String = r.get(0)?;
                    Ok(json!({"id": name_of(&code), "starts": code.chars().take(4).collect::<String>(), "expires": r.get::<_, Option<i64>>(1)?,
                        "left": r.get::<_, Option<i64>>(2)?, "room": r.get::<_, String>(3)?, "by": r.get::<_, Option<String>>(4)?}))
                })?
                .collect::<Result<_, _>>()?;
            Ok(json!(l))
        }
        "invite_create" => {
            #[derive(Deserialize)]
            struct A {
                room: String,
                hours: Option<u32>,
                uses: Option<u32>,
            }
            let a: A = de(v)?;
            let owner: Option<String> = app
                .db
                .lock()
                .query_row("SELECT user FROM members WHERE room=? AND role='owner'", [&a.room], |r| r.get(0))
                .optional()?;
            let owner = owner.ok_or_else(ApiError::hidden)?;
            let mut r = rpc::call(app, &owner, "invite.create", json!({"room": a.room, "hours": a.hours, "uses": a.uses}))?;
            let code = r["code"].as_str().unwrap_or("").to_string();
            r["link"] = link(s, code).into();
            r["room"] =
                app.db.lock().query_row("SELECT name FROM rooms WHERE id=?", [&a.room], |r| r.get::<_, String>(0))?.into();
            r["addrs"] = json!(*app.addrs.lock());
            r["fingerprint"] = s.fingerprint.clone().into();
            log(app, "invited", None, "");
            Ok(r)
        }
        "invite_revoke" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            let l: Vec<String> = c.prepare("SELECT code FROM invites")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            let code = l.into_iter().find(|c| name_of(c) == a.id).ok_or_else(ApiError::hidden)?;
            c.execute("DELETE FROM invites WHERE code=?", [&code])?;
            account::note(&c, "links", None, "Server Hub", "1");
            ok()
        }
        "invites_revoke" => account::rule(app, None, "host.admin.links", v),

        // The code goes to whoever asked, and nowhere else. A new one ends the one before.
        "setup_new" => {
            if !s.unclaimed() {
                return Err(ApiError::bad("This server has an owner already, so there is nothing to set up."));
            }
            let code = {
                let mut g = app.setup.lock();
                g.renew();
                g.view().map(|x| x.0.to_string()).unwrap_or_default()
            };
            log(app, "setup-code", None, "");
            Ok(json!({"code": code, "seconds": crate::claim::LIFE.as_secs(), "link": link(s, code.clone())}))
        }
        "relay_limit" => {
            #[derive(Deserialize)]
            struct A {
                mbps: u32,
            }
            let a: A = de(v)?;
            app.relay.limit(a.mbps);
            ok()
        }
        "names" => {
            #[derive(Deserialize)]
            struct A {
                names: Vec<String>,
            }
            let a: A = de(v)?;
            *app.names.lock() = a.names.into_iter().filter(|n| afterlight_protocol::is_address(n)).take(8).collect();
            ok()
        }
        // While a copy is made, the database file itself stays still and what is new goes to the file beside it.
        "backup_begin" => {
            s.still(true).map_err(|e| ApiError::bad(e.to_string()))?;
            ok()
        }
        "backup_end" => {
            s.still(false).map_err(|e| ApiError::bad(e.to_string()))?;
            ok()
        }
        // Everyone is out, and nothing anybody has opens anything any more. Accounts, rooms and the certificate stay.
        "emergency" => {
            s.stop_everything(&s.dir).map_err(|e| ApiError::bad(e.to_string()))?;
            ok()
        }
        _ => Err(ApiError::bad("This version of the server can't do that.")),
    }
}
fn name_of(code: &str) -> String {
    crate::sha256_hex(code.as_bytes())[..16].into()
}
fn link(s: &Running, code: String) -> String {
    InviteLink { h: s.app.addrs.lock().clone(), f: s.fingerprint.clone(), c: code }.encode()
}

fn status(s: &Running) -> R<Value> {
    let app = &s.app;
    let (people, rooms, films, failed, two): (i64, i64, i64, i64, bool) = {
        let c = app.db.lock();
        let n = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0));
        let failed = c.query_row(
            "SELECT count(*) FROM security WHERE at>? AND kind IN ('failed','slowed')",
            [now_ms() - 86_400_000],
            |r| r.get(0),
        )?;
        (
            n("SELECT count(*) FROM users")?,
            n("SELECT count(*) FROM rooms")?,
            n("SELECT count(*) FROM media")?,
            failed,
            account::owner_two(&c),
        )
    };
    let (connected, active, relays) = {
        let l = app.live.lock();
        let mut r: Vec<&String> = l.conns.values().flatten().filter_map(|c| c.room.as_ref()).collect();
        r.sort();
        r.dedup();
        (l.conns.values().filter(|v| !v.is_empty()).count(), r.len(), l.flows.len())
    };
    let (read, sent) = app.gate.traffic();
    let setup = (people == 0).then(|| app.setup.lock().view().map_or(0, |x| x.1.unwrap_or(0)));
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"), "wire": afterlight_protocol::WIRE,
        "fingerprint": s.fingerprint, "port": s.addr.port(), "doors": s.doors(), "addrs": *app.addrs.lock(),
        "claimed": people > 0, "ownerTwo": two, "setupSeconds": setup,
        "people": people, "connected": connected, "rooms": rooms, "activeRooms": active, "films": films, "failed": failed,
        "refused": app.gate.view(), "net": {"read": read, "sent": sent},
        "relay": {"bytes": app.relay.bytes.load(Relaxed), "active": relays, "limitMbps": app.relay.mbps(), "ended": app.relay.ended.load(Relaxed)},
        // As the apps say it. The server never sees these bytes.
        "direct": {"bytes": app.relay.direct.load(Relaxed), "people": app.live.lock().conns.values().flatten().filter(|c| c.flow.0 > 0).count()},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, account::From, start_with};
    use axum::http::StatusCode;

    async fn server(d: &std::path::Path) -> Running {
        let o = Options { standalone: true, closed: true, ..Default::default() };
        start_with(Some(d), "127.0.0.1:47800".parse().unwrap(), o).await.unwrap()
    }
    fn ask(s: &Running, what: &str, with: Value) -> R<Value> {
        let l = answer(s, &json!({"id": 7, "do": what, "with": with}).to_string()).unwrap();
        let v: Value = serde_json::from_str(l.strip_prefix(MARK).unwrap()).unwrap();
        assert_eq!(v["id"], 7);
        match v["error"].as_str() {
            Some(e) => Err(ApiError::bad(e)),
            None => Ok(v["ok"].clone()),
        }
    }
    fn far() -> From {
        From { ip: "100.64.0.9".parse().unwrap(), here: false }
    }
    fn join(s: &Running, name: &str, pass: &str, code: &str) -> R<String> {
        let v = json!({"username": name, "display_name": name, "password": pass, "code": code});
        Ok(rpc::register(&s.app, &far(), v)?["user"].as_str().unwrap().into())
    }
    fn two_on(s: &Running, user: &str) {
        s.app.db.lock().execute("UPDATE users SET totp=x'00' WHERE id=?", [user]).unwrap();
    }

    #[tokio::test]
    async fn setting_up_and_running_a_server() {
        let d = tempfile::tempdir().unwrap();
        let s = server(d.path()).await;
        assert!(answer(&s, "not a request").is_none());
        let st = ask(&s, "status", json!({})).unwrap();
        assert!(st["claimed"] == false && st["setupSeconds"].as_u64().unwrap() > 1700 && st["doors"] == json!([]));
        assert!(!st.to_string().contains(&s.setup_code), "it is only given to whoever asks for it");
        // A new code ends the old one, and the owner needs a strong password.
        let new = ask(&s, "setup_new", json!({})).unwrap();
        let code = new["code"].as_str().unwrap();
        assert!(join(&s, "owner", "a long enough one", &s.setup_code).is_err());
        assert!(join(&s, "owner", "short one", code).unwrap_err().1.contains("12"));
        let own = join(&s, "owner", "a long enough one", code).unwrap();
        assert!(join(&s, "thief", "a long enough one", code).is_err() && ask(&s, "setup_new", json!({})).is_err());
        assert_eq!(account::settled(&s.app, &own).unwrap_err().0, StatusCode::FORBIDDEN);
        two_on(&s, &own);
        account::settled(&s.app, &own).unwrap();

        let room = rpc::call(&s.app, &own, "room.create", json!({"name": "R"})).unwrap()["id"].clone();
        let i = ask(&s, "invite_create", json!({"room": room, "uses": 1})).unwrap();
        let l = ask(&s, "invites", json!({})).unwrap();
        assert!(l.as_array().unwrap().len() == 1 && !l.to_string().contains(i["code"].as_str().unwrap()));
        let m = join(&s, "member", "long enough", i["code"].as_str().unwrap()).unwrap();
        account::settled(&s.app, &m).unwrap();
        ask(&s, "invite_revoke", json!({"id": l[0]["id"]})).unwrap();
        assert_eq!(ask(&s, "invites", json!({})).unwrap(), json!([]));

        let login = |p: &str| account::login(&s.app, &far(), json!({"username": "member", "password": p}));
        ask(&s, "block", json!({"user": m, "on": true})).unwrap();
        assert!(login("long enough").is_err());
        ask(&s, "block", json!({"user": m, "on": false})).unwrap();
        let p = ask(&s, "password", json!({"user": m})).unwrap()["password"].as_str().unwrap().to_string();
        assert!(login("long enough").is_err() && login(&p).is_ok());
        assert_eq!(ask(&s, "people", json!({})).unwrap()["people"].as_array().unwrap().len(), 2);
        let e = ask(&s, "events", json!({})).unwrap().to_string();
        assert!(e.contains("blocked") && e.contains("Server Hub") && !e.contains(&p) && !e.contains(code));
        ask(&s, "two_reset", json!({"user": own})).unwrap();
        assert!(account::settled(&s.app, &own).is_err());
        assert_eq!(ask(&s, "rooms", json!({})).unwrap()[0]["members"], 1);
        ask(&s, "room_delete", json!({"room": room})).unwrap();
        assert!(ask(&s, "room_delete", json!({"room": room})).is_err() && ask(&s, "nonsense", json!({})).is_err());
        // Nobody rules over it from outside, the owner included.
        let who = crate::Who { user: own.clone(), session: "x".into(), from: far() };
        assert_eq!(account::call(&s.app, &who, "host.admin.overview", json!({})).unwrap_err().0, StatusCode::FORBIDDEN);
        ask(&s, "emergency", json!({})).unwrap();
        let n: i64 = s.app.db.lock().query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert!(n == 0 && !d.path().join("ticket.key").exists());
    }
    #[tokio::test]
    async fn a_copy_made_while_it_runs_is_complete() {
        let (d, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let s = server(d.path()).await;
        let add = |i: u32| {
            let q = "INSERT INTO security(at,kind,addr,detail) VALUES(?,'x','',hex(randomblob(2000)))";
            s.app.db.lock().execute(q, [i]).unwrap();
        };
        (0..50).for_each(add);
        ask(&s, "backup_begin", json!({})).unwrap();
        // The main file is copied first, much is written, and the rest is copied then.
        std::fs::copy(d.path().join("server.db"), to.path().join("server.db")).unwrap();
        (50..3000).for_each(add);
        std::fs::copy(d.path().join("server.db-wal"), to.path().join("server.db-wal")).unwrap();
        add(3000);
        ask(&s, "backup_end", json!({})).unwrap();
        let c = crate::db::open(Some(&to.path().join("server.db"))).unwrap();
        let (ok, n): (String, i64) = c
            .query_row("SELECT (SELECT quick_check FROM pragma_quick_check),(SELECT count(*) FROM security)", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((ok.as_str(), n), ("ok", 3000));
        assert_eq!(std::fs::metadata(d.path().join("server.db-wal")).unwrap().len(), 0, "put together again");
    }
    #[tokio::test]
    async fn a_damaged_database_is_not_opened() {
        let (d, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let s = server(d.path()).await;
        // A copy, because Windows keeps files that are still open. Everything is in the main file first.
        ask(&s, "backup_begin", json!({})).unwrap();
        let mut b = std::fs::read(d.path().join("server.db")).unwrap();
        let p = to.path().join("server.db");
        let n = b.len();
        b[4096..n].iter_mut().step_by(7).for_each(|x| *x ^= 0x5a);
        std::fs::write(&p, b).unwrap();
        let o = Options { standalone: true, closed: true, ..Default::default() };
        assert!(start_with(Some(to.path()), "127.0.0.1:47800".parse().unwrap(), o).await.is_err());
    }
}
