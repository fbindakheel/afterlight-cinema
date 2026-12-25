//! The four ways to watch, mixed in one room, with the interruptions real evenings have.
mod common;
use common::*;

fn plays(e: &Arc<Engine>, from: f64) -> bool {
    pos(e).is_some_and(|p| p > from) && paused(e) == Some(false)
}
async fn invite(a: &Arc<Engine>, room: &str) -> String {
    go(a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().into()
}
async fn grant(a: &Arc<Engine>, m: &Media, b: &Arc<Engine>, state: &str) {
    let who = b.link().unwrap().me();
    api(a, "dl.grant", json!({"media": m.id, "user": who, "state": state})).await;
}
/// Where the film is for this person, in the room's time.
fn place(e: &Arc<Engine>) -> Option<f64> {
    pos(e)
}
async fn together(v: &[&Arc<Engine>], limit: f64, what: &str) {
    let mut s = vec![];
    for _ in 0..25 {
        let t = Instant::now();
        let p: Vec<f64> = v.iter().map(|e| place(e).unwrap_or(f64::NAN) - t.elapsed().as_secs_f64()).collect();
        s.push(p.iter().cloned().fold(f64::MIN, f64::max) - p.iter().cloned().fold(f64::MAX, f64::min));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    s.sort_by(f64::total_cmp);
    println!("BENCH {what}: {} people, median {:.0} ms apart, p95 {:.0} ms", v.len(), s[12] * 1e3, s[23] * 1e3);
    assert!(s[12] < limit, "{what}: {:.3} s apart", s[12]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn four_ways_in_one_room() {
    let d = tempfile::tempdir().unwrap();
    let film_path = film(d.path(), "Night Harbor (2024).mkv", 5, 90, 3);
    // A different encode that starts 1.6 s later, a shorter cut and another film, all with the same title.
    let own = |n: &str| {
        let p = d.path().join(n);
        std::fs::create_dir_all(&p).unwrap();
        p.join("Night Harbor (2024).mp4").to_str().unwrap().to_string()
    };
    let f = film_path.to_str().unwrap();
    let (late, cut, other) = (own("late"), own("cut"), own("other"));
    ffmpeg(&[
        "-i",
        f,
        "-vf",
        "tpad=start_duration=1.6",
        "-af",
        "adelay=1600:all=1",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-b:v",
        "500k",
        "-c:a",
        "aac",
        "-b:a",
        "48k",
        &late,
    ]);
    let parts = "[0:v]trim=0:40,setpts=PTS-STARTPTS[a];[0:a]atrim=0:40,asetpts=PTS-STARTPTS[b];[0:v]trim=46,setpts=PTS-STARTPTS[c];[0:a]atrim=46,asetpts=PTS-STARTPTS[d];[a][b][c][d]concat=n=2:v=1:a=1[v][s]";
    ffmpeg(&[
        "-i",
        f,
        "-filter_complex",
        parts,
        "-map",
        "[v]",
        "-map",
        "[s]",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-b:v",
        "500k",
        "-c:a",
        "aac",
        &cut,
    ]);
    let o = film(d.path(), "other.mkv", 99, 90, 1);
    ffmpeg(&["-i", o.to_str().unwrap(), "-c", "copy", &other]);

    let mut p = vec![];
    for n in ["a", "stream", "keep", "both", "exact", "encode", "late"] {
        p.push(person(d.path(), n).await);
    }
    let (a, stream, keep, both, exact, encode, tardy) = (&p[0], &p[1], &p[2], &p[3], &p[4], &p[5], &p[6]);
    let room = host(a).await;
    let inv = invite(a, &room).await;
    for (e, n) in p[1..].iter().zip(["omar", "sara", "ali", "nora", "huda", "zaid"]) {
        join(e, &inv, n).await;
    }
    go(a, "share.add", json!({"room": room, "paths": [film_path]})).await;
    let m = shared(a, &room).await;
    let six = [a, stream, keep, both, exact, encode];
    for e in six {
        go(e, "watch.open", json!({"room": room})).await;
    }
    // Slow enough that downloads are still going when the film starts.
    for (e, limit) in [(keep, 14_000), (both, 5_000)] {
        go(e, "settings.set", json!({"down_limit_kbps": limit})).await;
    }
    go(a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    for e in &six[1..] {
        until("asked how to watch", 10, || async { (state(e).await["stage"] == "choosing").then_some(()) }).await;
        assert!(pos(e).is_none(), "nothing loads before the choice");
    }
    // What the screen says rests on a real measurement.
    let o = until("measured", 20, || async {
        let o = go(stream, "watch.options", json!({})).await;
        (o["measuring"] == false && !o["speed"].is_null()).then_some(o)
    })
    .await;
    assert_eq!(
        (o["approval"].as_str(), o["best"].as_str(), o["ways"]["stream"]["ok"].as_bool()),
        (Some("needed"), Some("stream"), Some(true)),
        "{o}"
    );
    assert!((o["rate"].as_f64().unwrap() / 390_000.0 - 1.0).abs() < 0.2, "{o}");
    println!(
        "BENCH measured {:.0} MB/s against a film of {:.2} MB/s",
        o["speed"].as_f64().unwrap() / 1e6,
        o["rate"].as_f64().unwrap() / 1e6
    );

    go(stream, "watch.how", json!({"how": "stream"})).await;
    go(keep, "watch.how", json!({"how": "download"})).await;
    // An identical copy is recognised by its content. The name says nothing.
    let same = d.path().join("untitled.mkv");
    std::fs::copy(&film_path, &same).unwrap();
    go(exact, "watch.local", json!({"path": same})).await;
    let verdict = |e: Arc<Engine>| async move {
        let c = state(&e).await["check"].clone();
        (c["busy"] == false).then_some(c)
    };
    let c = until("identical copy", 20, || verdict(exact.clone())).await;
    assert_eq!((c["stage"].as_str(), c["exact"].as_bool()), (Some("same"), Some(true)), "{c}");
    // The same title isn't enough.
    go(encode, "watch.local", json!({"path": other})).await;
    let c = until("another film", 90, || verdict(encode.clone())).await;
    assert!(c["stage"] == "different" && c["note"].as_str().unwrap().contains("doesn't match"), "{c}");
    go(encode, "watch.local", json!({"path": cut})).await;
    let c = until("another cut", 90, || verdict(encode.clone())).await;
    assert!(c["stage"] == "different" && c["note"].as_str().unwrap().contains("cut"), "{c}");
    go(encode, "watch.local", json!({"path": late})).await;
    let c = until("another encode", 90, || verdict(encode.clone())).await;
    assert!(c["stage"] == "same" && (c["shift"].as_f64().unwrap() - 1.6).abs() < 0.08, "{c}");

    go(both, "watch.how", json!({"how": "progressive"})).await;
    // The lobby holds: one download waits for the host's yes, the rest are getting ready.
    let who = keep.link().unwrap().me();
    until("the lobby shows how everyone is doing", 45, || async {
        let r = room_now(a, &room).await;
        let w = |e: &Arc<Engine>| r.members.iter().find(|x| x.user.id == e.link().unwrap().me()).cloned().unwrap();
        (r.playback.lobby
            && w(keep).watch.stage == "asking"
            && [a, stream, both, exact, encode].iter().all(|e| w(e).ready == Ready::Ready)
            && w(stream).watch.how == Some(How::Stream)
            && w(encode).watch.how == Some(How::Local))
        .then_some(())
    })
    .await;
    // On a slow machine all this takes long enough for the whole film to arrive, and then nothing is left to turn into a download.
    go(both, "settings.set", json!({"down_limit_kbps": 2_000})).await;
    assert_eq!(keep.transfers.map.lock().values().next().unwrap().progress(), 0.0, "not a byte before the yes");
    let asks = api(a, "dl.asks", json!({"room": room})).await;
    assert_eq!(asks.as_array().unwrap().iter().filter(|x| x["state"] == "asked").count(), 2, "{asks}");
    grant(a, &m, keep, "granted").await;
    until("download progress reaches the lobby", 60, || async {
        let r = room_now(a, &room).await;
        let k = r.members.iter().find(|x| x.user.id == who).unwrap().clone();
        (k.ready == Ready::Downloading && k.progress > 0.02 && k.watch.speed > 0.0 && k.watch.eta.is_some()).then_some(())
    })
    .await;
    assert!(room_now(a, &room).await.playback.lobby);
    until("starts by itself when the last one is ready", 90, || async { six.iter().all(|e| plays(e, 0.5)).then_some(()) }).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    together(&six, 0.25, "four ways mixed").await;

    // Allowed in the middle of the film: the stream turns into a download without stopping or starting over.
    let had = both.transfers.map.lock().values().next().unwrap().view()["done"].as_u64().unwrap();
    grant(a, &m, both, "granted").await;
    until("now it is being kept", 10, || async {
        (state(both).await["kind"] == "download" || both.store.file(&m.hash).is_some_and(|f| f.origin == "download"))
            .then_some(())
    })
    .await;
    assert!(
        both.transfers.map.lock().values().next().unwrap().view()["done"].as_u64().unwrap() >= had,
        "nothing is fetched twice"
    );
    // The rest has to be there before the film ends: what follows changes files while it runs.
    go(both, "settings.set", json!({"down_limit_kbps": 20_000})).await;
    // Someone late joins the running film.
    go(tardy, "watch.open", json!({"room": room})).await;
    choose(tardy, "stream").await;
    until("late joiner is with everyone", 20, || async {
        (plays(tardy, 1.0) && (place(tardy).unwrap() - place(a).unwrap()).abs() < 0.3).then_some(())
    })
    .await;
    assert!(!room_now(a, &room).await.playback.paused);
    // Seeking takes everyone along, the shifted copy included.
    go(a, "play", json!({"action": "seek", "args": {"position": 60.0}})).await;
    until("all at the new place", 20, || async {
        p.iter().all(|e| place(e).is_some_and(|x| x > 60.5 && x < 80.0) && paused(e) == Some(false)).then_some(())
    })
    .await;
    // From streaming to a file on disk, at the same place, without leaving the room.
    go(stream, "watch.local", json!({"path": same})).await;
    until("switched", 20, || async {
        (state(stream).await["how"] == "local" && plays(stream, 60.0) && (place(stream).unwrap() - place(a).unwrap()).abs() < 0.3)
            .then_some(())
    })
    .await;
    until("the kept file is whole", 60, || async { both.store.file(&m.hash).filter(|f| f.origin == "download") }).await;
    assert_eq!(std::fs::read(both.store.file(&m.hash).unwrap().path).unwrap(), std::fs::read(&film_path).unwrap());
    println!("BENCH the kept file was whole at {:?} s of 90", place(a));
    go(a, "play", json!({"action": "seek", "args": {"position": 5.0}})).await;
    until("still playing after the switch to the finished file", 20, || async {
        (plays(both, 6.0) && place(both).unwrap() < 40.0).then_some(())
    })
    .await;

    // The host's PC goes away. What was kept still plays, from the library, with nobody else.
    go(keep, "watch.close", json!({})).await;
    until("in the library", 15, || async {
        (!go(keep, "library.list", json!({})).await.as_array().unwrap().is_empty()).then_some(())
    })
    .await;
    a.shutdown().await;
    let l = go(keep, "library.list", json!({})).await;
    assert_eq!((l[0]["media"]["title"].as_str(), l[0]["there"].as_bool()), (Some("Night Harbor"), Some(true)));
    assert!(l[0]["thumb"].as_str().unwrap().starts_with("data:image/jpeg"));
    go(keep, "watch.solo", json!({"hash": m.hash})).await;
    until("plays alone", 10, || async { plays(keep, 0.5).then_some(()) }).await;
    go(keep, "play", json!({"action": "seek", "args": {"position": 50.0}})).await;
    until("seeks alone", 10, || async { plays(keep, 50.3).then_some(()) }).await;
    go(keep, "play", json!({"action": "pause"})).await;
    until("pauses alone", 5, || async { (paused(keep) == Some(true)).then_some(()) }).await;
    go(keep, "watch.close", json!({})).await;
    let l = go(keep, "library.list", json!({})).await;
    assert!((l[0]["position"].as_f64().unwrap() - 50.5).abs() < 2.0, "comes back to the same place: {}", l[0]["position"]);
    // Removing the entry keeps the file; deleting the file takes a separate yes.
    let path = l[0]["path"].as_str().unwrap().to_string();
    go(keep, "library.remove", json!({"hash": m.hash})).await;
    assert!(Path::new(&path).exists() && go(keep, "library.list", json!({})).await.as_array().unwrap().is_empty());
    // A person's own file can never be deleted from here.
    assert!(exact.dispatch("library.remove", json!({"hash": m.hash, "delete_file": true})).await.is_err() && same.exists());
    for e in &p[1..] {
        e.shutdown().await;
    }
}

/// Every kind of file offered for playing while it arrives does so, with the index at the end or the start,
/// long before it is complete.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn containers_play_before_they_are_complete() {
    let d = tempfile::tempdir().unwrap();
    let src = film(d.path(), "src.mkv", 3, 100, 6);
    let s = src.to_str().unwrap();
    let mut kinds = vec![];
    for (name, extra) in [
        ("a.mkv", vec!["-c", "copy"]),
        ("index at the end.mp4", vec!["-c", "copy", "-movflags", "-faststart"]),
        ("index first.mp4", vec!["-c", "copy", "-movflags", "+faststart"]),
        ("a.mov", vec!["-c", "copy", "-movflags", "-faststart"]),
        ("a.ts", vec!["-c", "copy"]),
        ("a.m2ts", vec!["-c", "copy"]),
        ("a.avi", vec!["-c:v", "copy", "-bsf:v", "h264_mp4toannexb", "-c:a", "libmp3lame"]),
        ("a.flv", vec!["-c", "copy"]),
        (
            "a.mpg",
            vec![
                "-c:v",
                "mpeg2video",
                "-b:v",
                "6M",
                "-minrate",
                "6M",
                "-maxrate",
                "6M",
                "-bufsize",
                "2M",
                "-c:a",
                "mp2",
                "-ar",
                "48000",
            ],
        ),
        ("a.wmv", vec!["-c:v", "wmv2", "-b:v", "6M", "-minrate", "6M", "-maxrate", "6M", "-bufsize", "6M", "-c:a", "wmav2"]),
        (
            "a.webm",
            vec![
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-b:v",
                "6M",
                "-minrate",
                "6M",
                "-maxrate",
                "6M",
                "-c:a",
                "libopus",
            ],
        ),
        ("a.ogv", vec!["-c:v", "libtheora", "-b:v", "6M", "-c:a", "libvorbis"]),
    ] {
        let out = d.path().join(name);
        let mut a = vec!["-i", s];
        a.extend(extra);
        a.push(out.to_str().unwrap());
        ffmpeg(&a);
        kinds.push(out);
    }
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    join(&b, &invite(&a, &room).await, "omar").await;
    go(&a, "watch.open", json!({"room": room})).await;
    go(&b, "watch.open", json!({"room": room})).await;
    // A disc image can't be read until it is complete, and says so.
    let iso = d.path().join("disc.iso");
    std::fs::copy(&src, &iso).unwrap();
    kinds.push(iso);
    for f in kinds {
        let name = f.file_name().unwrap().to_str().unwrap().to_string();
        go(&a, "share.add", json!({"room": room, "paths": [f]})).await;
        let m = until("shared", 40, || async {
            let l = go(&a, "share.list", json!({})).await;
            assert!(l[0]["stage"] != "failed", "{l}");
            let l: Vec<Media> = serde_json::from_value(api(&a, "media.list", json!({"room": room})).await).unwrap();
            l.into_iter().find(|m| m.name == name)
        })
        .await;
        go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
        until("asked", 10, || async {
            let s = state(&b).await;
            (s["stage"] == "choosing" && s["media"] == m.id.as_str()).then_some(())
        })
        .await;
        if name == "disc.iso" {
            let o = go(&b, "watch.options", json!({})).await;
            assert!(
                o["ways"]["progressive"]["ok"] == false
                    && o["ways"]["progressive"]["why"].as_str().unwrap().contains("disc image"),
                "{o}"
            );
            assert!(o["ways"]["stream"]["ok"] == false && o["ways"]["download"]["ok"] == true);
            assert!(b.dispatch("watch.how", json!({"how": "progressive"})).await.is_err());
            break;
        }
        // Enough to watch, not enough to have it all before the test looks.
        go(&b, "settings.set", json!({"down_limit_kbps": m.size * 8 / 25_000})).await;
        let t = Instant::now();
        go(&b, "watch.how", json!({"how": "progressive"})).await;
        until(&format!("{name} plays"), 25, || async { plays(&b, 0.3).then_some(()) }).await;
        let (first, part) = (t.elapsed().as_secs_f64(), b.transfers.map.lock().get(&m.hash).map_or(1.0, |t| t.progress()));
        go(&a, "play", json!({"action": "seek", "args": {"position": 85.0}})).await;
        until(&format!("{name} jumps ahead"), 25, || async { (plays(&b, 85.2) && pos(&b).unwrap() < 99.0).then_some(()) }).await;
        println!("PROVEN {name}: playing after {first:.1} s with {:.0}% here, and jumped to the end part", part * 100.0);
        assert!(part < 0.9, "{name}: {part}");
        b.transfer_control(&m.hash, "cancel").unwrap();
    }
    a.shutdown().await;
    b.shutdown().await;
}

/// Little room on the disk, a slow host and someone downloading at the same time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn streams_come_first_and_leave_little_behind() {
    let d = tempfile::tempdir().unwrap();
    // 100 MB at 4 Mbit/s would take too long to encode; repeat a short one.
    let one = film(d.path(), "one.mkv", 11, 60, 8);
    let list = d.path().join("list.txt");
    std::fs::write(&list, format!("file '{}'\n", one.display()).repeat(10)).unwrap();
    let long = d.path().join("Long Film (2020).mkv");
    ffmpeg(&["-f", "concat", "-safe", "0", "-i", list.to_str().unwrap(), "-c", "copy", long.to_str().unwrap()]);
    let size = std::fs::metadata(&long).unwrap().len();
    assert!(size > 550_000_000);
    let big = d.path().join("big.bin");
    let noise: Vec<u8> = (0..100_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(&big, &noise).unwrap();
    let (a, b, c) = (person(d.path(), "a").await, person(d.path(), "b").await, person(d.path(), "c").await);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    let inv = invite(&a, &room).await;
    join(&b, &inv, "omar").await;
    join(&c, &inv, "sara").await;
    go(&a, "share.add", json!({"room": room, "paths": [long, big]})).await;
    let l: Vec<Media> = until("both shared", 60, || async {
        let l: Vec<Media> = serde_json::from_value(api(&a, "media.list", json!({"room": room})).await).unwrap();
        (l.len() == 2).then_some(l)
    })
    .await;
    let (m, file) = (l.iter().find(|m| m.kind == "video").unwrap(), l.iter().find(|m| m.kind == "file").unwrap());
    // 20 Mbit/s of upload for an 8 Mbit/s film and a download that would take everything.
    go(&a, "settings.set", json!({"up_limit_kbps": 20_000})).await;
    go(&c, "dl.start", json!({"id": file.id})).await;
    until("downloading", 15, || async { c.transfers.map.lock().values().any(|t| t.progress() > 0.03).then_some(()) }).await;
    // No cache allowed at all: only what surrounds the playhead may be on disk.
    go(&b, "settings.set", json!({"cache_gb": 0})).await;
    go(&b, "watch.open", json!({"room": room})).await;
    go(&a, "watch.open", json!({"room": room})).await;
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    choose(&b, "stream").await;
    let t = Instant::now();
    until("starts despite the download", 30, || async { plays(&b, 0.5).then_some(()) }).await;
    println!("BENCH stream starts beside a full-speed download, 20 Mbit/s upload: {:.1} s", t.elapsed().as_secs_f64());
    // Fifteen seconds without one stop.
    let (p0, t0, mut stops) = (pos(&b).unwrap(), Instant::now(), 0);
    while t0.elapsed() < Duration::from_secs(15) {
        stops += u32::from(b.play.player.lock().as_ref().unwrap().flag("paused-for-cache"));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(stops, 0);
    assert!((pos(&b).unwrap() - p0 - t0.elapsed().as_secs_f64()).abs() < 0.5);
    let up = go(&a, "host.status", json!({})).await["uploads"].clone();
    println!("uploads: {up}");
    assert!(
        up.as_array().unwrap().len() >= 2 && up.as_array().unwrap().iter().any(|u| u["speed"].as_f64().unwrap() > 0.0),
        "{up}"
    );
    // The host stops that one download. The film doesn't notice.
    grant(&a, file, &c, "paused").await;
    until("paused by the host", 20, || async {
        (go(&c, "dl.list", json!({})).await["items"][0]["hold"] == "paused").then_some(())
    })
    .await;
    let held = c.transfers.map.lock().values().next().unwrap().progress();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(c.transfers.map.lock().values().next().unwrap().progress() - held < 0.02);
    grant(&a, file, &c, "granted").await;

    // Now fast, and jumping through the film. What was watched is given back to the disk.
    go(&a, "settings.set", json!({"up_limit_kbps": 0})).await;
    let part = b.dirs.cache.join("media").join(format!("{}.part", m.hash));
    let used = || {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&part).map_or(0, |x| x.blocks() * 512)
    };
    let mut most = 0;
    for at in [120.0, 300.0, 480.0, 60.0] {
        go(&a, "play", json!({"action": "seek", "args": {"position": at}})).await;
        until("plays there", 25, || async { (plays(&b, at + 0.3) && pos(&b).unwrap() < at + 20.0).then_some(()) }).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        most = most.max(used());
    }
    println!("BENCH streaming {:.0} MB with no cache allowed: at most {:.0} MB on disk", size as f64 / 1e6, most as f64 / 1e6);
    assert!(most < 330_000_000 && most > 0, "{most}");
    go(&b, "watch.close", json!({})).await;
    until("the download finishes intact", 60, || async { c.store.file(&file.hash) }).await;
    assert_eq!(std::fs::read(c.store.file(&file.hash).unwrap().path).unwrap(), noise);
    for e in [&a, &b, &c] {
        e.shutdown().await;
    }
}

/// The app is closed in the middle of watching a download, and the host leaves in the middle of a stream.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interruptions_pick_up_where_they_were() {
    let d = tempfile::tempdir().unwrap();
    let f = film(d.path(), "Harbor (2021).mkv", 21, 100, 6);
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let room = host(&a).await;
    rules(&a, &room, json!({"approve": false})).await;
    join(&b, &invite(&a, &room).await, "omar").await;
    go(&a, "share.add", json!({"room": room, "paths": [f]})).await;
    let m = shared(&a, &room).await;
    go(&b, "settings.set", json!({"down_limit_kbps": 14_000, "watch_how": "progressive"})).await;
    for e in [&a, &b] {
        go(e, "watch.open", json!({"room": room})).await;
    }
    // A saved preference means not being asked.
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("playing without a question", 30, || async { (plays(&a, 1.0) && plays(&b, 1.0)).then_some(()) }).await;
    let had = b.transfers.map.lock().values().next().unwrap().progress();
    b.shutdown().await;
    assert!(had > 0.01 && had < 0.9, "{had}");
    until("the room sees that they dropped", 10, || async {
        room_now(&a, &room).await.members.iter().any(|m| m.lost.is_some()).then_some(())
    })
    .await;
    let b = person(d.path(), "b").await;
    until("back", 15, || async { b.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
    go(&b, "watch.open", json!({"room": room})).await;
    until("watching again with everyone", 30, || async {
        (plays(&b, 2.0) && (pos(&b).unwrap() - pos(&a).unwrap()).abs() < 0.3).then_some(())
    })
    .await;
    assert!(b.transfers.map.lock().values().next().unwrap().progress() >= had - 0.1, "the first part wasn't fetched again");
    // The connection drops in the middle; the film carries on from the buffer and nothing is lost.
    a.host_drop_for_test(&b.link().unwrap().me()).await;
    let p = pos(&b).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(pos(&b).unwrap() > p + 2.0, "kept playing");
    until("reconnected", 10, || async { b.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
    until("ready again", 10, || async {
        room_now(&a, &room).await.members.iter().all(|m| m.lost.is_none() && m.ready == Ready::Ready).then_some(())
    })
    .await;
    // Paused by the host in the middle of it, and then refused: the film goes on, but nothing more is kept.
    grant(&a, &m, &b, "paused").await;
    go(&a, "play", json!({"action": "seek", "args": {"position": 70.0}})).await;
    until("watching goes on while the download is paused", 25, || async {
        (plays(&b, 70.5) && go(&b, "dl.list", json!({})).await["items"][0]["hold"] == "paused").then_some(())
    })
    .await;
    grant(&a, &m, &b, "denied").await;
    until("turned into a plain stream", 10, || async { (state(&b).await["kind"] == "stream").then_some(()) }).await;
    go(&a, "play", json!({"action": "seek", "args": {"position": 40.0}})).await;
    until("still watching", 25, || async { (plays(&b, 40.5) && pos(&b).unwrap() < 60.0).then_some(()) }).await;
    grant(&a, &m, &b, "granted").await;
    go(&b, "watch.how", json!({"how": "progressive"})).await;
    go(&b, "settings.set", json!({"down_limit_kbps": 0})).await;
    let done = until("complete", 60, || async { b.store.file(&m.hash).filter(|f| f.origin == "download") }).await;
    assert_eq!(std::fs::read(done.path).unwrap(), std::fs::read(&f).unwrap());
    a.shutdown().await;
    b.shutdown().await;
}
