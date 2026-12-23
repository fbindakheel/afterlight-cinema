//! Whole-system tests: real server, real TLS, real transfers and real libmpv instances (without
//! a video window or sound card), each engine acting as one person's computer.
use afterlight_engine::{Dirs, Engine};
use afterlight_protocol::*;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering::SeqCst},
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn res() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services")
}
async fn person(root: &Path, name: &str) -> Arc<Engine> {
    let d = root.join(name);
    std::fs::create_dir_all(d.join("data")).unwrap();
    // Every engine shares this machine, so each needs its own ports.
    let port = |s| std::net::TcpListener::bind(("127.0.0.1", s)).unwrap().local_addr().unwrap().port();
    if !d.join("data/local.db").exists() {
        let s = afterlight_engine::store::Store::open(&d.join("data")).unwrap();
        s.save_settings(&afterlight_engine::store::Settings { host_port: port(0), peer_port: port(0), ..Default::default() })
            .unwrap();
    }
    Engine::start(
        Dirs {
            data: d.join("data"),
            cache: d.join("cache"),
            downloads: d.join("downloads"),
            pictures: d.join("shots"),
            resources: res(),
        },
        vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
    )
    .await
    .unwrap()
}
async fn go(e: &Arc<Engine>, m: &str, v: Value) -> Value {
    e.dispatch(m, v.clone()).await.unwrap_or_else(|x| panic!("{m} {v}: {x:#}"))
}
async fn api(e: &Arc<Engine>, m: &str, v: Value) -> Value {
    go(e, "api", json!({"method": m, "params": v})).await
}
async fn until<F: Future<Output = Option<T>>, T>(what: &str, secs: u64, mut f: impl FnMut() -> F) -> T {
    let t = Instant::now();
    loop {
        if let Some(x) = f().await {
            return x;
        }
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}
/// 60 s test pattern with two audio languages and an English subtitle track. Fully synthetic.
fn video(dir: &Path) -> PathBuf {
    let (srt, out) = (dir.join("in.srt"), dir.join("Night.Harbor.S01E02.1080p.mkv"));
    let subs: String = (0..14)
        .map(|i| {
            format!(
                "{}\n00:00:{:02},000 --> 00:00:{:02},500\nThis is what you said, and it is line {i}.\n\n",
                i + 1,
                i * 4 + 1,
                i * 4 + 3
            )
        })
        .collect();
    std::fs::write(&srt, subs).unwrap();
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=24:d=60",
            "-f",
            "lavfi",
            "-i",
            "sine=f=300:d=60",
            "-f",
            "lavfi",
            "-i",
            "sine=f=500:d=60",
            "-i",
        ])
        .arg(&srt)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-map",
            "3:s",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "3M",
            "-minrate",
            "3M",
            "-maxrate",
            "3M",
            "-bufsize",
            "3M",
            "-x264-params",
            "nal-hrd=cbr",
            "-c:a",
            "aac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=eng",
            "-metadata:s:s:0",
            "language=eng",
        ])
        .arg(&out)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    out
}
async fn host(e: &Arc<Engine>) -> String {
    go(e, "conn.host", json!({"username": "layla", "display_name": "Layla", "password": "a good password"})).await;
    until("host link", 10, || async { e.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
    api(e, "room.create", json!({"name": "Friday"})).await["id"].as_str().unwrap().into()
}
async fn join(e: &Arc<Engine>, link: &str, name: &str) {
    assert_eq!(go(e, "conn.join", json!({"link": link})).await["needs"], "account");
    go(e, "conn.join", json!({"link": link, "username": name, "display_name": name, "password": "a good password"})).await;
    until("friend link", 10, || async { e.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
}
async fn shared(e: &Arc<Engine>, room: &str) -> Media {
    until("media", 40, || async {
        let l: Vec<Media> = serde_json::from_value(api(e, "media.list", json!({"room": room})).await).unwrap();
        l.into_iter().next()
    })
    .await
}
fn pos(e: &Arc<Engine>) -> Option<f64> {
    e.play.player.lock().as_ref()?.num("time-pos")
}
fn paused(e: &Arc<Engine>) -> Option<bool> {
    Some(e.play.player.lock().as_ref()?.flag("pause"))
}
/// Spread between people, sampled as close to simultaneously as one process allows.
fn spread(v: &[&Arc<Engine>]) -> f64 {
    let t = Instant::now();
    let p: Vec<f64> = v
        .iter()
        .map(|e| {
            let p = pos(e).unwrap_or(f64::NAN);
            p - t.elapsed().as_secs_f64()
        })
        .collect();
    p.iter().cloned().fold(f64::MIN, f64::max) - p.iter().cloned().fold(f64::MAX, f64::min)
}
/// TCP proxy that adds one-way delay with jitter, for simulating a distant friend.
async fn slow_path(to: String, ms: u64) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((c, _)) = l.accept().await {
            let to = to.clone();
            tokio::spawn(async move {
                let s = tokio::net::TcpStream::connect(to).await.unwrap();
                let ((cr, cw), (sr, sw)) = (c.into_split(), s.into_split());
                let pump = |mut r: tokio::net::tcp::OwnedReadHalf, mut w: tokio::net::tcp::OwnedWriteHalf| async move {
                    let (tx, mut rx) = tokio::sync::mpsc::channel::<(tokio::time::Instant, Vec<u8>)>(1024);
                    tokio::spawn(async move {
                        while let Some((t, b)) = rx.recv().await {
                            tokio::time::sleep_until(t).await;
                            if w.write_all(&b).await.is_err() {
                                break;
                            }
                        }
                    });
                    let (mut b, mut n) = (vec![0u8; 32768], 0u64);
                    while let Ok(k) = r.read(&mut b).await {
                        if k == 0 {
                            break;
                        }
                        n += 1;
                        if tx
                            .send((tokio::time::Instant::now() + Duration::from_millis(ms + n * 7 % 23), b[..k].to_vec()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                };
                tokio::join!(pump(cr, sw), pump(sr, cw));
            });
        }
    });
    a
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn share_download_stream_and_stay_in_sync() {
    let d = tempfile::tempdir().unwrap();
    let file = video(d.path());
    let (a, b, c) = (person(d.path(), "a").await, person(d.path(), "b").await, person(d.path(), "c").await);
    let room = host(&a).await;
    let inv = go(&a, "invite.link", json!({"room": room, "hours": 24})).await["link"].as_str().unwrap().to_string();

    // A tampered fingerprint must not connect, whatever the address answers.
    let mut bad = InviteLink::decode(&inv).unwrap();
    bad.f = "0".repeat(64);
    assert!(
        b.dispatch("conn.join", json!({"link": bad.encode(), "username": "x12", "password": "a good password"})).await.is_err()
    );

    join(&b, &inv, "omar").await;
    // C sits behind 60–83 ms of one-way delay.
    let mut far = InviteLink::decode(&inv).unwrap();
    far.h = vec![slow_path(format!("127.0.0.1:{}", a.store.settings().host_port), 60).await];
    join(&c, &far.encode(), "sara").await;

    go(&a, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = shared(&b, &room).await;
    assert_eq!(
        (m.title.as_str(), m.season, m.episode, m.info.width, m.info.audio.len()),
        ("Night Harbor", Some(1), Some(2), 640, 2)
    );
    assert_eq!(m.online_sources.len(), 1);
    let subs = until("embedded English subtitles", 20, || async {
        let m = shared(&b, &room).await;
        (!m.subs.is_empty()).then_some(m.subs)
    })
    .await;
    assert_eq!((subs[0].lang.as_str(), subs[0].origin.as_str(), subs[0].cues), ("en", "embedded", 14));

    // B downloads the original: identical bytes.
    go(&b, "dl.start", json!({"id": m.id})).await;
    let done = until("download", 60, || async {
        go(&b, "dl.list", json!({})).await["items"].as_array().unwrap().iter().find(|t| t["status"] == "done").cloned()
    })
    .await;
    assert!(done["route"].as_str().unwrap().starts_with("direct"), "{done}");
    assert_eq!(std::fs::read(done["dest"].as_str().unwrap()).unwrap(), std::fs::read(&file).unwrap());

    // C streams, and only through the host relay. A plays its own original.
    c.transfers.relay_only.store(true, SeqCst);
    for e in [&a, &b, &c] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("everyone playing", 30, || async {
        [&a, &b, &c].iter().all(|e| pos(e).is_some_and(|p| p > 1.0) && paused(e) == Some(false)).then_some(())
    })
    .await;
    assert!(c.transfers.map.lock().values().any(|t| t.view()["kind"] == "stream") || c.store.file(&m.hash).is_some());
    tokio::time::sleep(Duration::from_secs(5)).await;
    let mut s = vec![];
    for _ in 0..40 {
        s.push(spread(&[&a, &b, &c]));
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    s.sort_by(f64::total_cmp);
    println!("BENCH spread three players: median {:.0} ms, p95 {:.0} ms, max {:.0} ms", s[20] * 1e3, s[37] * 1e3, s[39] * 1e3);
    assert!(s[20] < 0.15, "median spread {:.3}", s[20]);

    // Pause freezes everyone on the same frame.
    go(&b, "play", json!({"action": "pause"})).await;
    until("all paused together", 8, || async {
        ([&a, &b, &c].iter().all(|e| paused(e) == Some(true)) && {
            let p: Vec<f64> = [&a, &b, &c].iter().filter_map(|e| pos(e)).collect();
            p.iter().all(|x| (x - p[0]).abs() < 0.1)
        })
        .then_some(())
    })
    .await;
    // Seeking while paused, from another person.
    go(&c, "play", json!({"action": "seek", "args": {"position": 30.0}})).await;
    until("all at 30 s", 10, || async {
        [&a, &b, &c].iter().all(|e| pos(e).is_some_and(|p| (p - 30.0).abs() < 0.1)).then_some(())
    })
    .await;
    // Personal settings stay personal.
    go(&b, "player.set", json!({"key": "aid", "value": 2})).await;
    go(&b, "player.set", json!({"key": "volume", "value": 40})).await;
    let aid = |e: &Arc<Engine>| e.play.player.lock().as_ref().unwrap().get("aid").unwrap();
    assert_eq!((aid(&a).as_str(), aid(&b).as_str()), ("1", "2"));
    assert!(
        b.dispatch("player.set", json!({"key": "input-commands", "value": "run calc"})).await.is_err(),
        "no arbitrary mpv access"
    );

    // C's connection dies while the room moves on; it must come back to the right place.
    go(&a, "play", json!({"action": "play"})).await;
    until("resumed", 8, || async { (paused(&c) == Some(false)).then_some(()) }).await;
    let link = c.link().unwrap();
    let away = Instant::now();
    a.host_drop_for_test(&link.me()).await;
    go(&a, "play", json!({"action": "seek", "args": {"position": 45.0}})).await;
    until("reconnected and resynchronized", 15, || async {
        (pos(&c).is_some_and(|p| p > 44.9) && spread(&[&a, &c]) < 0.25).then_some(())
    })
    .await;
    println!("BENCH reconnect and resync: {:.1} s", away.elapsed().as_secs_f64());

    // Host role moves on when the current host leaves the room.
    let h: Room = serde_json::from_value(api(&b, "room.get", json!({"room": room})).await).unwrap();
    let who = h.playback.host.unwrap();
    let (gone, stay) = if who == a.link().unwrap().me() { (&a, &b) } else { (&b, &a) };
    go(gone, "watch.close", json!({})).await;
    until("host migrated", 5, || async {
        let r: Room = serde_json::from_value(api(stay, "room.get", json!({"room": room})).await).unwrap();
        (r.playback.host.is_some() && r.playback.host.as_ref() != Some(&who)).then_some(())
    })
    .await;
    for e in [&a, &b, &c] {
        e.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interrupted_download_resumes_and_strangers_get_nothing() {
    let d = tempfile::tempdir().unwrap();
    let (a, b, x) = (person(d.path(), "a").await, person(d.path(), "b").await, person(d.path(), "x").await);
    let room = host(&a).await;
    let link = |r: Value| r["link"].as_str().unwrap().to_string();
    let inv = link(go(&a, "invite.link", json!({"room": room, "uses": 1})).await);
    join(&b, &inv, "omar").await;
    let file = d.path().join("big archive.zip");
    let data: Vec<u8> = (0..48_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(&file, &data).unwrap();
    go(&a, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = shared(&b, &room).await;
    assert_eq!(m.kind, "file");

    // Slow it down, kill the app midway, start it again.
    go(&b, "settings.set", json!({"down_limit_kbps": 60_000})).await;
    go(&b, "dl.start", json!({"id": m.id})).await;
    until("partial", 20, || async { b.transfers.map.lock().values().any(|t| t.progress() > 0.3).then_some(()) }).await;
    b.shutdown().await;
    let before = b.transfers.map.lock().values().next().unwrap().progress();
    assert!(before < 1.0);
    let b = person(d.path(), "b").await;
    let first = until("restored", 10, || async { b.transfers.map.lock().values().next().map(|t| t.progress()) }).await;
    assert!(first >= before - 0.05, "resumed from {first}, had {before}");
    let done = until("finished", 60, || async {
        go(&b, "dl.list", json!({})).await["items"].as_array().unwrap().iter().find(|t| t["status"] == "done").cloned()
    })
    .await;
    assert_eq!(std::fs::read(done["dest"].as_str().unwrap()).unwrap(), data);

    // The single-use invitation is spent.
    let e = x
        .dispatch("conn.join", json!({"link": inv, "username": "eve", "display_name": "Eve", "password": "a good password"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("invalid or has expired"), "{e}");
    // Eve gets an account through another room, then tries to reach this one.
    let other = api(&a, "room.create", json!({"name": "Other"})).await["id"].as_str().unwrap().to_string();
    join(&x, &link(go(&a, "invite.link", json!({"room": other})).await), "eve").await;
    for (m2, v) in [
        ("room.get", json!({"room": room})),
        ("media.list", json!({"room": room})),
        ("media.get", json!({"id": m.id})),
        ("media.manifest", json!({"id": m.id})),
        ("source.list", json!({"id": m.id})),
        ("chat.send", json!({"room": room, "text": "hi"})),
        ("chat.list", json!({"room": room})),
        ("play", json!({"room": room, "action": "stop"})),
        ("queue.set", json!({"room": room, "media": []})),
        ("source.set", json!({"hash": m.hash, "on": true})),
        ("invite.create", json!({"room": room})),
    ] {
        let e = x.dispatch("api", json!({"method": m2, "params": v})).await.expect_err(m2).to_string();
        assert!(e.contains("isn't available"), "{m2}: {e}");
    }
    // Knowing the exact hash and address isn't enough either.
    let ep = a.peer_endpoint().unwrap();
    let port = ep.addrs[0].rsplit_once(':').unwrap().1.to_string();
    let http = afterlight_engine::tls::client(&ep.fp);
    let own = api(&b, "source.list", json!({"id": m.id})).await["ticket"].as_str().unwrap().to_string();
    let get =
        |path: String, t: String| http.get(format!("https://127.0.0.1:{port}{path}")).header("x-afterlight-ticket", t).send();
    assert_eq!(get(format!("/f/{}", m.hash), "junk.junk".into()).await.unwrap().status(), 404);
    assert_eq!(get("/f/../../etc/passwd".into(), own.clone()).await.unwrap().status(), 404);
    assert_eq!(get(format!("/f/{}", "0".repeat(64)), own.clone()).await.unwrap().status(), 404, "ticket is bound to one file");
    let r = http
        .get(format!("https://127.0.0.1:{port}/f/{}", m.hash))
        .header("x-afterlight-ticket", own)
        .header("range", "bytes=100-199")
        .send()
        .await
        .unwrap();
    assert_eq!((r.status().as_u16(), r.bytes().await.unwrap().to_vec()), (206, data[100..200].to_vec()));

    // Members can't exceed their role; removal takes effect at once.
    assert!(b.dispatch("api", json!({"method": "room.update", "params": {}})).await.is_err());
    let bid = b.link().unwrap().me();
    assert!(
        b.dispatch("api", json!({"method": "member.role", "params": {"room": room, "user": bid, "role": "owner"}}))
            .await
            .is_err()
    );
    api(&a, "member.remove", json!({"room": room, "user": bid})).await;
    assert!(b.dispatch("api", json!({"method": "media.list", "params": {"room": room}})).await.is_err());

    // Editing the shared original makes it unavailable rather than serving different bytes.
    std::fs::write(&file, b"changed").unwrap();
    assert!(a.store.servable(&m.hash, &a.link().unwrap().fp()).is_none());
    for e in [&a, &b, &x] {
        e.shutdown().await;
    }
}

/// A stand-in for Ollama that misbehaves the way real models do: on its first answer to every
/// group it skips one line and echoes another untranslated.
async fn careless_translator(calls: Arc<std::sync::atomic::AtomicU32>) -> String {
    use axum::{
        Json, Router,
        routing::{get, post},
    };
    let c = calls.clone();
    let app = Router::new()
        .route(
            "/api/tags",
            get(|| async { Json(json!({"models": [{"name": "nomic-embed-text:latest"}, {"name": "gemma3:12b"}]})) }),
        )
        .route("/api/generate", post(|| async { Json(json!({})) }))
        .route(
            "/api/chat",
            post(move |Json(v): Json<Value>| {
                let c = c.clone();
                async move {
                    c.fetch_add(1, SeqCst);
                    assert_eq!(v["model"], "gemma3:12b", "never picks an embedding model");
                    let q: Value = serde_json::from_str(v["messages"][1]["content"].as_str().unwrap()).unwrap();
                    let l = q["lines"].as_array().unwrap();
                    let first = l.len() > 2;
                    let out: Vec<Value> = l
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| !(first && *k == 1))
                        .map(|(k, x)| {
                            if first && k == 0 {
                                x.clone()
                            } else {
                                json!({"id": x["id"], "text": format!("ترجمة السطر رقم {}، حسنا?", x["id"])})
                            }
                        })
                        .collect();
                    Json(json!({"message": {"content": json!({"lines": out}).to_string()}}))
                }
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

/// A chosen translator is downloaded through Ollama, asked in the way it was trained for, and never replaced silently.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn specialist_translator_downloads_and_translates() {
    use axum::{
        Json, Router,
        routing::{get, post},
    };
    // With AFTERLIGHT_TEST_OLLAMA=<url> and AFTERLIGHT_TEST_TRANSLATOR=<id>, uses the real thing.
    let real = std::env::var("AFTERLIGHT_TEST_OLLAMA").ok();
    let id = std::env::var("AFTERLIGHT_TEST_TRANSLATOR").unwrap_or_else(|_| "hy-mt2".into());
    let url = match &real {
        Some(u) => u.clone(),
        None => {
            let have = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (h, h2) = (have.clone(), have);
            let app = Router::new()
                .route("/api/tags", get(move || async move { Json(json!({"models": if h.load(SeqCst) { vec![json!({"name": "hf.co/tencent/Hy-MT2-7B-GGUF:Q6_K"})] } else { vec![] }})) }))
                .route("/api/pull", post(move || async move {
                    h2.store(true, SeqCst);
                    "{\"status\":\"pulling\",\"digest\":\"a\",\"total\":100,\"completed\":40}\n{\"status\":\"pulling\",\"digest\":\"a\",\"total\":100,\"completed\":100}\n{\"status\":\"success\"}\n"
                }))
                .route("/api/generate", post(|| async { Json(json!({})) }))
                .route("/api/chat", post(|Json(v): Json<Value>| async move {
                    let q = v["messages"][0]["content"].as_str().unwrap().to_string();
                    assert!(v["format"].is_null() && v["messages"].as_array().unwrap().len() == 1);
                    // Echoes one line whenever it is given background, as a confused model would.
                    let t = if q.ends_with("The lamp went out.") && q.contains("[Background") { "The lamp went out.".to_string() } else { format!("ترجمة السطر رقم {}", q.rsplit("\n\n").next().unwrap().len()) };
                    Json(json!({"message": {"content": t}}))
                }));
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let a = format!("http://{}", l.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
            a
        }
    };
    let d = tempfile::tempdir().unwrap();
    // SAFETY: the only other test that sets this runs in its own process or is skipped.
    unsafe { std::env::set_var("AFTERLIGHT_OLLAMA", url) };
    let e = person(d.path(), "a").await;
    go(&e, "settings.set", json!({"translator": id})).await;
    let room = host(&e).await;
    let film = d.path().join("Talk (2020).mp4");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=10:d=20",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast"
            ])
            .arg(&film)
            .status()
            .unwrap()
            .success()
    );
    let said = [
        "Where were you last night, Omar?",
        "I was at the harbor, waiting for you.",
        "The lamp went out.",
        "Don't pull my leg, I know you were asleep!",
        "Fine. You got me.",
    ];
    let srt: String = said
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{}\n00:00:{:02},000 --> 00:00:{:02},500\n{t}\n\n", i + 1, i * 3 + 1, i * 3 + 3))
        .collect();
    std::fs::write(d.path().join("Talk (2020).en.srt"), srt).unwrap();
    if real.is_none() {
        go(&e, "share.add", json!({"room": room, "paths": [film]})).await;
        until("a plain explanation that it isn't downloaded", 30, || async {
            go(&e, "subs.jobs", json!({})).await.to_string().contains("isn't downloaded yet").then_some(())
        })
        .await;
    }
    go(&e, "ai.install", json!({"id": id})).await;
    until("the model is installed", 1500, || async {
        let s = go(&e, "ai.status", json!({})).await;
        assert!(s["installs"][&id]["error"].is_null(), "{s}");
        s["models"].as_array().unwrap().iter().any(|m| m["id"] == id && m["installed"] == true).then_some(())
    })
    .await;
    if real.is_some() {
        go(&e, "share.add", json!({"room": room, "paths": [film]})).await;
    } else {
        let m = shared(&e, &room).await;
        go(&e, "subs.start", json!({"id": m.id})).await;
    }
    let said_at = parking_lot::Mutex::new(std::time::Instant::now());
    let ar = until("Arabic", 3000, || async {
        if real.is_some() && said_at.lock().elapsed().as_secs() > 30 {
            *said_at.lock() = std::time::Instant::now();
            println!("JOBS {}", go(&e, "subs.jobs", json!({})).await);
        }
        shared(&e, &room).await.subs.iter().find(|s| s.lang == "ar").cloned()
    })
    .await;
    let c: Vec<afterlight_engine::subs::Cue> =
        serde_json::from_value(go(&e, "subs.cues", json!({"id": ar.id})).await["cues"].clone()).unwrap();
    for (a, b) in said.iter().zip(&c) {
        println!("TRANSLATED {a}  =>  {}", b.text);
    }
    assert_eq!(c.len(), said.len());
    assert!(c.iter().all(|c| c.flag.is_none() && c.text.chars().any(|x| ('\u{600}'..='\u{6ff}').contains(&x))), "{c:?}");
    e.shutdown().await;
}

/// Share of the spoken words found in order (longest common subsequence). The recording says this twice.
fn word_recall(got: &str) -> f64 {
    const SAID: &str = "after early nightfall the yellow lamps would light up here and there the squalid quarter of the brothels god as a direct consequence of the sin which man thus punished had given her a lovely child whose place was on that same dishonored bosom to connect her parent forever with the race and descent of mortals and to be finally a blessed soul in heaven yet these thoughts affected hester prynne less with hope than apprehension";
    let w = |s: &str| {
        s.split(|c: char| !c.is_alphabetic())
            .filter(|x| !x.is_empty())
            .map(|x| x.replace("honoured", "honored"))
            .collect::<Vec<_>>()
    };
    let (a, b) = (w(&format!("{SAID} {SAID}")), w(got));
    let mut row = vec![0u32; b.len() + 1];
    for x in &a {
        let mut diag = 0;
        for j in 0..b.len() {
            let up = row[j + 1];
            row[j + 1] = if *x == b[j] { diag + 1 } else { up.max(row[j]) };
            diag = up;
        }
    }
    row[b.len()] as f64 / a.len() as f64
}

/// Speech → recognition → validation → Arabic. Needs a real CTranslate2 Whisper model and recorded
/// speech: AFTERLIGHT_TEST_WHISPER=<model dir> AFTERLIGHT_TEST_SPEECH=<wav>. Skipped without them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn speech_becomes_english_and_arabic_subtitles() {
    let (Ok(model), Ok(wav)) = (std::env::var("AFTERLIGHT_TEST_WHISPER"), std::env::var("AFTERLIGHT_TEST_SPEECH")) else {
        eprintln!("skipped: no speech model");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
    // SAFETY: set before any engine or worker thread in this test reads the environment.
    unsafe {
        std::env::set_var("AFTERLIGHT_OLLAMA", careless_translator(calls.clone()).await);
        std::env::set_var("AFTERLIGHT_PYTHON", "python3");
    }
    let e = person(d.path(), "a").await;
    let m = d.path().join("a/data/ai/models/small");
    std::fs::create_dir_all(m.parent().unwrap()).unwrap();
    assert!(Command::new("cp").arg("-r").arg(model).arg(&m).status().unwrap().success());
    go(&e, "settings.set", json!({"asr_model": "small"})).await;
    let room = host(&e).await;
    let file = d.path().join("Spoken (2020).mp4");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=10",
                "-i",
                &wav,
                "-shortest",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let t = Instant::now();
    go(&e, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = until("both languages", 120, || async {
        let m = shared(&e, &room).await;
        (m.subs.len() >= 2).then_some(m)
    })
    .await;
    println!(
        "BENCH subtitles for {:.0} s of speech (tiny model, 2 CPU cores): {:.1} s",
        m.info.duration,
        t.elapsed().as_secs_f64()
    );
    let get = |l: &str| m.subs.iter().find(|s| s.lang == l).cloned().unwrap();
    let (en, ar) = (get("en"), get("ar"));
    assert_eq!((en.origin.as_str(), ar.origin.as_str()), ("asr", "translated"));
    let cues = |id: String| {
        let e = e.clone();
        async move {
            serde_json::from_value::<Vec<afterlight_engine::subs::Cue>>(
                go(&e, "subs.cues", json!({"id": id})).await["cues"].clone(),
            )
            .unwrap()
        }
    };
    let (ec, ac) = (cues(en.id.clone()).await, cues(ar.id).await);
    let text = ec.iter().map(|c| c.text.to_lowercase()).collect::<Vec<_>>().join(" ").replace('\n', " ");
    let recall = word_recall(&text);
    println!("BENCH word recall with the tiny model: {:.0}%", recall * 100.0);
    assert!(recall > 0.7, "{recall:.2}: {text}");
    assert_eq!(ec.len(), ac.len(), "every line was translated despite omissions");
    assert!(ac.iter().all(|c| c.text.ends_with('؟') && c.text.contains('،')), "{ac:?}");
    assert!(ec.iter().zip(&ac).all(|(a, b)| (a.start - b.start).abs() < 0.01), "timing is preserved");
    assert!(calls.load(SeqCst) >= 2, "omitted lines were asked for again");

    // Re-running reuses the cache instead of the models.
    let n = calls.load(SeqCst);
    go(&e, "api", json!({"method": "sub.remove", "params": {"id": en.id}})).await;
    go(&e, "subs.start", json!({"id": m.id})).await;
    until("restored from cache", 10, || async { (shared(&e, &room).await.subs.len() >= 2).then_some(()) }).await;
    assert_eq!(calls.load(SeqCst), n);

    // Shifted subtitles are pulled back onto the speech.
    let late: Vec<Value> = ec.iter().map(|c| json!({"start": c.start + 2.5, "end": c.end + 2.5, "text": c.text})).collect();
    let id = go(&e, "subs.save", json!({"media": m.id, "lang": "en", "cues": late, "detail": ""})).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let r = go(&e, "subs.sync", json!({"id": id})).await;
    println!("subs.sync proposes {r}");
    assert!((r["offset"].as_f64().unwrap() + 2.5).abs() < 0.5, "{r}");
    e.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn twenty_people_and_peer_assisted_downloads() {
    let d = tempfile::tempdir().unwrap();
    let a = person(d.path(), "a").await;
    let room = host(&a).await;
    let inv = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    let mut all = vec![];
    for i in 0..19 {
        let p = person(d.path(), &format!("p{i}")).await;
        join(&p, &inv, &format!("friend{i}")).await;
        go(&p, "watch.open", json!({"room": room})).await;
        all.push(p);
    }
    assert_eq!(serde_json::from_value::<Room>(api(&a, "room.get", json!({"room": room})).await).unwrap().members.len(), 20);
    let x = person(d.path(), "x").await;
    let e = x
        .dispatch("conn.join", json!({"link": inv, "username": "late", "password": "a good password"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("full"), "{e}");

    // One message reaches all twenty.
    let rx: Vec<_> = all.iter().map(|e| e.subscribe()).collect();
    let t = Instant::now();
    api(&a, "chat.send", json!({"room": room, "text": "مساء الخير"})).await;
    for mut r in rx {
        tokio::time::timeout(Duration::from_secs(3), async { while r.recv().await.unwrap()["t"] != "message" {} }).await.unwrap();
    }
    println!("BENCH chat fan-out to 19 others: {} ms", t.elapsed().as_millis());

    let file = d.path().join("shared.bin");
    let data: Vec<u8> = (0..40_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 11) as u8).collect();
    std::fs::write(&file, &data).unwrap();
    go(&a, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = shared(&a, &room).await;
    // Five at once; two of them agree to pass their copy on.
    for e in &all[..2] {
        go(e, "settings.set", json!({"serve_downloads": true})).await;
    }
    let t = Instant::now();
    for e in &all[..5] {
        go(e, "dl.start", json!({"id": m.id})).await;
    }
    let done = |e: Arc<Engine>| async move {
        go(&e, "dl.list", json!({})).await["items"].as_array().unwrap().iter().find(|t| t["status"] == "done").cloned()
    };
    for e in &all[..5] {
        until("five downloads", 90, || done(e.clone())).await;
    }
    println!("BENCH five simultaneous 40 MB downloads (debug build): {:.0} MB/s total", 200.0 / t.elapsed().as_secs_f64());
    until("only consenting members serve", 5, || async { (shared(&a, &room).await.online_sources.len() == 3).then_some(()) })
        .await;

    // The original goes away and one remaining copy is silently corrupted, keeping size and date.
    go(&a, "share.stop", json!({"hash": m.hash})).await;
    let bad = all[0].store.file(&m.hash).unwrap().path;
    let when = std::fs::metadata(&bad).unwrap().modified().unwrap();
    let mut b = std::fs::read(&bad).unwrap();
    b.iter_mut().step_by(1000).for_each(|x| *x ^= 0xff);
    std::fs::write(&bad, b).unwrap();
    std::fs::File::options().write(true).open(&bad).unwrap().set_modified(when).unwrap();
    go(&all[6], "dl.start", json!({"id": m.id})).await;
    let r = until("download from a friend's copy", 60, || done(all[6].clone())).await;
    assert!(r["rejected"].as_u64().unwrap() > 0, "damaged chunks were noticed");
    assert_eq!(std::fs::read(r["dest"].as_str().unwrap()).unwrap(), data, "and never reached the file");

    // Nobody left to serve: the interface can say so, and the download waits instead of failing.
    for e in &all[..2] {
        go(e, "share.stop", json!({"hash": m.hash})).await;
    }
    assert!(shared(&a, &room).await.online_sources.is_empty());
    go(&all[7], "dl.start", json!({"id": m.id})).await;
    until("waiting", 15, || async {
        go(&all[7], "dl.list", json!({})).await["items"][0]["error"].as_str().filter(|e| e.contains("online")).map(|_| ())
    })
    .await;
    go(&all[0], "watch.close", json!({})).await;
    a.store.add_file(&m.hash, &a.link().unwrap().fp(), &file, "shared", true).unwrap();
    go(&a, "api", json!({"method": "source.set", "params": {"hash": m.hash, "on": true}})).await;
    until("continues by itself", 30, || done(all[7].clone())).await;
    for e in all.iter().chain([&a, &x]) {
        e.shutdown().await;
    }
}
