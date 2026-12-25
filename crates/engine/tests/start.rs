//! Starting together: nobody's film moves before the countdown ends, the host's included, however wrong
//! their PC's clock is, however far away they are, and whichever way they watch.
mod common;
use common::*;

/// Milliseconds left on this person's countdown, as their engine tells their screen.
fn left(e: &Arc<Engine>) -> Option<f64> {
    let l = e.link().ok()?;
    let s = e.play.s.lock();
    let p = &s.playback;
    (!p.paused && p.holding.is_empty() && !p.starters.is_empty()).then(|| p.at as f64 - l.server_now())
}
/// Follows a start from its countdown on. Returns when each person's film began, in seconds after the first look.
async fn watch_start(who: &[&Arc<Engine>], from: f64) -> Vec<f64> {
    until("a countdown on every screen", 60, || async { who.iter().all(|e| left(e).is_some_and(|x| x > 0.0)).then_some(()) })
        .await;
    let shown: Vec<f64> = who.iter().map(|e| left(e).unwrap()).collect();
    println!("START countdowns, ms left: {:?}", shown.iter().map(|x| x.round()).collect::<Vec<_>>());
    let (lo, hi) = (shown.iter().cloned().fold(f64::MAX, f64::min), shown.iter().cloned().fold(0.0, f64::max));
    assert!(lo > 2500.0 && hi - lo < 100.0, "the same countdown everywhere: {shown:?}");
    let (t, mut began) = (Instant::now(), vec![None; who.len()]);
    while began.iter().any(Option::is_none) {
        assert!(t.elapsed() < Duration::from_secs(20), "everyone started: {began:?}");
        for (i, e) in who.iter().enumerate() {
            let (p, early) = (pos(e).unwrap_or(from), left(e).is_some_and(|x| x > 60.0));
            assert!(!early || (p - from).abs() < 0.07, "person {i} is at {p} during the countdown");
            if began[i].is_none() && p > from + 0.15 {
                began[i] = Some(t.elapsed().as_secs_f64() - (p - from));
            }
        }
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
    began.into_iter().map(Option::unwrap).collect()
}
fn apart(v: &[f64]) -> f64 {
    v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn four_ways_to_watch_begin_on_the_same_moment() {
    let d = tempfile::tempdir().unwrap();
    let file = video(d.path());
    let mut v = vec![];
    // Layla hosts. Omar's clock is 5 s slow, Sara's 7 s fast, and Ali, 40 s slow, is far away.
    for (n, skew) in [("layla", 0), ("omar", -5000), ("sara", 7000), ("ali", -40_000)] {
        let e = person(d.path(), n).await;
        e.skew.store(skew, SeqCst);
        v.push(e);
    }
    let room = host(&v[0]).await;
    rules(&v[0], &room, json!({"approve": false})).await;
    let inv = go(&v[0], "invite.link", json!({"room": room, "hours": 24})).await["link"].as_str().unwrap().to_string();
    let mut far = InviteLink::decode(&inv).unwrap();
    far.h = vec![slow_path(format!("127.0.0.1:{}", v[0].store.settings().host_port), 90).await];
    join(&v[1], &inv, "omar").await;
    join(&v[2], &inv, "sara").await;
    join(&v[3], &far.encode(), "ali").await;
    go(&v[0], "share.add", json!({"room": room, "paths": [file]})).await;
    let m = shared(&v[1], &room).await;
    for e in &v {
        go(e, "watch.open", json!({"room": room})).await;
    }
    let all: Vec<&Arc<Engine>> = v.iter().collect();
    go(&v[0], "play", json!({"action": "load", "args": {"media": m.id}})).await;
    choose(&v[1], "download").await;
    choose(&v[3], "progressive").await;
    let own = d.path().join("my own copy.mkv");
    std::fs::copy(&file, &own).unwrap();
    until("a film to choose for", 10, || async { (state(&v[2]).await["stage"] == "choosing").then_some(()) }).await;
    assert!(pos(&v[0]).unwrap_or(0.0) < 0.1, "the host waits with everyone");
    go(&v[2], "watch.local", json!({"path": own})).await;
    let b = watch_start(&all, 0.0).await;
    println!("START apart, four ways: {:.0} ms", apart(&b) * 1e3);
    assert!(apart(&b) < 0.25, "{b:?}");
    let how: Vec<Value> =
        futures_util::future::join_all(v.iter().map(state)).await.into_iter().map(|s| s["how"].clone()).collect();
    assert_eq!(how, [json!("local"), json!("download"), json!("local"), json!("progressive")]);

    // Stopped during the countdown of the next start, then started again; and a seek in the middle of one.
    go(&v[0], "play", json!({"action": "load", "args": {"media": m.id, "position": 20.0}})).await;
    until("counting again", 30, || async { left(&v[1]).filter(|x| *x > 1000.0) }).await;
    go(&v[1], "play", json!({"action": "pause"})).await;
    tokio::time::sleep(Duration::from_millis(5500)).await;
    for e in &v {
        assert!(pos(e).is_some_and(|p| (p - 20.0).abs() < 0.1) && paused(e) == Some(true), "a stopped countdown starts nothing");
    }
    go(&v[2], "play", json!({"action": "play"})).await;
    go(&v[0], "play", json!({"action": "play"})).await;
    let b = watch_start(&all, 20.0).await;
    println!("START apart, second start: {:.0} ms", apart(&b) * 1e3);
    assert!(apart(&b) < 0.25, "{b:?}");

    // Omar's connection drops and returns: he lands in the right place and the others never stop.
    let before = v[0].play.s.lock().playback.at;
    v[0].host_drop_for_test(&v[1].link().unwrap().me()).await;
    until("back in place", 15, || async { (v[1].link().ok()?.up.load(SeqCst) && spread(&[&v[0], &v[1]]) < 0.25).then_some(()) })
        .await;
    // Sara leaves the film and comes back: she joins it running.
    go(&v[2], "watch.close", json!({})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    go(&v[2], "watch.open", json!({"room": room})).await;
    until("joined late", 15, || async { (paused(&v[2]) == Some(false) && spread(&[&v[0], &v[2]]) < 0.25).then_some(()) }).await;
    assert_eq!(v[0].play.s.lock().playback.at, before, "nobody was paused for a late arrival");
    for e in &v {
        e.shutdown().await;
    }
}
