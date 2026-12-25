#![allow(dead_code, unused_imports)]
//! What the whole-system tests share.
pub use afterlight_engine::{Dirs, Engine};
pub use afterlight_protocol::*;
pub use serde_json::{Value, json};
pub use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering::SeqCst},
    time::{Duration, Instant},
};
pub use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn res() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services").canonicalize().unwrap()
}
pub async fn person(root: &Path, name: &str) -> Arc<Engine> {
    let d = root.join(name);
    std::fs::create_dir_all(d.join("data")).unwrap();
    // Every engine shares this machine, so each needs its own ports.
    // Below those the system hands out by itself, which something else could take a moment later.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let port = || {
        loop {
            let p = 15_000 + ((std::process::id() * 20 + NEXT.fetch_add(1, SeqCst)) % 15_000) as u16;
            if std::net::TcpListener::bind(("127.0.0.1", p)).is_ok() {
                return p;
            }
        }
    };
    if !d.join("data/local.db").exists() {
        let s = afterlight_engine::store::Store::open(&d.join("data")).unwrap();
        s.save_settings(&afterlight_engine::store::Settings { host_port: port(), peer_port: port(), ..Default::default() })
            .unwrap();
    }
    Engine::start(
        Dirs {
            data: d.join("data"),
            cache: d.join("cache"),
            downloads: d.join("downloads"),
            pictures: d.join("shots"),
            resources: res(),
        },
        vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
    )
    .await
    .unwrap()
}
pub async fn go(e: &Arc<Engine>, m: &str, v: Value) -> Value {
    e.dispatch(m, v.clone()).await.unwrap_or_else(|x| panic!("{m} {v}: {x:#}"))
}
pub async fn api(e: &Arc<Engine>, m: &str, v: Value) -> Value {
    go(e, "api", json!({"method": m, "params": v})).await
}
pub async fn until<F: Future<Output = Option<T>>, T>(what: &str, secs: u64, mut f: impl FnMut() -> F) -> T {
    let t = Instant::now();
    loop {
        if let Some(x) = f().await {
            return x;
        }
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}
/// The FFmpeg that comes with the Windows app can't write H.264 by itself, and no test here is about the format.
fn h264_or_like_it() -> &'static [&'static str] {
    if cfg!(windows) {
        return &["-c:v", "mpeg2video"];
    }
    &["-c:v", "libx264", "-preset", "ultrafast", "-x264-params", "nal-hrd=cbr"]
}
/// 60 s test pattern with two audio languages and an English subtitle track. Fully synthetic.
pub fn video(dir: &Path) -> PathBuf {
    let (srt, out) = (dir.join("in.srt"), dir.join("Night.Harbor.S01E02.1080p.mkv"));
    let subs: String = (0..14)
        .map(|i| {
            format!(
                "{}\n00:00:{:02},000 --> 00:00:{:02},500\nThis is what you said, and it is line {i}.\n\n",
                i + 1,
                i * 4 + 1,
                i * 4 + 3
            )
        })
        .collect();
    std::fs::write(&srt, subs).unwrap();
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=24:d=60",
            "-f",
            "lavfi",
            "-i",
            "sine=f=300:d=60",
            "-f",
            "lavfi",
            "-i",
            "sine=f=500:d=60",
            "-i",
        ])
        .arg(&srt)
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s"])
        .args(h264_or_like_it())
        .args([
            "-b:v",
            "3M",
            "-minrate",
            "3M",
            "-maxrate",
            "3M",
            "-bufsize",
            "3M",
            "-c:a",
            "aac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=eng",
            "-metadata:s:s:0",
            "language=eng",
        ])
        .arg(&out)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    out
}
pub async fn host(e: &Arc<Engine>) -> String {
    go(e, "conn.host", json!({"username": "layla", "display_name": "Layla", "password": "a good password"})).await;
    until("host link", 10, || async { e.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
    api(e, "room.create", json!({"name": "Friday", "ask": false})).await["id"].as_str().unwrap().into()
}
pub async fn join(e: &Arc<Engine>, link: &str, name: &str) {
    assert_eq!(go(e, "conn.join", json!({"link": link})).await["needs"], "account");
    go(e, "conn.join", json!({"link": link, "username": name, "display_name": name, "password": "a good password"})).await;
    until("friend link", 10, || async { e.link().ok().filter(|l| l.up.load(SeqCst)) }).await;
}
pub async fn shared(e: &Arc<Engine>, room: &str) -> Media {
    until("media", 40, || async {
        let l: Vec<Media> = serde_json::from_value(api(e, "media.list", json!({"room": room})).await).unwrap();
        l.into_iter().next()
    })
    .await
}
pub fn pos(e: &Arc<Engine>) -> Option<f64> {
    let raw = e.play.player.lock().as_ref()?.num("time-pos")?;
    Some(raw - e.play.s.lock().shift)
}
pub fn paused(e: &Arc<Engine>) -> Option<bool> {
    Some(e.play.player.lock().as_ref()?.flag("pause"))
}
/// Spread between people, sampled as close to simultaneously as one process allows.
pub fn spread(v: &[&Arc<Engine>]) -> f64 {
    let t = Instant::now();
    let p: Vec<f64> = v
        .iter()
        .map(|e| {
            let p = pos(e).unwrap_or(f64::NAN);
            p - t.elapsed().as_secs_f64()
        })
        .collect();
    p.iter().cloned().fold(f64::MIN, f64::max) - p.iter().cloned().fold(f64::MAX, f64::min)
}
/// TCP proxy that adds one-way delay with jitter, and now and then the pause that a lost packet causes, for simulating a distant friend.
pub async fn slow_path(to: String, ms: u64) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((c, _)) = l.accept().await {
            let to = to.clone();
            tokio::spawn(async move {
                let s = tokio::net::TcpStream::connect(to).await.unwrap();
                let ((cr, cw), (sr, sw)) = (c.into_split(), s.into_split());
                let pump = |mut r: tokio::net::tcp::OwnedReadHalf, mut w: tokio::net::tcp::OwnedWriteHalf| async move {
                    let (tx, mut rx) = tokio::sync::mpsc::channel::<(tokio::time::Instant, Vec<u8>)>(1024);
                    tokio::spawn(async move {
                        while let Some((t, b)) = rx.recv().await {
                            tokio::time::sleep_until(t).await;
                            if w.write_all(&b).await.is_err() {
                                break;
                            }
                        }
                    });
                    let (mut b, mut n) = (vec![0u8; 32768], 0u64);
                    while let Ok(k) = r.read(&mut b).await {
                        if k == 0 {
                            break;
                        }
                        n += 1;
                        // What follows a lost packet waits until it was sent again.
                        let lost = if n.is_multiple_of(60) { 250 } else { 0 };
                        if tx
                            .send((tokio::time::Instant::now() + Duration::from_millis(ms + n * 7 % 23 + lost), b[..k].to_vec()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                };
                tokio::join!(pump(cr, sw), pump(sr, cw));
            });
        }
    });
    a
}

/// Rooms ask before anyone keeps a copy. Tests about something else turn that off.
pub async fn rules(e: &Arc<Engine>, room: &str, change: Value) {
    let r = api(e, "room.get", json!({"room": room})).await;
    let mut v = r.clone();
    v["room"] = json!(room);
    for (k, x) in change.as_object().unwrap() {
        v["rules"][k] = x.clone();
    }
    api(e, "room.update", v).await;
}
/// Chooses a way to watch as soon as there is something to choose for.
pub async fn choose(e: &Arc<Engine>, how: &str) {
    until("a film to choose for", 10, || async {
        let w = go(e, "watch.state", json!({})).await;
        (w["stage"] == "choosing").then_some(())
    })
    .await;
    go(e, "watch.how", json!({"how": how})).await;
}

/// A made-up soundtrack that never repeats, so places in it can be told apart.
pub fn tune(seed: u64, secs: usize, at: &Path) {
    let rate = 16000usize;
    let (mut x, mut pcm, mut ph) = (seed | 1, Vec::<i16>::new(), [0f64; 5]);
    while pcm.len() < secs * rate {
        let v: Vec<(f64, f64)> = (0..5)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (300.0 + (x % 2200) as f64, (x >> 20) as f64 % 1000.0 / 1000.0)
            })
            .collect();
        for _ in 0..(1800 + x as usize % 4000) {
            let mut s = 0.0;
            for (k, (f, a)) in v.iter().enumerate() {
                ph[k] += std::f64::consts::TAU * f / rate as f64;
                s += ph[k].sin() * a;
            }
            pcm.push((s * 4000.0) as i16);
        }
    }
    pcm.truncate(secs * rate);
    let n = pcm.len() as u32 * 2;
    let mut w = b"RIFF".to_vec();
    w.extend((36 + n).to_le_bytes());
    w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    w.extend((rate as u32).to_le_bytes());
    w.extend((rate as u32 * 2).to_le_bytes());
    w.extend(b"\x02\0\x10\0data");
    w.extend(n.to_le_bytes());
    pcm.iter().for_each(|x| w.extend(x.to_le_bytes()));
    std::fs::write(at, w).unwrap();
}
pub fn ffmpeg(a: &[&str]) {
    let o = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(a).output().unwrap();
    assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
}
/// A film at a constant data rate with that kind of soundtrack.
pub fn film(dir: &Path, name: &str, seed: u64, secs: usize, mbit: u32) -> PathBuf {
    let (wav, out) = (dir.join(format!("{name}.wav")), dir.join(name));
    tune(seed, secs, &wav);
    let (rate, src) = (format!("{mbit}M"), format!("testsrc2=s=640x360:r=24:d={secs}"));
    let from = ["-f", "lavfi", "-i", &src, "-i", wav.to_str().unwrap()];
    let rest = [
        "-g",
        "48",
        "-b:v",
        &rate,
        "-minrate",
        &rate,
        "-maxrate",
        &rate,
        "-bufsize",
        &rate,
        "-c:a",
        "aac",
        out.to_str().unwrap(),
    ];
    ffmpeg(&[&from[..], h264_or_like_it(), &rest[..]].concat());
    out
}
pub async fn state(e: &Arc<Engine>) -> Value {
    go(e, "watch.state", json!({})).await
}
pub async fn room_now(e: &Arc<Engine>, room: &str) -> Room {
    serde_json::from_value(api(e, "room.get", json!({"room": room})).await).unwrap()
}

/// Turns on two-step sign-in as a person would, with their phone's code. Returns the recovery codes.
pub async fn two_steps(e: &Arc<Engine>, password: &str) -> Value {
    let key = api(e, "two.begin", json!({"password": password})).await["key"].as_str().unwrap().replace(' ', "");
    let (mut secret, mut hold, mut bits) = (vec![], 0u32, 0);
    for c in key.bytes() {
        hold = hold << 5 | "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".bytes().position(|x| x == c).unwrap() as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            secret.push((hold >> bits) as u8);
            hold &= (1 << bits) - 1;
        }
    }
    let code = afterlight_server::auth::totp_now(&secret, now_ms() / 1000);
    api(e, "two.confirm", json!({"code": code})).await["codes"].clone()
}
