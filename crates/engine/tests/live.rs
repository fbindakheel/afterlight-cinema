//! Subtitles that appear while they are being made: in the order they are needed, once each, through
//! pauses, restarts and too little memory. A stand-in for the speech model "hears" one line every five
//! seconds; the real worker's cutting is checked in `tests/subtitle_worker.py`.
#![cfg(unix)]
mod common;
use axum::{Json, Router, response::IntoResponse, routing::*};
use common::*;
use std::sync::atomic::{AtomicBool, AtomicU32};

const LONG: usize = 1500;

/// Follows the worker's protocol. Speech everywhere, except that nobody talks near a border.
const EAR: &str = include_str!("../../../tests/fixtures/fake_ear.py");

#[derive(Default)]
struct Ollama {
    asked: parking_lot::Mutex<Vec<(String, String)>>,
    full: AtomicBool,
    unloaded: AtomicU32,
}
async fn translator(seen: Arc<Ollama>) -> String {
    let (s, u) = (seen.clone(), seen.clone());
    let chat = move |Json(v): Json<Value>| {
        let seen = s.clone();
        async move {
            if seen.full.swap(false, SeqCst) {
                let e = json!({"error": "model requires more system memory (9.1 GiB) than is available (4.0 GiB)"});
                return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }
            let arabic = v["messages"][0]["content"].as_str().unwrap().contains("Arabic");
            let q: Value = serde_json::from_str(v["messages"][1]["content"].as_str().unwrap()).unwrap();
            let l: Vec<Value> = q["lines"].as_array().unwrap().iter().map(|l| {
                let t = l["text"].as_str().unwrap();
                seen.asked.lock().push((if arabic { "ar" } else { "en" }.into(), t.into()));
                let n: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
                json!({"id": l["id"], "text": if arabic { format!("هذا هو السطر رقم {n}") } else { format!("This is line number {n}") }})
            }).collect();
            let a = json!({"message": {"content": json!({"lines": l}).to_string()}, "done": true});
            format!("{a}\n").into_response()
        }
    };
    let app = Router::new()
        .route("/api/tags", get(|| async { Json(json!({"models": [{"name": "gemma4:12b"}]})) }))
        .route("/api/version", get(|| async { Json(json!({"version": "test"})) }))
        .route("/api/ps", get(|| async { Json(json!({"models": [{"name": "gemma4:12b", "size": 100, "size_vram": 100}]})) }))
        .route(
            "/api/generate",
            post(move || async move {
                u.unloaded.fetch_add(1, SeqCst);
                Json(json!({}))
            }),
        )
        .route("/api/chat", post(chat));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    at
}
async fn cues(e: &Arc<Engine>, id: &str) -> Vec<afterlight_engine::subs::Cue> {
    serde_json::from_value(go(e, "subs.cues", json!({"id": id})).await["cues"].clone()).unwrap()
}
async fn job(e: &Arc<Engine>) -> Value {
    go(e, "subs.jobs", json!({})).await[0].clone()
}
fn track<'a>(m: &'a Media, lang: &str) -> Option<&'a SubMeta> {
    m.subs.iter().find(|s| s.lang == lang)
}
/// Every line once, in its place, in all three languages.
async fn complete(e: &Arc<Engine>, m: &Media) {
    for (lang, word) in [("ja", "セリフ"), ("en", "This is line"), ("ar", "السطر")] {
        assert_eq!(m.subs.iter().filter(|s| s.lang == lang).count(), 1);
        let c = cues(e, &track(m, lang).unwrap().id).await;
        assert_eq!(c.len(), LONG / 5, "{lang}");
        for (i, c) in c.iter().enumerate() {
            assert!((c.start - (i * 5) as f64).abs() < 0.01 && c.text.contains(word), "{lang} {i}: {c:?}");
            assert_eq!(c.text.chars().filter(|c| c.is_ascii_digit()).collect::<String>(), i.to_string());
        }
    }
}

