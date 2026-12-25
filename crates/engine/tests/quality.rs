//! Lower qualities between real engines: chosen by a slow line, by hand, through the relay, and shared.
mod common;
use common::*;

fn height(e: &Arc<Engine>) -> Option<u32> {
    e.play.player.lock().as_ref()?.num("video-params/h").map(|h| h as u32)
}
async fn together(what: &str, v: &[&Arc<Engine>]) {
    until(what, 40, || async {
        (v.iter().all(|e| pos(e).is_some_and(|p| p > 0.5) && paused(e) == Some(false)) && spread(v) < 0.2).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_line_gets_a_smaller_picture_in_time_with_the_rest() {
    let d = tempfile::tempdir().unwrap();
    let wav = d.path().join("s.wav");
    tune(5, 150, &wav);
    let file = d.path().join("Long.Shore.2020.1080p.mkv");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=1280x720:r=24:d=150",
        "-i",
        wav.to_str().unwrap(),
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "48",
        "-b:v",
        "8M",
        "-minrate",
        "8M",
        "-maxrate",
        "8M",
        "-bufsize",
        "8M",
        "-x264-params",
        "nal-hrd=cbr",
        "-c:a",
        "aac",
        file.to_str().unwrap(),
    ]);
    let (a, b, c) = (person(d.path(), "a").await, person(d.path(), "b").await, person(d.path(), "c").await);
    let room = host(&a).await;
    let inv = go(&a, "invite.link", json!({"room": room, "hours": 24})).await["link"].as_str().unwrap().to_string();
    join(&b, &inv, "omar").await;
    join(&c, &inv, "sara").await;
    go(&a, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = shared(&b, &room).await;
    // Omar's line carries 2 Mbit/s; the film needs 8. Sara's is fast, but reached only through the host.
    go(&b, "settings.set", json!({"down_limit_kbps": 2000})).await;
    // Not so fast that the whole film is there before anything is tried.
    go(&c, "settings.set", json!({"down_limit_kbps": 12_500})).await;
    c.transfers.relay_only.store(true, SeqCst);
    for e in [&a, &b, &c] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    choose(&b, "stream").await;
    choose(&c, "stream").await;
    let t = Instant::now();
    together("everyone playing", &[&a, &b, &c]).await;
    println!("QUALITY playing after {:.1} s", t.elapsed().as_secs_f64());
    assert_eq!((height(&a), height(&c)), (Some(720), Some(720)), "the others have the original");
    let q = go(&b, "watch.qualities", json!({})).await;
    assert!(height(&b).unwrap() < 720 && q["now"].as_u64().unwrap() < 720, "{q}");
    let r = room_now(&a, &room).await;
    assert!(r.members.iter().any(|x| x.watch.quality.is_some_and(|h| h < 720)), "the room can see it");
    // The hosting page shows what is made and, whenever a piece goes out, to whom.
    until("the hosting page", 15, || async {
        let v = go(&a, "host.status", json!({})).await;
        let sent = v["uploads"].as_array().unwrap().iter().any(|u| u["height"].is_u64());
        (v["encoders"][0]["method"].is_string() && sent).then_some(())
    })
    .await;
    let mut s = vec![];
    for _ in 0..30 {
        s.push(spread(&[&a, &b, &c]));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    s.sort_by(f64::total_cmp);
    println!("QUALITY spread: median {:.0} ms, worst {:.0} ms", s[15] * 1e3, s[29] * 1e3);
    assert!(s[15] < 0.1);

    // A better line: a larger picture by itself, without the player opening anything again.
    go(&b, "settings.set", json!({"down_limit_kbps": 0})).await;
    let first = height(&b);
    until("a larger picture", 60, || async { (height(&b) > first).then_some(()) }).await;
    assert!(spread(&[&a, &b]) < 0.2, "in time after the change: {}", spread(&[&a, &b]));

    // Sara picks a size by hand, through the relay; both then use what one encoder makes.
    go(&c, "watch.quality", json!({"quality": "360"})).await;
    go(&b, "watch.quality", json!({"quality": "360"})).await;
    until("360 for both", 45, || async { (height(&b) == Some(360) && height(&c) == Some(360)).then_some(()) }).await;
    together("in time again", &[&a, &b, &c]).await;
    // Jumping far ahead and back.
    for to in [120.0, 20.0] {
        go(&a, "play", json!({"action": "seek", "args": {"position": to}})).await;
        until("everyone there", 30, || async {
            ([&a, &b, &c].iter().all(|e| pos(e).is_some_and(|p| p > to + 0.3 && p < to + 25.0)) && spread(&[&a, &b, &c]) < 0.2)
                .then_some(())
        })
        .await;
    }
    // Back to the original.
    go(&c, "watch.quality", json!({"quality": "original"})).await;
    until("the original again", 30, || async { (height(&c) == Some(720)).then_some(()) }).await;
    together("in time with it", &[&a, &c]).await;

    // Turned off by whoever shares it: nobody is offered anything, and the film still streams.
    go(&a, "settings.set", json!({"max_encoders": 0})).await;
    let e = person(d.path(), "e").await;
    join(&e, &inv, "ali").await;
    assert!(e.quality_offer(&m).await.0.is_empty());
    // Without a ticket for this film there is no way in.
    let ep = a.peer_endpoint().unwrap();
    let url = |part: &str| format!("https://127.0.0.1:{}/q/{}/{part}", ep.addrs[0].rsplit_once(':').unwrap().1, m.hash);
    let http = afterlight_engine::tls::client(&ep.fp);
    for part in ["info", "360/0", "../../x", "360/999999999"] {
        assert_eq!(http.get(url(part)).header("x-afterlight-ticket", "no.no").send().await.unwrap().status(), 404, "{part}");
    }
    for e in [&a, &b, &c, &e] {
        e.shutdown().await;
    }
}
