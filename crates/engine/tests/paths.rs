//! Finding the best way to the host, and another one when that way fails.
mod common;
use common::*;
use std::sync::atomic::AtomicBool;

/// A path to the host with its own delay that can be cut like a cable.
async fn cable(to: String, ms: u64) -> (String, Arc<AtomicBool>) {
    let cut = Arc::new(AtomicBool::new(false));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap().to_string();
    let c2 = cut.clone();
    tokio::spawn(async move {
        while let Ok((c, _)) = l.accept().await {
            if c2.load(SeqCst) {
                continue;
            }
            let (to, cut) = (to.clone(), c2.clone());
            tokio::spawn(async move {
                let Ok(s) = tokio::net::TcpStream::connect(to).await else { return };
                let ((cr, cw), (sr, sw)) = (c.into_split(), s.into_split());
                let pump = |mut r: tokio::net::tcp::OwnedReadHalf,
                            mut w: tokio::net::tcp::OwnedWriteHalf,
                            cut: Arc<AtomicBool>| async move {
                    let (tx, mut rx) = tokio::sync::mpsc::channel::<(tokio::time::Instant, Vec<u8>)>(1024);
                    let out = tokio::spawn(async move {
                        while let Some((t, b)) = rx.recv().await {
                            tokio::time::sleep_until(t).await;
                            if w.write_all(&b).await.is_err() {
                                break;
                            }
                        }
                    });
                    let mut b = vec![0u8; 32768];
                    loop {
                        match tokio::time::timeout(Duration::from_millis(100), r.read(&mut b)).await {
                            _ if cut.load(SeqCst) => break,
                            Err(_) => continue,
                            Ok(Ok(k)) if k > 0 => {
                                let _ = tx.send((tokio::time::Instant::now() + Duration::from_millis(ms), b[..k].to_vec())).await;
                            }
                            _ => break,
                        }
                    }
                    drop(tx);
                    let _ = out.await;
                };
                tokio::join!(pump(cr, sw, cut.clone()), pump(sr, cw, cut));
            });
        }
    });
    (a, cut)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_best_path_and_another_when_it_fails() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let film_path = film(d.path(), "Harbor (2022).mkv", 31, 90, 3);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    let real = format!("127.0.0.1:{}", a.store.settings().host_port);
    let (far, far_cut) = cable(real.clone(), 45).await;
    let (near, near_cut) = cable(real.clone(), 3).await;
    let inv = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    let mut l = InviteLink::decode(&inv).unwrap();
    assert!(l.h.iter().all(|x| afterlight_engine::paths::kind_of(x) != "public"), "nothing public without asking: {:?}", l.h);
    // Two addresses that never answer, one wrong machine, a slow path and a quick one.
    let (stranger, _) = {
        let c = person(d.path(), "c").await;
        host(&c).await;
        let x = format!("127.0.0.1:{}", c.store.settings().host_port);
        (x, c)
    };
    l.h = vec!["10.255.255.1:47800".into(), "192.0.2.7:47800".into(), stranger, far.clone(), near.clone()];
    let t = Instant::now();
    join(&b, &l.encode(), "omar").await;
    println!("BENCH joining with five addresses, two of them dead: {:.1} s", t.elapsed().as_secs_f64());
    assert!(t.elapsed() < Duration::from_secs(5));
    let link = b.link().unwrap();
    assert_eq!(link.addr(), near, "the quick one, though it was listed last");
    // The host's own list arrives and is remembered beside the old one.
    go(&a, "settings.set", json!({"public_addr": "cinema.example.org", "public_hosting": true})).await;
    until("the host's addresses are known", 10, || async {
        let h = link.host.lock().addrs.clone();
        (h.contains(&near) && h.iter().any(|x| x.starts_with("cinema.example.org:"))).then_some(())
    })
    .await;
    // From here on only the two cables count.
    link.host.lock().addrs = vec![far.clone(), near.clone()];

    go(&a, "share.add", json!({"room": room, "paths": [film_path]})).await;
    let m = shared(&a, &room).await;
    // Files take the same roads: through the host, as when Tailscale allows only one direction.
    b.transfers.relay_only.store(true, SeqCst);
    go(&b, "settings.set", json!({"watch_how": "progressive"})).await;
    for e in [&a, &b] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("watching together", 30, || async { (pos(&b).is_some_and(|p| p > 2.0) && paused(&b) == Some(false)).then_some(()) })
        .await;

    // What the room sees about the connection was measured here.
    let net = until("connection report", 25, || async {
        let r = room_now(&a, &room).await;
        r.members.iter().find(|x| x.user.username == "omar").and_then(|x| x.net.clone()).filter(|n| n.rtt.is_some())
    })
    .await;
    assert!(net.rtt.unwrap() > 5.0 && net.rtt.unwrap() < 40.0, "{net:?}");

    near_cut.store(true, SeqCst);
    let t = Instant::now();
    until("over to the other path", 30, || async { (link.addr() != near && link.up.load(SeqCst)).then_some(()) }).await;
    println!("BENCH from a cut cable to the other path: {:.1} s", t.elapsed().as_secs_f64());
    until("together again, same place, same room", 15, || async {
        let r = room_now(&a, &room).await;
        (spread(&[&a, &b]) < 0.3 && r.members.iter().all(|m| m.in_room && m.lost.is_none())).then_some(())
    })
    .await;
    assert!(link.drops.load(SeqCst) >= 1);
    // The better path is back. A look around finds it, and moving there is not counted as a failure.
    near_cut.store(false, SeqCst);
    let drops = link.drops.load(SeqCst);
    for _ in 0..3 {
        b.learn(&near, |p| p.fails = 0);
        link.look.notify_one();
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    // The host told its own network address again on reconnecting. Where this machine has one, no cable beats it.
    let (best, port) = (link.addr(), a.store.settings().host_port);
    let direct = best.ends_with(&format!(":{port}")) && !best.starts_with("127.");
    assert!(best == near || direct, "still on {best}");
    until("up", 10, || async { link.up.load(SeqCst).then_some(()) }).await;
    assert_eq!(link.drops.load(SeqCst), drops);
    // Another look with nothing better changes nothing.
    link.look.notify_one();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!((link.addr(), link.up.load(SeqCst)), (best, true));

    go(&b, "play", json!({"action": "pause"})).await;
    until("paused", 5, || async { (paused(&b) == Some(true)).then_some(()) }).await;
    let r = go(&b, "net.test", json!({})).await;
    assert!(r["net"]["speed"].as_f64().unwrap() > 1e5, "{r}");
    assert!(r["paths"].as_array().unwrap().iter().filter(|p| p["ok"] == true).count() >= 2, "{r}");
    until("the film arrived whole in spite of it all", 60, || async { b.store.file(&m.hash).filter(|f| f.origin == "download") })
        .await;
    // Everything cut: a plain explanation instead of a riddle.
    far_cut.store(true, SeqCst);
    near_cut.store(true, SeqCst);
    let mut dead = l.clone();
    dead.h = vec!["100.100.100.100:47800".into()];
    let x = person(d.path(), "x").await;
    let e = x
        .dispatch("conn.join", json!({"link": dead.encode(), "username": "xena", "password": "a good password"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("Tailscale"), "{e}");
    for e in [&a, &b, &x] {
        e.shutdown().await;
    }
}
