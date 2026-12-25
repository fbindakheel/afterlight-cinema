//! Looking for subtitles online, against a stand-in for both services.
mod common;
use axum::{Json, Router, extract::Query, http::HeaderMap, response::IntoResponse, routing::get};
use common::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::Write;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn found_seen_and_added_only_by_hand() {
    let d = tempfile::tempdir().unwrap();
    let say: Arc<Mutex<(u16, u32, String)>> = Arc::new(Mutex::new((200, 0, String::new())));
    let s = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", s.local_addr().unwrap());
    let lines =
        |a: &str| (0..20).map(|i| format!("{}\n00:00:{i:02},000 --> 00:00:{i:02},900\n{a} {i}\n\n", i + 1)).collect::<String>();
    let (one, two) = (say.clone(), base.clone());
    let open = move |h: HeaderMap, Query(q): Query<HashMap<String, String>>| {
        let mut s = one.lock();
        s.1 += 1;
        s.2 = format!("{q:?} {:?}", h.get("user-agent"));
        let code = if h.get("api-key").is_none_or(|k| k != "good-key") { 401 } else { s.0 };
        async move {
            let hit = |id: u32, lang: &str, name: &str, exact: bool| {
                json!({"attributes": {"language": lang, "release": name, "moviehash_match": exact, "download_count": 50, "hearing_impaired": false,
                    "feature_details": {"year": 2021, "title": "The Salt Road"}, "files": [{"file_id": id, "file_name": format!("{name}.srt")}]}})
            };
            let v = json!({"data": [hit(1, "en", "The.Salt.Road.WEB", false), hit(2, "ar", "Exact.One", true), hit(3, "fr", "Not asked for", false), hit(4, "en", "Page", false)]});
            (axum::http::StatusCode::from_u16(code).unwrap(), Json(v)).into_response()
        }
    };
    let (en, ar) = (lines("Hello there, how are you today"), lines("مرحبا كيف حالك اليوم"));
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    z.start_file("../../../evil.srt", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(en.as_bytes()).unwrap();
    let pack = z.finish().unwrap().into_inner();
    let app = Router::new()
        .route("/open/subtitles", get(open))
        .route(
            "/open/download",
            axum::routing::post(move |Json(v): Json<Value>| async move {
                Json(json!({"link": format!("{two}/f/{}", v["file_id"]), "remaining": 4}))
            }),
        )
        .route("/f/2", get(|| async move { ar }))
        .route("/f/4", get(|| async { "<html>Please sign in</html>" }))
        .route(
            "/subdl/subtitles",
            get(|| async {
                Json(json!({"status": true, "results": [{"name": "The Salt Road", "year": 2021}], "subtitles": [
                    {"release_name": "The.Salt.Road.2021.DVDRip", "language": "EN", "url": "/subtitle/12-34.zip"},
                    {"release_name": "Elsewhere", "language": "EN", "url": "/subtitle/../../x.zip"},
                    {"release_name": "Elsewhere", "language": "EN", "url": "https://bad.example/subtitle/1.zip"}]}))
            }),
        )
        .route("/files/subtitle/12-34.zip", get(move || async move { pack }));
    tokio::spawn(async move { axum::serve(s, app).await });

    let (a, b) = (person(d.path(), "a").await, person(d.path(), "b").await);
    for e in [&a, &b] {
        *e.finder.open.lock() = format!("{base}/open");
        *e.finder.subdl.lock() = format!("{base}/subdl");
        *e.finder.subdl_files.lock() = format!("{base}/files");
    }
    let room = host(&a).await;
    go(&a, "share.add", json!({"room": room, "paths": [video(d.path())]})).await;
    let m = shared(&a, &room).await;
    let ask = json!({"media": m.id, "langs": ["ar", "en"]});
    let fails = |e: &Arc<Engine>, m: &'static str, v: Value| {
        let e = e.clone();
        async move { e.dispatch(m, v).await.unwrap_err().to_string() }
    };
    assert!(fails(&a, "subs.find", ask.clone()).await.contains("free key"));
    assert_eq!(say.lock().1, 0, "nothing is sent without a key");
    assert!(fails(&a, "subs.find.key", json!({"from": "open", "key": "bad"})).await.contains("doesn't accept"));
    assert_eq!(go(&a, "subs.find.state", json!({})).await["open"], false, "a refused key isn't kept");
    go(&a, "subs.find.key", json!({"from": "open", "key": "good-key"})).await;
    go(&a, "subs.find.key", json!({"from": "subdl", "key": "k2"})).await;
    let all = go(&a, "settings.get", json!({})).await.to_string() + &go(&a, "subs.find.state", json!({})).await.to_string();
    assert!(!all.contains("good-key"));

    let f = go(&a, "subs.find", ask.clone()).await;
    let list = f["list"].as_array().unwrap();
    assert_eq!((&list[0]["release"], &list[0]["fit"]), (&json!("Exact.One"), &json!("exact")));
    assert_eq!(list.len(), 4, "no other language, no other address: {f}");
    let sent = say.lock().2.clone();
    assert!(sent.contains("moviehash") && sent.contains("AfterlightCinema/"), "{sent}");
    assert!(!sent.contains("layla") && !sent.contains("Layla") && !sent.contains(&room));
    let n = say.lock().1;
    go(&a, "subs.find", ask.clone()).await;
    assert_eq!(say.lock().1, n, "asked once");

    // Got, looked at, and only then added. Nothing already there changes.
    // The film's own subtitles may still be arriving, so only what somebody added counts.
    let added = async || shared(&a, &room).await.subs.iter().filter(|s| s.origin == "imported").count();
    let got = go(&a, "subs.find.get", json!({"from": "open", "id": "2", "media": m.id})).await;
    let peek = go(&a, "subs.peek", json!({"path": got["path"]})).await;
    assert_eq!((&peek["lang"], &peek["cues"]), (&json!("ar"), &json!(20)));
    assert_eq!(added().await, 0);
    go(&a, "subs.import", json!({"media": m.id, "path": got["path"], "share": true, "lang": "ar"})).await;
    assert_eq!(added().await, 1);
    let zip = go(&a, "subs.find.get", json!({"from": "subdl", "id": "/subtitle/12-34.zip", "media": m.id})).await;
    assert!(std::path::Path::new(zip["path"].as_str().unwrap()).starts_with(d.path().join("a/cache/found")));
    assert!(
        !fails(&a, "subs.find.get", json!({"from": "open", "id": "4", "media": m.id})).await.is_empty(),
        "a web page isn't subtitles"
    );
    assert!(fails(&a, "subs.find.get", json!({"from": "open", "id": "99", "media": m.id})).await.contains("Search again"));

    // One service failing doesn't hide the other.
    say.lock().0 = 429;
    let other = json!({"media": m.id, "langs": ["en"]});
    let f = go(&a, "subs.find", other.clone()).await;
    assert!(f["notes"][0].as_str().unwrap().contains("slow down") && f["list"].as_array().unwrap().len() == 1, "{f}");
    let n = say.lock().1;
    go(&a, "subs.find", other).await;
    assert_eq!(say.lock().1, n, "it is left alone for a while");

    // Someone outside the room learns nothing about its films, not even with a key.
    let other = api(&a, "room.create", json!({"name": "Other", "ask": false})).await["id"].as_str().unwrap().to_string();
    let link = go(&a, "invite.link", json!({"room": other})).await["link"].as_str().unwrap().to_string();
    join(&b, &link, "omar").await;
    say.lock().0 = 200;
    go(&b, "subs.find.key", json!({"from": "open", "key": "good-key"})).await;
    let n = say.lock().1;
    fails(&b, "subs.find", ask).await;
    assert_eq!(say.lock().1, n);
}
