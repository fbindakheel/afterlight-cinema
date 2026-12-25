//! What other PCs can reach here: nothing until it is opened, nobody without being let in, and nothing after a stop.
mod common;
use common::*;
use std::net::{IpAddr, SocketAddr, TcpStream};

fn answers(ip: IpAddr, port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::new(ip, port), Duration::from_millis(500)).is_ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closed_until_opened_and_closed_for_good() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let film = film(d.path(), "Harbor (2022).mkv", 31, 90, 3);
    // On a PC with Tailscale that one would open by itself. This is about home networks; attack.py covers the other.
    go(&a, "net.open", json!({"key": "tailscale", "on": false})).await;
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    let port = a.store.settings().host_port;
    let me: IpAddr = [127, 0, 0, 1].into();
    assert!(answers(me, port));
    // Every other address of this machine, IPv6 too, stays silent.
    let ips: Vec<IpAddr> = if_addrs::get_if_addrs().unwrap().iter().map(|i| i.ip()).filter(|i| !i.is_loopback()).collect();
    for ip in &ips {
        assert!(!answers(*ip, port), "{ip} is open without asking");
    }
    assert!(!answers("::1".parse().unwrap(), port));
    let st = go(&a, "host.status", json!({})).await;
    assert_eq!(st["reach"], "none");
    let link = go(&a, "invite.link", json!({"room": room, "uses": 1})).await;
    assert_eq!(link["closed"], true, "the person is told that this link can't work yet");
    // One network opened by name opens there and nowhere else; closing it takes effect at once.
    let nets = st["networks"].as_array().unwrap().clone();
    if let Some(n) = nets.iter().find(|n| n["kind"] == "private") {
        let ip: IpAddr = n["ip"].as_str().unwrap().parse().unwrap();
        go(&a, "net.open", json!({"key": n["key"], "on": true})).await;
        assert!(answers(ip, port));
        // Two-step sign-in is recommended to a host, and nothing depends on it.
        let advised = async || go(&a, "security.status", json!({})).await["advise_two"] == json!(true);
        assert!(advised().await);
        let codes = two_steps(&a).await;
        assert!(!advised().await && answers(ip, port));
        api(&a, "two.off", json!({"password": "a good password", "code": codes[0]})).await;
        assert!(advised().await && answers(ip, port));
        assert_eq!(go(&a, "host.status", json!({})).await["reach"], "lan");
        for other in ips.iter().filter(|x| **x != ip) {
            assert!(!answers(*other, port));
        }
        // Closed means closed by the time the answer is there, however busy this PC is.
        let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
        for _ in 0..8 {
            let b = busy.clone();
            tokio::spawn(async move {
                while b.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(3));
                    tokio::task::yield_now().await;
                }
            });
        }
        for _ in 0..12 {
            go(&a, "net.open", json!({"key": n["key"], "on": true})).await;
            assert!(answers(ip, port));
            go(&a, "net.open", json!({"key": n["key"], "on": false})).await;
            assert!(!answers(ip, port));
        }
        busy.store(false, SeqCst);
    }
    assert!(a.dispatch("net.open", json!({"key": "somewhere else 10.0.0.0/8", "on": true})).await.is_err());

    // Someone new waits, and sees nothing of the room meanwhile.
    api(&a, "room.update", {
        let mut r = api(&a, "room.get", json!({"room": room})).await;
        (r["room"], r["ask"]) = (json!(room), json!(true));
        r
    })
    .await;
    let l = link["link"].as_str().unwrap();
    go(&b, "conn.join", json!({"link": l})).await;
    let r =
        go(&b, "conn.join", json!({"link": l, "username": "omar", "display_name": "Omar", "password": "a good password"})).await;
    assert_eq!(r, json!({"waiting": true}));
    assert!(b.dispatch("api", json!({"method": "media.list", "params": {"room": room}})).await.is_err());
    // Files have no door while nothing is shared, and one only this PC can use after that.
    assert!(a.peer_endpoint().is_none());
    go(&a, "share.add", json!({"room": room, "paths": [film]})).await;
    let m = shared(&a, &room).await;
    let ep = a.peer_endpoint().unwrap();
    let peer: u16 = ep.addrs[0].rsplit_once(':').unwrap().1.parse().unwrap();
    assert!(answers(me, peer) && ips.iter().all(|ip| !answers(*ip, peer)));
    let who = api(&a, "room.knocks", json!({"room": room})).await[0]["user"]["id"].clone();
    api(&a, "room.admit", json!({"room": room, "user": who, "yes": true})).await;
    until("omar is in", 10, || async { b.dispatch("api", json!({"method": "media.list", "params": {"room": room}})).await.ok() })
        .await;
    let t = api(&b, "source.list", json!({"id": m.id, "keep": true})).await;
    assert!(t["ticket"].is_string(), "{t}");
    // Running the whole host is for the app on this PC only.
    assert!(b.dispatch("api", json!({"method": "host.admin.overview"})).await.is_err());
    api(&a, "host.admin.overview", json!({})).await;

    // Emergency stop. Everything that worked a moment ago is void, also after the next start.
    go(&a, "security.stop", json!({})).await;
    assert!(!answers(me, port) && !answers(me, peer));
    assert!(a.link().is_err() && a.peer_endpoint().is_none());
    let s = a.store.settings();
    assert!(s.halted && !s.host_enabled);
    a.doors().await;
    assert!(!answers(me, port), "nothing opens it again by itself");
    until("omar noticed", 20, || async { (!b.link().unwrap().up.load(SeqCst)).then_some(()) }).await;
    let fp = a.store.hosts()[0].fp.clone();
    go(&a, "conn.login", json!({"fp": fp, "username": "layla", "password": "a good password"})).await;
    until("hosting again", 10, || async { a.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
    assert!(!a.store.settings().halted && answers(me, port));
    assert!(b.link().unwrap().call("room.list", json!({})).await.is_err(), "the old session is gone");
    let x = person(d.path(), "x").await;
    let join = json!({"link": l, "username": "xena", "display_name": "Xena", "password": "a good password"});
    assert!(x.dispatch("conn.join", join).await.is_err(), "and the old invitation");
    let r = go(&b, "conn.login", json!({"fp": fp, "username": "omar", "password": "a good password"})).await;
    assert!(r["needs"].is_null());
    assert_eq!(api(&b, "media.list", json!({"room": room})).await.as_array().unwrap().len(), 1, "nothing was lost");
    for e in [&a, &b, &x] {
        e.shutdown().await;
    }
}

/// Someone who shares a film, and a host, from before today's protections.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn versions_without_the_protections_are_left_out() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let room = host(&a).await;
    let l = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    // An old host behind a certificate the invitation names. It writes down what it is told.
    let heard = Arc::new(std::sync::Mutex::new(vec![]));
    let h = heard.clone();
    let app = axum::Router::new().fallback(move |u: axum::http::Uri, m: axum::http::HeaderMap, body: String| {
        h.lock().unwrap().push(format!("{u} {m:?} {body}"));
        async { (axum::http::StatusCode::UNAUTHORIZED, "{}") }
    });
    let (cfg, fp) = afterlight_server::identity(None, "old").unwrap();
    let old = afterlight_server::gate::Doors::new(cfg, Default::default(), app);
    let at = old.first(([127, 0, 0, 1], 0).into()).unwrap();
    let mut link = InviteLink::decode(&l).unwrap();
    (link.h, link.f) = (vec![at.to_string()], fp);
    let join = json!({"link": link.encode(), "username": "omar", "display_name": "Omar", "password": "a good password"});
    let e = b.dispatch("conn.join", join).await.unwrap_err().to_string();
    assert!(e.contains("older version"), "{e}");
    let said = heard.lock().unwrap().join("\n");
    assert!(!said.is_empty() && !said.contains("omar") && !said.contains("good password"), "{said}");
    // Neither does a sign-in from before, when a host one already uses goes back to an old version.
    let host =
        json!({"fp": link.f, "name": "Old", "addrs": link.h, "username": "omar", "user": "u", "ticket_key": "", "own": false});
    let host = serde_json::from_value(host).unwrap();
    b.store.save_host(&host).unwrap();
    b.store.set_secret(&link.f, Some("a token worth stealing")).unwrap();
    let e = b.dispatch("conn.switch", json!({"fp": link.f})).await.unwrap_err().to_string();
    assert!(e.contains("older version"), "{e}");
    assert!(b.dispatch("api", json!({"method": "room.list", "params": {}})).await.is_err());
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let heard = heard.lock().unwrap().join("\n");
    assert!(!heard.contains("stealing") && !heard.contains("/ws") && !heard.contains("room.list"), "{heard}");
    // Films aren't handed to an old app either, however good its ticket.
    go(&a, "share.add", json!({"room": room, "paths": [video(d.path())]})).await;
    let m = shared(&a, &room).await;
    let ep = a.peer_endpoint().unwrap();
    let t = api(&a, "source.list", json!({"id": m.id, "keep": true})).await;
    let web = reqwest::Client::builder().use_preconfigured_tls(afterlight_engine::tls::config(&ep.fp)).build().unwrap();
    for (wire, want) in [("1", 426), ("2", 206)] {
        let q = web.get(format!("https://{}/f/{}", ep.addrs[0], m.hash)).header("range", "bytes=0-99");
        let q = q.header("x-afterlight-ticket", t["ticket"].as_str().unwrap()).header(afterlight_server::WIRE_HEADER, wire);
        assert_eq!(q.send().await.unwrap().status().as_u16(), want);
    }
    a.shutdown().await;
    b.shutdown().await;
}
/// The app changes its token by itself, and nobody notices.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tokens_change_by_themselves() {
    let d = tempfile::tempdir().unwrap();
    let a = person(d.path(), "a").await;
    host(&a).await;
    let l = a.link().unwrap();
    let key = format!("renewed:{}", l.fp());
    until("a first exchange", 10, || async { a.store.kv(&key) }).await;
    let one = l.token();
    l.renew(&a).await.unwrap();
    assert_eq!(l.token(), one, "not again so soon");
    a.store.put_kv(&key, "0").unwrap();
    l.renew(&a).await.unwrap();
    let two = l.token();
    assert!(two != one && a.store.secret(&l.fp()).as_deref() == Some(two.as_str()));
    api(&a, "room.list", json!({})).await;
    a.shutdown().await;
}
