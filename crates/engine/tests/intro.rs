//! Openings found in real encoded files, by the PC that shared them, and seen by everyone in the room.
mod common;
use common::*;

/// An episode: a cold open, the opening, a story of its own, the ending, and sometimes a preview after it.
fn episode(d: &Path, n: u32, cold: usize, after: usize, codec: &str) -> PathBuf {
    let out = d.join(format!("Paper Lanterns S01E{n:02}.mkv"));
    let (op, ed) = (d.join("op.wav"), d.join("ed.wav"));
    let mut parts = vec![];
    for (k, (seed, long)) in
        [(100 + n as u64, cold), (200 + n as u64, 330 - cold), (300 + n as u64, after)].into_iter().enumerate()
    {
        let p = d.join(format!("p{n}-{k}.wav"));
        tune(seed * 7919, long, &p);
        parts.push(p);
    }
    let files = [&parts[0], &op, &parts[1], &ed, &parts[2]];
    let mut a = vec![
        "-y".to_string(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("color=c=black:s=64x36:r=5:d={}", cold + 45 + 330 - cold + 40 + after),
    ];
    files.iter().for_each(|f| a.extend(["-i".into(), f.to_str().unwrap().into()]));
    // Louder or quieter from one episode to the next, as they are.
    let mix = format!("[1:a][2:a][3:a][4:a][5:a]concat=n=5:v=0:a=1,volume={}[a]", [1.0, 0.6, 1.4, 0.8][n as usize % 4]);
    a.extend([
        "-filter_complex".into(),
        mix,
        "-map".into(),
        "0:v".into(),
        "-map".into(),
        "[a]".into(),
        "-c:v".into(),
        "mpeg4".into(),
        "-c:a".into(),
        codec.into(),
        "-b:a".into(),
        "80k".into(),
    ]);
    a.push(out.to_str().unwrap().into());
    ffmpeg(&a.iter().map(String::as_str).collect::<Vec<_>>());
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_season_shares_its_opening_and_ending() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("Paper Lanterns");
    std::fs::create_dir_all(&dir).unwrap();
    tune(11, 45, &dir.join("op.wav"));
    tune(22, 40, &dir.join("ed.wav"));
    let shape = [(1, 1, 1, "aac"), (2, 25, 30, "libmp3lame"), (3, 70, 30, "aac"), (4, 12, 1, "ac3")];
    let files: Vec<_> = shape.iter().map(|(n, c, x, k)| episode(&dir, *n, *c, *x, k)).collect();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    a.intro_wait.store(400, SeqCst);
    let room = host(&a).await;
    let inv = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    join(&b, &inv, "omar").await;
    api(&b, "room.join", json!({"code": afterlight_protocol::InviteLink::decode(&inv).unwrap().c})).await;
    go(&a, "share.add", json!({"room": room, "paths": files})).await;
    let t = Instant::now();
    let all = until("every opening", 60, || async {
        let l: Vec<Media> = serde_json::from_value(api(&b, "media.list", json!({"room": room})).await).unwrap();
        (l.len() == 4 && l.iter().all(|m| m.intro.is_some())).then_some(l)
    })
    .await;
    println!("BENCH openings of four episodes: {:.1} s", t.elapsed().as_secs_f64());
    for (n, cold, after, _) in shape {
        let m = all.iter().find(|m| m.episode == Some(n)).unwrap();
        let (from, to) = m.intro.unwrap();
        println!("BENCH episode {n}: opening {from:.2} to {to:.2}, should be {cold} to {}, {:?}", cold + 45, m.marks);
        assert!((from - cold as f64).abs() < 0.5 && (to - cold as f64 - 45.0).abs() < 0.5);
        assert!(m.marks.intro_sure.unwrap() >= 80);
        let end = 330.0 + 45.0;
        assert!((m.credits.unwrap() - end).abs() < 0.5, "{:?}", m.credits);
        // Something follows only in two of them.
        assert_eq!(m.marks.credits_end.is_some(), after > 1, "{:?}", m.marks);
    }
    // Looking again is quick, changes nothing, and leaves alone what a person has set.
    let m = all.iter().find(|m| m.episode == Some(2)).unwrap();
    api(&b, "media.update", json!({"id": m.id, "title": m.title, "season": 1, "episode": 2, "year": null, "intro": [30.0, 60.0], "credits": m.credits})).await;
    let t = Instant::now();
    let r = go(&a, "intro.find", json!({"room": room})).await;
    assert!(t.elapsed() < Duration::from_secs(10), "what was heard is kept");
    assert_eq!(r["looked"], 4);
    let m: Media = serde_json::from_value(api(&b, "media.get", json!({"id": m.id})).await).unwrap();
    assert_eq!((m.intro, m.marks.intro_by_hand), (Some((30.0, 60.0)), true));
    // The friend has none of the files, so their PC finds nothing to do.
    assert_eq!(go(&b, "intro.find", json!({"room": room})).await["looked"], 0);
}
