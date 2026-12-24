//! Translating a whole film's subtitles while Ollama misbehaves the way it does on real computers.
//! Loopback on Linux: this says nothing about Windows Firewall itself.
#![cfg(unix)]
mod common;
use axum::{
    Json, Router,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::*;
use std::{collections::HashMap, sync::atomic::AtomicU32};

const LINES: usize = 130;

/// What goes wrong at a given request, counted from 1 across restarts.
#[derive(Clone, Copy, PartialEq)]
enum Trouble {
    /// The connection ends in the middle of an answer.
    Drop,
    /// Ollama says the model's process died.
    Crash,
    /// An answer that turns into endless blanks after half its lines.
    Blanks,
    /// An answer stuck on one word. Real ones went on for 7,700 tokens where 440 are enough.
    Loop,
    /// Ollama says there is not enough memory.
    Memory,
    /// Never answers.
    Hang,
}
#[derive(Default)]
struct Seen {
    calls: AtomicU32,
    lines: parking_lot::Mutex<HashMap<String, u32>>,
}

fn piece(t: &str, done: bool) -> String {
    format!("{}\n", json!({"message": {"content": t}, "done": done}))
}
/// Streams answers like Ollama. `trouble` decides by request number.
fn ollama(seen: Arc<Seen>, trouble: impl Fn(u32) -> Option<Trouble> + Clone + Send + Sync + 'static) -> Router {
    let chat = move |Json(v): Json<Value>| {
        let (seen, trouble) = (seen.clone(), trouble.clone());
        async move {
            let what = trouble(seen.calls.fetch_add(1, SeqCst) + 1);
            assert_eq!(v["stream"], true);
            assert!(v["options"]["num_predict"].as_u64().unwrap() > 400, "every request has an end");
            let q: Value = serde_json::from_str(v["messages"][1]["content"].as_str().unwrap()).unwrap();
            let mut all = vec![];
            for l in q["lines"].as_array().unwrap() {
                *seen.lines.lock().entry(l["text"].as_str().unwrap().into()).or_default() += 1;
                all.push(json!({"id": l["id"], "text": format!("ترجمة: {}", "مرحبا ".repeat(1 + l["id"].as_u64().unwrap() as usize % 3))}));
            }
            let whole = json!({"lines": all}).to_string();
            let half = json!({"lines": all[..all.len() / 2]}).to_string();
            let half = half.trim_end_matches("]}").to_string();
            let answer = |status: u16, body: axum::body::Body| -> Response {
                (axum::http::StatusCode::from_u16(status).unwrap(), body).into_response()
            };
            match what {
                None => answer(200, format!("{}{}", piece(&whole, false), piece("", true)).into()),
                Some(Trouble::Drop) => answer(200, piece(&half, false).into()),
                Some(Trouble::Crash) => {
                    answer(500, json!({"error": "llama runner process has terminated: exit status 2"}).to_string().into())
                }
                Some(Trouble::Memory) => answer(
                    500,
                    json!({"error": "model requires more system memory (9.1 GiB) than is available (4.0 GiB)"})
                        .to_string()
                        .into(),
                ),
                Some(Trouble::Hang) => std::future::pending().await,
                Some(Trouble::Loop | Trouble::Blanks) => {
                    let first = futures_util::stream::iter([Ok::<_, std::io::Error>(piece(&half, false))]);
                    let same = if what == Some(Trouble::Loop) { ",{\"id\":99,\"text\":\"لا لا لا لا" } else { "" };
                    let first = futures_util::StreamExt::chain(first, futures_util::stream::iter([Ok(piece(same, false))]));
                    let blanks = futures_util::stream::repeat_with(move || {
                        Ok(piece(if same.is_empty() { "\n      " } else { " لا" }, false))
                    });
                    answer(200, axum::body::Body::from_stream(futures_util::StreamExt::chain(first, blanks)))
                }
            }
        }
    };
    Router::new()
        .route("/api/tags", get(|| async { Json(json!({"models": [{"name": "gemma4:12b"}]})) }))
        .route("/api/version", get(|| async { Json(json!({"version": "test"})) }))
        .route("/api/ps", get(|| async { Json(json!({"models": [{"name": "gemma4:12b", "size": 100, "size_vram": 60}]})) }))
        .route("/api/generate", post(|| async { Json(json!({})) }))
        .route("/api/chat", post(chat))
}
struct Running(tokio::runtime::Runtime);
/// Runs on its own threads, so dropping it cuts every connection as closing Ollama does.
fn serve(port: u16, app: Router) -> Running {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let l = rt.block_on(async {
        let s = tokio::net::TcpSocket::new_v4().unwrap();
        s.set_reuseaddr(true).unwrap();
        s.bind(([127, 0, 0, 1], port).into()).unwrap();
        s.listen(64).unwrap()
    });
    rt.spawn(async move { axum::serve(l, app).await.unwrap() });
    Running(rt)
}
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
fn film(dir: &Path) -> PathBuf {
    let f = dir.join("Long Talk (2020).mp4");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=s=64x64:r=1:d=700", "-c:v", "libx264", "-preset", "ultrafast"])
        .arg(&f)
        .status();
    assert!(made.unwrap().success());
    let at = |s: usize| format!("00:{:02}:{:02}", s / 60, s % 60);
    let srt: String = (0..LINES)
        .map(|i| format!("{}\n{},000 --> {},500\nThis is what she said at number {i}.\n\n", i + 1, at(i * 5 + 1), at(i * 5 + 4)))
        .collect();
    std::fs::write(dir.join("Long Talk (2020).en.srt"), srt).unwrap();
    f
}
async fn job(e: &Arc<Engine>) -> Value {
    go(e, "subs.jobs", json!({})).await[0].clone()
}
async fn arabic(e: &Arc<Engine>, room: &str) -> Vec<afterlight_engine::subs::Cue> {
    let t = until("Arabic", 60, || async {
        let j = job(e).await;
        assert_ne!(j["stage"], "failed", "{j}");
        api(e, "media.list", json!({"room": room})).await[0]["subs"]
            .as_array()?
            .iter()
            .find(|s| s["lang"] == "ar" && s["part"].is_null())
            .cloned()
    })
    .await;
    let c: Vec<afterlight_engine::subs::Cue> =
        serde_json::from_value(go(e, "subs.cues", json!({"id": t["id"]})).await["cues"].clone()).unwrap();
    assert_eq!(c.len(), LINES);
    for (i, c) in c.iter().enumerate() {
        assert!((c.start - (i * 5 + 1) as f64).abs() < 0.01 && c.text.contains("ترجمة"), "line {i}: {c:?}");
    }
    c
}

// One test, because every engine in a process reads the same AFTERLIGHT_OLLAMA.
#[test]
fn a_whole_film_survives_everything_ollama_does() {
    let d = tempfile::tempdir().unwrap();
    let port = free_port();
    // SAFETY: set before any thread exists that could read the environment.
    unsafe { std::env::set_var("AFTERLIGHT_OLLAMA", format!("http://127.0.0.1:{port}")) };
    // Stands in for the built-in translator: it dies after 48 lines the first time.
    let fake = d.path().join("python");
    std::fs::write(&fake, FAKE_WORKER.replace("DIED", &d.path().join("died").to_string_lossy())).unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    unsafe { std::env::set_var("AFTERLIGHT_PYTHON", &fake) };
    let run = || tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let file = film(d.path());

    // 1. Dropped connection, crashed model, endless blanks, and Ollama closed and opened again.
    let seen = Arc::new(Seen::default());
    let trouble = |n| {
        [(2, Trouble::Drop), (3, Trouble::Crash), (5, Trouble::Blanks), (6, Trouble::Loop)].iter().find(|x| x.0 == n).map(|x| x.1)
    };
    let mut server = Some(serve(port, ollama(seen.clone(), trouble)));
    let rt = run();
    let (e, room) = rt.block_on(async {
        let e = person(&d.path().join("one"), "a").await;
        go(&e, "settings.set", json!({"translator": "gemma4"})).await;
        let room = host(&e).await;
        go(&e, "share.add", json!({"room": room, "paths": [file]})).await;
        (e, room)
    });
    rt.block_on(until("half way", 60, || async { (seen.calls.load(SeqCst) >= 7).then_some(()) }));
    server.take().unwrap().0.shutdown_background();
    let gone = rt.block_on(until("the person is told", 20, || async {
        let j = job(&e).await;
        // The film may have finished first on a quick machine; then there is nothing to tell.
        (j["doing"] == "reconnecting" || j["stage"] == "done").then_some(j)
    }));
    println!("while Ollama was closed: {gone}");
    server = Some(serve(port, ollama(seen.clone(), |_| None)));
    rt.block_on(arabic(&e, &room));
    let most = seen.lines.lock().values().copied().max().unwrap();
    assert!(most <= 4, "only the interrupted lines are asked again, at most {most} times");
    let v = rt.block_on(go(&e, "ai.diagnose", json!({})));
    assert_eq!(
        (&v["state"], &v["installed"], &v["loaded"], &v["gpu"], &v["last_error"]),
        (&json!("ready"), &json!(true), &json!(true), &json!(60), &Value::Null),
        "{v}"
    );
    assert_eq!(v["cut"], 2, "{v}");
    let v = rt.block_on(go(&e, "ai.test", json!({})));
    assert!(v["text"].as_str().unwrap().contains("ترجمة") && v["device"] == "part", "{v}");
    server.take().unwrap().0.shutdown_background();
    let v = rt.block_on(go(&e, "ai.diagnose", json!({})));
    assert_eq!(v["state"], "off", "{v}");
    assert!(!v["error"].as_str().unwrap().contains("Firewall"), "{v}");
    rt.block_on(e.shutdown());
    drop(e);
    rt.shutdown_background();

    // 2. Out of memory is said at once, called by its name, and keeps what is done.
    let seen = Arc::new(Seen::default());
    let server = serve(port, ollama(seen.clone(), |n| (n == 4).then_some(Trouble::Memory).or((n == 6).then_some(Trouble::Hang))));
    let rt = run();
    let e = rt.block_on(person(&d.path().join("two"), "a"));
    let (room, id) = rt.block_on(async {
        go(&e, "settings.set", json!({"translator": "gemma4"})).await;
        let room = host(&e).await;
        go(&e, "share.add", json!({"room": room, "paths": [file]})).await;
        let j = until("the reason", 60, || async { Some(job(&e).await).filter(|j| j["stage"] == "failed") }).await;
        let why = j["error"].as_str().unwrap();
        assert!(why.contains("enough memory") && why.contains("60 of 130 lines are done") && !why.contains("Firewall"), "{why}");
        let id = j["media"].as_str().unwrap().to_string();
        go(&e, "subs.start", json!({"id": id})).await;
        until("it goes on from line 60 and then hangs", 30, || async { (seen.calls.load(SeqCst) == 6).then_some(()) }).await;
        (room, id)
    });
    // 3. The app is closed in the middle, and goes on by itself when it opens again.
    rt.shutdown_background();
    drop(e);
    let rt = run();
    rt.block_on(async {
        let e = person(&d.path().join("two"), "a").await;
        until("connected", 20, || async {
            e.dispatch("api", json!({"method": "media.list", "params": {"room": room}})).await.ok()
        })
        .await;
        arabic(&e, &room).await;
        assert_eq!(job(&e).await["media"], json!(id));
        until("finished", 10, || async { (e.store.kv("subs-unfinished").as_deref() == Some("[]")).then_some(()) }).await;
        e.shutdown().await;
    });
    let l = seen.lines.lock();
    for i in 0..60 {
        assert_eq!(l[&format!("This is what she said at number {i}.")], 1, "line {i} was asked once in all");
    }
    drop(server);

    // 4. The built-in translator keeps what it has done too.
    rt.block_on(async {
        let m = d.path().join("three/a/data/ai/models/madlad-3b");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join(".complete"), "").unwrap();
        let e = person(&d.path().join("three"), "a").await;
        go(&e, "settings.set", json!({"translator": "madlad"})).await;
        let room = host(&e).await;
        go(&e, "share.add", json!({"room": room, "paths": [file]})).await;
        let j = until("it dies", 60, || async { Some(job(&e).await).filter(|j| j["stage"] == "failed") }).await;
        go(&e, "subs.start", json!({"id": j["media"]})).await;
        arabic(&e, &room).await;
        // It died in the third group, eight lines in; only the other twelve were asked for twice.
        let asked = std::fs::read_to_string(d.path().join("died")).unwrap();
        assert_eq!(asked.split_whitespace().map(|n| n.parse::<usize>().unwrap()).sum::<usize>(), LINES + 12, "{asked}");
        e.shutdown().await;
    });
}
const FAKE_WORKER: &str = r#"#!/usr/bin/env python3
import json, os, sys
json.loads(sys.stdin.readline())
first = not os.path.exists("DIED")
say = lambda e, **k: print(json.dumps({"e": e, **k}), flush=True)
say("stage", device="cpu")
say("ready", device="cpu")
n = 0
for q in map(json.loads, sys.stdin):
    with open("DIED", "a") as f:
        f.write(f"{len(q['lines'])} ")
    for i in range(len(q["lines"])):
        if first and n == 48:
            sys.exit(1)
        n += 1
        say("line", i=i, text="ترجمة: " + "مرحبا " * (1 + i % 3))
    say("answered")
"#;
