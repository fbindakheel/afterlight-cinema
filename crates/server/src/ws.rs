use crate::{App, Conn, R, Who, account, rpc};
use afterlight_protocol::*;
use axum::{
    extract::{
        ConnectInfo, State, WebSocketUpgrade,
        ws::{Message as M, WebSocket},
    },
    http::HeaderMap,
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};

pub async fn upgrade(
    State(app): State<App>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    ws: WebSocketUpgrade,
) -> R<Response> {
    let who = app.user_of(&h, ip)?;
    Ok(ws.max_message_size(256 * 1024).max_frame_size(256 * 1024).on_upgrade(move |s| run(app, who, s, ip)))
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum In {
    Hello {
        endpoint: Option<Endpoint>,
    },
    Ping {
        c: i64,
    },
    /// How this person's PC reaches the host.
    Net {
        net: Net,
    },
    /// Film bytes fetched since the last time, straight from friends and through this PC.
    Flow {
        direct: u64,
        relayed: u64,
    },
    /// The room this window is showing; null when none.
    Active {
        room: Option<String>,
    },
    Ready {
        room: String,
        state: Ready,
        progress: f64,
        #[serde(default)]
        watch: Watching,
        /// Which film this is about. Older versions leave it out.
        media: Option<String>,
    },
    Typing {
        room: String,
    },
    Signal {
        room: String,
        to: String,
        data: Value,
    },
    Voice {
        room: String,
        on: bool,
        muted: bool,
        deafened: bool,
    },
    React {
        room: String,
        kind: String,
    },
}

async fn run(app: App, who: Who, sock: WebSocket, ip: SocketAddr) {
    let user = who.user.clone();
    let (mut out, mut inp) = sock.split();
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let (id, first) = {
        let mut l = app.live.lock();
        l.next_conn += 1;
        let id = l.next_conn;
        let v = l.conns.entry(user.clone()).or_default();
        // Nobody uses more PCs than this at once. The oldest connection gives way.
        if v.len() >= 8 {
            v.remove(0);
        }
        v.push(Conn {
            id,
            session: who.session.clone(),
            from: who.from.shown(),
            tx: tx.clone(),
            room: None,
            endpoint: None,
            net: None,
            flow: (0, 0),
        });
        (id, v.len() == 1)
    };
    // Only the registry owns the sender: dropping a connection there must really close it.
    let tx = {
        let w = tx.downgrade();
        drop(tx);
        w
    };
    // It may have ended between the first look and the line above, when nobody could close this connection yet.
    if account::alive(&app.db.lock(), &who.session, &who.from).is_err()
        && let Some(v) = app.live.lock().conns.get_mut(&user)
    {
        v.retain(|c| c.id != id);
    }
    if first {
        rpc::presence(&app, &user);
    }
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if out.send(M::Text(m.as_ref().into())).await.is_err() {
                break;
            }
        }
        let _ = out.close().await;
    });
    let mut looked = std::time::Instant::now();
    // Clients ping every 5 s; silence for 20 s means the network dropped without a close frame.
    while let Ok(Some(Ok(m))) = tokio::time::timeout(Duration::from_secs(20), inp.next()).await {
        // Anyone sending far more than an app does is let go, whatever it is they send.
        if !app.limiter.lock().allow(&format!("wire:{user}"), 600.0, 100.0) {
            break;
        }
        // A session that ended or ran out closes what was opened with it.
        if looked.elapsed().as_secs() >= 30 {
            if account::alive(&app.db.lock(), &who.session, &who.from).is_err() {
                break;
            }
            looked = std::time::Instant::now();
        }
        // Whatever comes in counts for the two checks above, so nobody stays by sending something else.
        let M::Text(t) = m else { if matches!(m, M::Close(_)) { break } else { continue } };
        let Ok(m) = serde_json::from_str::<In>(&t) else { continue };
        if let In::Ping { c } = m {
            let sent =
                tx.upgrade().is_some_and(|t| t.try_send(json!({"t":"pong","c":c,"s":steady_ms()}).to_string().into()).is_ok());
            if !sent {
                break;
            }
            continue;
        }
        if !app.live.lock().conns.get(&user).is_some_and(|v| v.iter().any(|c| c.id == id)) {
            break;
        }
        if !app.limiter.lock().allow(&format!("ws:{user}"), 200.0, 50.0) {
            continue;
        }
        handle(&app, &user, id, m, ip);
    }
    writer.abort();
    let (gone, room) = {
        let mut l = app.live.lock();
        let mut room = None;
        let v = l.conns.entry(user.clone()).or_default();
        if let Some(i) = v.iter().position(|c| c.id == id) {
            room = v.remove(i).room;
        }
        let empty = v.is_empty();
        if empty {
            l.conns.remove(&user);
        }
        (empty, room)
    };
    if let Some(r) = room {
        rpc::left_room(&app, &user, &r, true);
    }
    if gone {
        rpc::presence(&app, &user);
    }
}

