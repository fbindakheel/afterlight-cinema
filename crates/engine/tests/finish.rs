//! The moment a film is complete.
mod common;
use common::*;

/// What the player gets from the engine beside it, on this PC.
async fn as_the_player(url: &str) -> Vec<u8> {
    let (at, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let mut c = tokio::net::TcpStream::connect(at).await.unwrap();
    c.write_all(format!("GET /{path} HTTP/1.1\r\nhost: {at}\r\nconnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut all = vec![];
    c.read_to_end(&mut all).await.unwrap();
    let body = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert!(all.starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&all[..body]));
    all.split_off(body)
}
/// A small film is complete within moments, just when the player opens it. Whatever it reads then has to be the film,
/// also in the instant in which the finished file moves to its place.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_film_can_be_read_while_it_moves_into_place() {
    use afterlight_engine::transfer::Kind;
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    let room = host(&a).await;
    let link = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    join(&b, &link, "omar").await;
    let f = film(d.path(), "Short.mkv", 3, 8, 1);
    go(&a, "share.add", json!({"room": room, "paths": [f]})).await;
    let m = shared(&a, &room).await;
    let mut read = 0;
    for _ in 0..25 {
        b.transfer_start(&m.id, Kind::Stream).await.unwrap();
        while b.store.file(&m.hash).is_none() || b.transfers.map.lock().contains_key(&m.hash) {
            let got = as_the_player(&b.loopback(&m.hash)).await;
            assert!(
                got.len() as u64 == m.size && blake3::hash(&got).to_hex().as_str() == m.hash,
                "read something else after {read}"
            );
            read += 1;
        }
        let old = b.store.file(&m.hash).unwrap();
        std::fs::remove_file(&old.path).unwrap();
        b.store.drop_file(&m.hash).unwrap();
        assert!(!old.path.with_file_name(format!("{}.part", m.hash)).exists(), "nothing is left behind");
    }
    assert!(read > 25, "{read}");
}
