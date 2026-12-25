//! A host that has been taken over, or was never friendly, tries to reach its guests' files.
mod common;
use common::*;

fn below(d: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_dir() { below(&p, out) } else { out.push(p) }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn names_from_the_host_never_leave_their_folder() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    let link = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    join(&b, &link, "omar").await;
    go(&a, "share.add", json!({"room": room, "paths": [video(d.path())]})).await;
    let m = shared(&a, &room).await;
    let body = "1\n00:00:01,000 --> 00:00:03,000\nharmless\n";
    let put = json!({"media": m.id, "lang": "en", "format": "srt", "origin": "imported", "detail": "x", "flagged": 0, "cues": 1, "body": body});
    let sub = api(&a, "sub.put", put).await["id"].as_str().unwrap().to_string();

    // From here on the host lies.
    let db = rusqlite::Connection::open(d.path().join("a/data/server/server.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute("UPDATE subs SET format='x/../../../../escaped.bat' WHERE id=?", [&sub]).unwrap();
    choose_film(&a, &b, &room, &m).await;
    go(&b, "player.subs", json!({"primary": {"id": sub}})).await;
    let saved = go(&b, "subs.export", json!({"id": sub, "name": "Film"})).await["path"].as_str().unwrap().to_string();
    assert!(saved.ends_with("Film.en.srt"), "{saved}");
    go(&b, "watch.close", json!({})).await;

    db.execute("UPDATE media SET hash='../../../escaped' WHERE id=?", [&m.id]).unwrap();
    for (how, v) in [("dl.start", json!({"id": m.id})), ("watch.open", json!({"room": room}))] {
        let _ = b.dispatch(how, v).await;
    }
    let _ = b.dispatch("watch.how", json!({"how": "stream"})).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let mut all = vec![];
    below(d.path(), &mut all);
    let out: Vec<_> = all.iter().filter(|p| p.to_string_lossy().contains("escaped")).collect();
    assert!(out.is_empty(), "written outside: {out:?}");
    a.shutdown().await;
    b.shutdown().await;
}
async fn choose_film(a: &Arc<Engine>, b: &Arc<Engine>, room: &str, m: &Media) {
    for e in [a, b] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    go(a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    choose(b, "stream").await;
    until("a player", 20, || async { pos(b).map(|_| ()) }).await;
}
