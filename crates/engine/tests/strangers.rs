//! What someone without an account can and can't do to a host that is reachable from the internet.
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Door(reqwest::Client, String);
impl Door {
    async fn ask(&self, method: &str, body: String) -> (u16, String) {
        // The host may answer, or hang up, before a big question was sent in full: that is 0.
        match self.0.post(format!("{}/api/{method}", self.1)).body(body).send().await {
            Ok(r) => (r.status().as_u16(), r.text().await.unwrap_or_default()),
            Err(_) => (0, String::new()),
        }
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn strangers_get_little() {
    let h = afterlight_server::start(None, "127.0.0.1:0".parse().unwrap()).await.unwrap();
    let new = reqwest::header::HeaderMap::from_iter([(
        afterlight_server::WIRE_HEADER.parse().unwrap(),
        reqwest::header::HeaderValue::from(afterlight_protocol::WIRE),
    )]);
    let any = || reqwest::Client::builder().use_preconfigured_tls(afterlight_engine::tls::config(&h.fingerprint));
    let web = any().default_headers(new).build().unwrap();
    let d = Door(web.clone(), format!("https://{}", h.addr));
    let owner =
        json!({"username": "layla", "display_name": "Layla", "password": "moonlight-88", "code": h.setup_code}).to_string();
    let (s, r) = d.ask("register", owner).await;
    assert_eq!(s, 200, "{r}");
    let token = serde_json::from_str::<Value>(&r).unwrap()["token"].as_str().unwrap().to_string();
    // A server on its own does nothing for its owner before the second step is on.
    let own = |m: &'static str, b: Value| {
        let q = web.post(format!("https://{}/api/{m}", h.addr)).bearer_auth(&token).json(&b);
        async move {
            let r = q.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap())
        }
    };
    assert_eq!(own("room.list", json!({})).await.0, 403);
    let (_, two) = own("two.begin", json!({"password": "moonlight-88"})).await;
    let bits = two["key"].as_str().unwrap().bytes().map(|c| if c >= b'A' { c - b'A' } else { c - b'2' + 26 });
    let (mut key, mut held, mut n) = (vec![], 0u32, 0);
    for b in bits {
        (held, n) = (held << 5 | b as u32, n + 5);
        if n >= 8 {
            n -= 8;
            key.push((held >> n) as u8);
        }
    }
    let code = afterlight_server::auth::totp_now(&key, afterlight_protocol::now_ms() / 1000);
    assert_eq!(own("two.confirm", json!({"code": code})).await.0, 200);

    // An app from before today's protections gets one sentence and nothing else, even with a good session.
    let old = any().build().unwrap();
    for (path, m) in [
        ("api/ping", "POST"),
        ("api/login", "POST"),
        ("api/room.list", "POST"),
        ("speed", "GET"),
        ("relay/a/b", "GET"),
        ("ws", "GET"),
    ] {
        for wire in [None, Some("1"), Some("0"), Some("two")] {
            let mut q = old.request(m.parse().unwrap(), format!("https://{}/{path}", h.addr)).bearer_auth(&token).body("{}");
            if let Some(w) = wire {
                q = q.header(afterlight_server::WIRE_HEADER, w);
            }
            let r = q.send().await.unwrap();
            assert_eq!(r.status().as_u16(), 426, "{path} {wire:?}");
            let said: Value = r.json().await.unwrap();
            assert!(said["error"].as_str().unwrap().contains("newer version"));
        }
    }

    // Nothing without signing in, and nothing big is even read.
    let big = format!("\"{}\"", "x".repeat(7_000_000));
    assert_eq!(d.ask("room.list", "{}".into()).await.0, 401);
    assert!(matches!(d.ask("room.list", big.clone()).await.0, 0 | 401));
    assert!(matches!(d.ask("login", big).await.0, 0 | 400));
    assert_eq!(d.ask("login", "not json".into()).await.0, 400);
    for (path, m) in [("speed", "GET"), ("relay/a/b", "GET"), ("relay-up/a", "POST"), ("ws", "GET")] {
        let r = web.request(m.parse().unwrap(), format!("https://{}/{path}", h.addr)).send().await.unwrap();
        assert!(matches!(r.status().as_u16(), 400 | 401 | 426), "{path}: {}", r.status());
    }
    // A wrong invitation is turned away before the slow work of protecting a password.
    let guess =
        |i: usize| json!({"username": format!("guest{i}"), "display_name": "G", "password": "long enough", "code": "AAAA-AAAA"});
    let t = Instant::now();
    for i in 0..10 {
        assert_eq!(d.ask("register", guess(i).to_string()).await.0, 403);
    }
    assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed());
    // Trying many names from one place ends, and the owner, already signed in, never notices.
    let mut turned = 0;
    let mut l = futures_util::stream::FuturesUnordered::new();
    for i in 0..90 {
        l.push(d.ask("login", json!({"username": format!("someone{i}"), "password": "wrong password"}).to_string()));
    }
    let slowest = async {
        let mut worst = Duration::ZERO;
        for _ in 0..10 {
            let t = Instant::now();
            let r = web.post(format!("https://{}/api/room.list", h.addr)).bearer_auth(&token).body("{}").send().await.unwrap();
            assert_eq!(r.status().as_u16(), 200);
            worst = worst.max(t.elapsed());
        }
        worst
    };
    let (worst, ()) = tokio::join!(slowest, async {
        while let Some((s, _)) = futures_util::StreamExt::next(&mut l).await {
            assert!(s == 401 || s == 429, "{s}");
            turned += (s == 429) as u32;
        }
    });
    assert!(turned >= 30, "{turned} turned away");
    assert!(worst < Duration::from_secs(3), "{worst:?}");
}
