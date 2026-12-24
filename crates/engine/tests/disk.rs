//! A nearly full disk: no half promises, and streaming still works.
mod common;
use common::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_disk_is_said_before_not_after() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    // Large enough that the space left over for a stream isn't enough for a copy.
    let one = film(d.path(), "one.mkv", 41, 60, 8);
    let (list, long) = (d.path().join("list.txt"), d.path().join("Long (2020).mkv"));
    std::fs::write(&list, format!("file '{}'\n", one.display()).repeat(12)).unwrap();
    ffmpeg(&["-f", "concat", "-safe", "0", "-i", list.to_str().unwrap(), "-c", "copy", long.to_str().unwrap()]);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    let inv = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    join(&b, &inv, "omar").await;
    go(&a, "share.add", json!({"room": room, "paths": [long]})).await;
    let m = shared(&a, &room).await;
    for e in [&a, &b] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("asked", 10, || async { (state(&b).await["stage"] == "choosing").then_some(()) }).await;
    afterlight_engine::transfer::FREE_FOR_TEST.store(1_100_000_000, SeqCst);
    let o = go(&b, "watch.options", json!({})).await;
    for k in ["download", "progressive"] {
        assert!(o["ways"][k]["ok"] == false && o["ways"][k]["why"].as_str().unwrap().contains("free space"), "{o}");
    }
    assert!(o["ways"]["stream"]["ok"] == true, "{o}");
    let e = b.dispatch("dl.start", json!({"id": m.id})).await.unwrap_err().to_string();
    assert!(e.contains("Not enough disk space") && e.contains("1.1 GB is free"), "{e}");
    go(&b, "watch.how", json!({"how": "stream"})).await;
    until("streams anyway", 30, || async { (pos(&b).is_some_and(|p| p > 1.0) && paused(&b) == Some(false)).then_some(()) }).await;
    afterlight_engine::transfer::FREE_FOR_TEST.store(600_000_000, SeqCst);
    // Turning the stream into a copy is refused too, and the film doesn't stop.
    assert!(b.dispatch("dl.start", json!({"id": m.id})).await.is_err());
    let p = pos(&b).unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(pos(&b).unwrap() > p + 1.5);
    // No room at all, not even for that.
    go(&b, "watch.close", json!({})).await;
    b.transfer_control(&m.hash, "cancel").unwrap();
    afterlight_engine::transfer::FREE_FOR_TEST.store(300_000_000, SeqCst);
    go(&b, "watch.open", json!({"room": room})).await;
    choose(&b, "stream").await;
    until("a plain explanation", 10, || async {
        state(&b).await["note"].as_str().filter(|n| n.contains("Not enough disk space")).map(|_| ())
    })
    .await;
    a.shutdown().await;
    b.shutdown().await;
}