fn handle(app: &App, user: &str, id: u64, m: In, ip: SocketAddr) {
    let member = |room: &str| rpc::role(&app.db.lock(), room, user).ok();
    match m {
        In::Ping { .. } => {}
        In::Hello { mut endpoint } => {
            // Add the address we actually see, which is right for forwarded ports and virtual networks.
            if let Some(e) = &mut endpoint {
                e.addrs.truncate(12);
                e.addrs.retain(|a| is_address(a));
                e.fp.truncate(e.fp.char_indices().nth(128).map_or(e.fp.len(), |x| x.0));
                if let Some(port) = e.addrs.first().and_then(|a| a.rsplit_once(':')).map(|x| x.1.to_string()) {
                    let seen = SocketAddr::new(ip.ip().to_canonical(), port.parse().unwrap_or(0)).to_string();
                    if !e.addrs.contains(&seen) {
                        e.addrs.push(seen);
                    }
                }
            }
            if let Some(c) = app.live.lock().conns.get_mut(user).and_then(|v| v.iter_mut().find(|c| c.id == id)) {
                c.endpoint = endpoint;
            }
            rpc::sources_changed(app, user);
        }
        In::Net { mut net } => {
            net.kind.retain(|c| c.is_ascii_lowercase() || c == '-');
            net.kind.truncate(20);
            let room = {
                let mut l = app.live.lock();
                let Some(c) = l.conns.get_mut(user).and_then(|v| v.iter_mut().find(|c| c.id == id)) else { return };
                c.net = Some(net.clone());
                c.room.clone()
            };
            if let Some(r) = room {
                app.broadcast(&r, json!({"t":"net","room":r,"user":user,"net":net}));
            }
        }
        In::Flow { direct, relayed } => {
            // Only shown to whoever runs the server. Nobody gets more than a fast line's worth into it.
            const MOST: u64 = 20 << 30;
            let (direct, relayed) = (direct.min(MOST), relayed.min(MOST));
            app.relay.direct.fetch_add(direct, std::sync::atomic::Ordering::Relaxed);
            if let Some(c) = app.live.lock().conns.get_mut(user).and_then(|v| v.iter_mut().find(|c| c.id == id)) {
                c.flow = (direct, relayed);
            }
        }
        In::Active { room } => {
            let room = room.filter(|r| member(r).is_some());
            let old = {
                let mut l = app.live.lock();
                let Some(c) = l.conns.get_mut(user).and_then(|v| v.iter_mut().find(|c| c.id == id)) else { return };
                std::mem::replace(&mut c.room, room.clone())
            };
            if old == room {
                return;
            }
            if let Some(o) = old {
                rpc::left_room(app, user, &o, false);
            }
            if let Some(r) = room {
                rpc::entered_room(app, user, &r);
            }
        }
        In::Ready { room, state, progress, mut watch, media } => {
            if member(&room).is_none() {
                return;
            }
            // News about the previous film must not count for the one just chosen.
            if media.is_some() && rpc::current(app, &room) != media {
                return;
            }
            watch.stage.truncate(watch.stage.char_indices().nth(16).map_or(watch.stage.len(), |x| x.0));
            let (prev, primed) = {
                let mut l = app.live.lock();
                let s = l.seats.entry((room.clone(), user.into())).or_default();
                let p = s.ready;
                s.ready = state;
                s.progress = progress.clamp(0.0, 1.0);
                s.watch = watch.clone();
                s.primed |= state == Ready::Ready;
                (p, s.primed)
            };
            app.broadcast(&room, json!({"t":"ready","room":room,"user":user,"state":state,"progress":progress,"watch":watch}));
            if prev != state {
                // Someone still getting started never stops the others; someone who was watching does.
                if primed && state != Ready::Ready {
                    rpc::fell_behind(app, &room, user);
                }
                rpc::hold(app, &room, user, primed && state == Ready::Buffering);
                rpc::start_when_ready(app, &room);
            }
        }
        In::Typing { room } => {
            if member(&room).is_some() {
                app.broadcast(&room, json!({"t":"typing","room":room,"user":user}));
            }
        }
        In::Signal { room, to, data } => {
            // Setting up a call takes a few short notes. More would only be meant to fill up somebody's line.
            let small = data.to_string().len() <= 32 * 1024;
            let calm = small && app.limiter.lock().allow(&format!("signal:{user}"), 150.0, 10.0);
            if calm && member(&room).is_some() && rpc::role(&app.db.lock(), &room, &to).is_ok() {
                app.send(&to, &json!({"t":"signal","room":room,"from":user,"data":data}));
            }
        }
        In::Voice { room, on, muted, deafened } => {
            if rpc::allow(&app.db.lock(), &room, user, |p| p.voice, "use voice").is_err() {
                return;
            }
            {
                let mut l = app.live.lock();
                let s = l.seats.entry((room.clone(), user.into())).or_default();
                s.voice = on;
                s.muted = muted;
                s.deafened = deafened;
            }
            app.broadcast(&room, json!({"t":"voice","room":room,"user":user,"on":on,"muted":muted,"deafened":deafened}));
        }
        In::React { room, kind } => {
            if member(&room).is_some() && kind.chars().count() <= 8 {
                app.broadcast(&room, json!({"t":"react","room":room,"user":user,"kind":kind}));
            }
        }
    }
}
