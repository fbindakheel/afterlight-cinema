//! Files that call themselves films but only point to other files on the PC.
mod common;
use common::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_list_cannot_pass_on_another_file() {
    let d = tempfile::tempdir().unwrap();
    let a = person(d.path(), "a").await;
    let room = host(&a).await;
    let secret = film(d.path(), "private.mkv", 5, 4, 1);
    let bad = d.path().join("Film (2020).mkv");
    std::fs::write(&bad, format!("ffconcat version 1.0\nfile {}\n", secret.file_name().unwrap().to_string_lossy())).unwrap();
    go(&a, "share.add", json!({"room": room, "paths": [bad]})).await;
    // It goes out as the small text file it is, not as a film, and shows nothing of the other one.
    let m = shared(&a, &room).await;
    assert_eq!((m.kind.as_str(), m.info.duration, m.size < 100), ("file", 0.0, true));
    // Checking someone's own copy, pictures and sound all go through the same door.
    let (probe, mpeg) = (std::path::Path::new("ffprobe"), std::path::Path::new("ffmpeg"));
    assert!(afterlight_engine::media::probe(probe, &bad).await.is_err());
    assert!(afterlight_engine::media::thumbnail(mpeg, &bad, 4.0, false, 320).await.is_none());
    assert!(afterlight_engine::media::probe(probe, &secret).await.is_ok());
    a.shutdown().await;
}
