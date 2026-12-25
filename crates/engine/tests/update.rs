//! New versions: which are offered, and that nothing unsigned, altered, old or cut short is ever installed.
mod common;
use afterlight_engine::update::Kind;
use axum::{Json, Router, extract::Path as P, routing::get};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use common::*;
use parking_lot::Mutex;
use std::collections::HashMap;

type Files = Arc<Mutex<HashMap<String, Vec<u8>>>>;
const NEW: &str = "Afterlight-Cinema-9.1.0-setup.exe";

fn sign(k: &minisign::KeyPair, body: &[u8], name: &str) -> Vec<u8> {
    let note = format!("timestamp:1\tfile:{name}");
    let s = minisign::sign(None, &k.sk, body, Some(&note), None).unwrap().into_string();
    BASE64_STANDARD.encode(s).into()
}
fn release(tag: &str, pre: bool, size: usize) -> Value {
    let name = format!("Afterlight-Cinema-{}-setup.exe", &tag[1..]);
    json!({"tag_name": tag, "prerelease": pre, "draft": false, "body": "## What is new", "published_at": "2027-01-01T00:00:00Z",
        "assets": [{"name": name, "size": size}, {"name": format!("{name}.sig"), "size": 300}]})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_what_the_owner_signed_is_installed() {
    let d = tempfile::tempdir().unwrap();
    let (files, list): (Files, Arc<Mutex<Value>>) = (Default::default(), Arc::new(Mutex::new(json!([]))));
    let (f, l) = (files.clone(), list.clone());
    let app = Router::new().route("/list", get(move || async move { Json(l.lock().clone()) })).route(
        "/files/{tag}/{name}",
        get(move |P((_, name)): P<(String, String)>| async move {
            f.lock().get(&name).cloned().ok_or(axum::http::StatusCode::NOT_FOUND)
        }),
    );
    let s = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", s.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(s, app).await });

    let owner = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let thief = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let ran: Arc<Mutex<Vec<(PathBuf, bool)>>> = Default::default();
    let begin = |e: &Arc<Engine>| {
        *e.updates.list.lock() = format!("{base}/list");
        *e.updates.files.lock() = format!("{base}/files");
        *e.updates.key.lock() = Some(BASE64_STANDARD.encode(owner.pk.to_box().unwrap().into_string()));
        let r = ran.clone();
        e.updates_begin(
            Kind::Setup,
            Box::new(move |p, _, again| {
                assert!(p.exists());
                r.lock().push((p.into(), again));
                Ok(())
            }),
        );
    };
    let e = person(d.path(), "a").await;
    begin(&e);
    assert!(go(&e, "update.check", json!({})).await["found"].is_null(), "nothing published yet");

    let body: Vec<u8> = (0..700_000u32).map(|i| (i * 7) as u8).collect();
    *list.lock() = json!([release("v9.1.0", false, body.len()), release("v0.1.0", false, 5)]);
    let v = go(&e, "update.check", json!({})).await;
    assert_eq!((v["found"]["version"].as_str(), v["by_hand"].is_null()), (Some("9.1.0"), true), "{v}");
    assert!(e.dispatch("update.install", json!({})).await.is_err(), "nothing downloaded");

    // Everything that must be refused, each with its file thrown away.
    let mut bent = body.clone();
    bent[1000] ^= 1;
    let old = "Afterlight-Cinema-0.1.0-setup.exe";
    for (what, file, sig) in [
        ("another key", body.clone(), sign(&thief, &body, NEW)),
        ("altered", bent, sign(&owner, &body, NEW)),
        ("an old installer under a new name", body.clone(), sign(&owner, &body, old)),
        ("cut short", body[..500_000].to_vec(), sign(&owner, &body, NEW)),
        ("longer than announced", [&body[..], b"x"].concat(), sign(&owner, &body, NEW)),
        ("no signature worth the name", body.clone(), b"hello".to_vec()),
    ] {
        files.lock().insert(NEW.into(), file);
        files.lock().insert(format!("{NEW}.sig"), sig);
        let r = e.dispatch("update.fetch", json!({})).await;
        assert!(r.is_err(), "{what}");
        let v = go(&e, "update.state", json!({})).await;
        assert!(v["stage"] == "idle" && v["error"].is_string(), "{what}: {v}");
        assert!(!d.path().join("a/cache/update").join(NEW).exists(), "{what}");
        assert!(e.dispatch("update.install", json!({})).await.is_err(), "{what}");
    }

    files.lock().insert(NEW.into(), body.clone());
    files.lock().insert(format!("{NEW}.sig"), sign(&owner, &body, NEW));
    assert_eq!(go(&e, "update.fetch", json!({})).await["stage"], "ready");
    assert!(ran.lock().is_empty(), "downloading installs nothing");
    // Never under a film.
    go(&e, "host.set", json!({"on": true})).await;
    let room = host(&e).await;
    let film = film(d.path(), "Night Harbor (2024).mkv", 1, 20, 1);
    go(&e, "share.add", json!({"room": room, "paths": [film]})).await;
    let m = shared(&e, &room).await;
    go(&e, "watch.open", json!({"room": room})).await;
    go(&e, "play", json!({"action": "load", "args": {"media": m.id}})).await;
    until("the film", 20, || async { e.play.s.lock().media.is_some().then_some(()) }).await;
    let no = e.dispatch("update.install", json!({"anyway": true})).await.unwrap_err().to_string();
    assert!(no.contains("film"), "{no}");
    // News about the room was still on its way: closed is closed.
    go(&e, "watch.open", json!({"room": room})).await;
    let again = e.watch_again(&room);
    let shut = async {
        tokio::task::yield_now().await;
        go(&e, "watch.close", json!({})).await;
    };
    tokio::join!(biased; again, shut).0.unwrap();
    assert!(e.play.s.lock().room.is_none(), "it opened again by itself");
    // A file changed after it was checked is noticed.
    let kept = d.path().join("a/cache/update").join(NEW);
    std::fs::write(&kept, b"something else").unwrap();
    assert!(e.dispatch("update.install", json!({})).await.is_err() && !kept.exists());
    go(&e, "update.fetch", json!({})).await;
    go(&e, "update.install", json!({})).await;
    e.shutdown().await;
    assert!(!e.update_on_close());
    assert_eq!(*ran.lock(), [(kept.clone(), true)]);
    drop(e);

    // The next start: still the old version, so it says the update didn't arrive. Then one that did.
    let e = person(d.path(), "a").await;
    begin(&e);
    assert_eq!(go(&e, "update.state", json!({})).await["news"], json!({"version": "9.1.0", "ok": false}));
    assert!(!e.update_on_close(), "nothing was asked for");
    go(&e, "update.check", json!({})).await;
    go(&e, "update.fetch", json!({})).await;
    go(&e, "update.on_close", json!({"on": true})).await;
    assert!(!e.update_on_close());
    assert_eq!(ran.lock().last().unwrap(), &(kept, false));
    e.shutdown().await;
    drop(e);
    let e = person(d.path(), "a").await;
    *e.updates.now.lock() = "9.1.0".parse().unwrap();
    begin(&e);
    let v = go(&e, "update.check", json!({})).await;
    assert!(v["news"] == json!({"version": "9.1.0", "ok": true}) && v["found"].is_null(), "{v}");

    // Without the owner's key in the build, a new version is only announced.
    *e.updates.now.lock() = "9.0.0".parse().unwrap();
    *e.updates.key.lock() = None;
    let v = go(&e, "update.check", json!({})).await;
    assert_eq!((v["found"]["version"].as_str(), v["by_hand"].as_str()), (Some("9.1.0"), Some("unsigned")));
    assert!(e.dispatch("update.fetch", json!({})).await.is_err());
    e.shutdown().await;
}

/// The shell calls these while it opens its window, on a thread that knows nothing of the engine's runtime.
#[test]
fn the_app_starts_on_an_ordinary_thread() {
    let d = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let e = rt.block_on(person(d.path(), "a"));
    e.clicked(["afterlight://nonsense"]);
    e.updates_begin(afterlight_engine::update::Kind::Setup, Box::new(|_, _, _| Ok(())));
    rt.block_on(e.shutdown());
}