// One test, because every engine in a process reads the same environment.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn subtitles_appear_where_they_are_needed() {
    let d = tempfile::tempdir().unwrap();
    let (ear, log) = (d.path().join("python"), d.path().join("log"));
    let write = |pace: &str| {
        std::fs::write(&ear, EAR.replace("LOG", &log.to_string_lossy()).replace("PACE", pace)).unwrap();
        std::fs::set_permissions(&ear, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    };
    write("0.25");
    let seen = Arc::new(Ollama::default());
    // SAFETY: set before any engine exists that could read the environment.
    unsafe {
        std::env::set_var("AFTERLIGHT_OLLAMA", translator(seen.clone()).await);
        std::env::set_var("AFTERLIGHT_PYTHON", &ear);
        std::env::set_var("AFTERLIGHT_FAKE_MODELS", "1");
    }
    let file = d.path().join("Slow Boat (2020).mkv");
    let long = LONG.to_string();
    ffmpeg(&[
        "-y",
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc=s=64x64:r=5:d={long}"),
        "-f",
        "lavfi",
        "-i",
        &format!("sine=f=300:d={long}"),
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "10",
        "-c:a",
        "aac",
        "-b:a",
        "48k",
        file.to_str().unwrap(),
    ]);
    let (a, b) = (person(&d.path().join("one"), "a").await, person(&d.path().join("one"), "b").await);
    go(&a, "settings.set", json!({"translator": "gemma4"})).await;
    let room = host(&a).await;
    let inv = go(&a, "invite.link", json!({"room": room})).await["link"].as_str().unwrap().to_string();
    join(&b, &inv, "omar").await;

    // 1. The friend sees the first lines long before the film has been heard.
    let t = Instant::now();
    go(&a, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = until("the first Arabic lines", 30, || async {
        let l: Vec<Media> = serde_json::from_value(api(&b, "media.list", json!({"room": room})).await).unwrap();
        l.into_iter().next().filter(|m| track(m, "ar").is_some())
    })
    .await;
    let ar = track(&m, "ar").unwrap();
    println!("BENCH first translated lines after {:.1} s, covering {:.0}%", t.elapsed().as_secs_f64(), ar.part.unwrap() * 100.0);
    assert!(ar.part.unwrap() < 0.3 && track(&m, "ja").unwrap().part.unwrap() < 0.5);
    let c = cues(&b, &ar.id).await;
    assert!(c.len() < 100 && c[0].start < 0.1 && c.iter().all(|c| c.text.contains("السطر")), "only finished lines: {c:?}");
    let ids: Vec<String> = m.subs.iter().map(|s| s.id.clone()).collect();

    // 2. Someone jumps far ahead, and that scene is next.
    go(&a, "watch.open", json!({"room": room})).await;
    go(&a, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("it plays", 30, || async { pos(&a).filter(|p| *p > 0.2) }).await;
    go(&a, "play", json!({"action": "seek", "args": {"position": 1210.0}})).await;
    until("it is there", 20, || async { pos(&a).filter(|p| *p > 1209.0) }).await;
    let at = std::fs::read_to_string(&log).unwrap().lines().count();
    let next = until("the next pieces", 20, || async {
        let l: Vec<f64> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .skip(at)
            .filter_map(|l| l.strip_prefix("piece ")?.parse().ok())
            .collect();
        (l.len() >= 5).then_some(l)
    })
    .await;
    // The piece being heard when they jumped is finished first, and one may have been under way before that.
    let next = &next[next.iter().position(|t| *t > 1160.0).filter(|i| *i < 3).expect("soon")..];
    assert!(next.iter().all(|t| (1160.0..1400.0).contains(t)), "{next:?}");

    // 3. Paused: the speech model leaves memory, nothing more is asked, and it goes on where it was.
    go(&a, "subs.pause", json!({"id": m.id, "on": true})).await;
    until("paused", 10, || async { (job(&a).await["stage"] == "paused").then_some(()) }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let still = std::fs::read_to_string(&log).unwrap();
    let running = Command::new("pgrep").args(["-f", ear.to_str().unwrap()]).output().unwrap().stdout;
    assert!(running.is_empty() && seen.unloaded.load(SeqCst) > 0, "{running:?}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(std::fs::read_to_string(&log).unwrap(), still);
    let part = job(&a).await["heard"].as_f64().unwrap();
    assert!(part > 0.0 && part < 1.0);

    // 4. The app closes in the middle and opens again. Nothing that was heard is heard twice.
    a.shutdown().await;
    b.shutdown().await;
    drop((a, b));
    write("0.02");
    let a = person(&d.path().join("one"), "a").await;
    let m = until("all three languages", 60, || async {
        let v = a.dispatch("api", json!({"method": "media.list", "params": {"room": room}})).await.ok()?;
        let m = serde_json::from_value::<Vec<Media>>(v).unwrap().remove(0);
        (m.subs.len() == 3 && m.subs.iter().all(|s| s.part.is_none())).then_some(m)
    })
    .await;
    complete(&a, &m).await;
    assert!(ids.iter().all(|i| m.subs.iter().any(|s| s.id == *i)), "the tracks people chose are still the same ones");
    let l = std::fs::read_to_string(&log).unwrap();
    let mut heard: Vec<&str> = l.lines().filter(|l| l.starts_with("piece")).collect();
    let all = heard.len();
    heard.sort();
    heard.dedup();
    assert!(all - heard.len() <= 1, "at most the piece that was interrupted: {}", all - heard.len());
    let mut asked = seen.asked.lock().clone();
    let all = asked.len();
    asked.sort();
    asked.dedup();
    assert!(all - asked.len() <= 20 && asked.len() == LONG / 5 * 2, "{all} {}", asked.len());
    let work = d.path().join("one/a/cache/subs").join(&m.hash);
    let left: Vec<_> = std::fs::read_dir(work).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert!(!left.iter().any(|f| f.ends_with(".wav") || f.starts_with("asr") && f.ends_with(".part.json")), "{left:?}");
    a.shutdown().await;

    // 5. There seemed to be room for both models at once, but there isn't: they take turns, and the person hears nothing of it.
    seen.full.store(true, SeqCst);
    seen.asked.lock().clear();
    let c = person(&d.path().join("two"), "c").await;
    c.ai_memory.store(24_000_000_000, SeqCst);
    go(&c, "settings.set", json!({"translator": "gemma4"})).await;
    let room = host(&c).await;
    go(&c, "share.add", json!({"room": room, "paths": [file]})).await;
    let m = until("again", 60, || async {
        let j = job(&c).await;
        assert_ne!(j["stage"], "failed", "{j}");
        let m = serde_json::from_value::<Vec<Media>>(api(&c, "media.list", json!({"room": room})).await).unwrap().pop()?;
        (j["stage"] == "done").then_some(m)
    })
    .await;
    complete(&c, &m).await;
    c.shutdown().await;
}
