//! Talks to Ollama on this computer, and only on this computer: subtitles never go to another address.
//! Answers are read as they are written, so a slow model and a stuck one can be told apart, and every
//! failure is named for what it is instead of being blamed on the network.
use anyhow::{Result, bail};
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Nothing listens at the address.
    Off,
    /// The connection was forbidden or never answered. The only case security software explains.
    Blocked,
    /// Connected, but no answer in time.
    Silent,
    /// The connection ended in the middle of an answer.
    Lost,
    /// The model's own process inside Ollama died.
    Crashed,
    Memory,
    /// The model took too long to load.
    Loading,
    Missing,
    /// Any other complaint from Ollama, in its own words.
    Refused,
}
#[derive(Clone, Debug)]
pub struct Fault {
    pub kind: Kind,
    pub text: String,
}
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::error::Error for Fault {}
impl Fault {
    fn new(kind: Kind, said: &str) -> Fault {
        let plain = match kind {
            Kind::Off if installed().is_none() && cfg!(windows) => {
                "Ollama isn't installed on this PC. Get it from ollama.com, then try again in Settings."
            }
            Kind::Off => "Ollama isn't running on this PC. Start it, then try again in Settings.",
            Kind::Blocked => {
                "This PC didn't allow the connection to Ollama. It never leaves your PC, so Windows Firewall normally ignores it. Check whether other security software blocks Ollama or Afterlight."
            }
            Kind::Silent => {
                "Ollama is running but stopped answering. Quit it from the icon near the clock, open it again, then try again."
            }
            Kind::Lost => "Ollama closed the connection before it finished. It may have been restarted or updated.",
            Kind::Crashed => "The model stopped unexpectedly inside Ollama. Restart Ollama, and update it if this happens again.",
            Kind::Memory => {
                "There wasn't enough memory for this model. Close games and other AI apps, or choose a smaller translator in Settings."
            }
            Kind::Loading => {
                "The model took too long to load. Close other programs and try again, or choose a smaller translator in Settings."
            }
            Kind::Missing => "Ollama doesn't have this model. Download it in Settings, under Subtitles.",
            Kind::Refused => "Ollama couldn't answer.",
        };
        let said: String = said.trim().chars().take(240).collect();
        Fault { kind, text: if said.is_empty() { plain.into() } else { format!("{plain} (Ollama said: {said})") } }
    }
    /// Worth trying again without the user doing anything.
    pub fn passing(&self) -> bool {
        matches!(self.kind, Kind::Off | Kind::Silent | Kind::Lost | Kind::Crashed)
    }
    /// Sorts Ollama's own message. Memory comes first, because running out also ends the model's process.
    fn said(status: u16, said: &str) -> Fault {
        let s = said.to_lowercase();
        let any = |l: &[&str]| l.iter().any(|x| s.contains(x));
        let kind = if any(&["out of memory", "more system memory", "unable to allocate", "failed to allocate", "vram"]) {
            Kind::Memory
        } else if any(&["timed out waiting"]) {
            Kind::Loading
        } else if status == 404 || (s.contains("model") && s.contains("not found")) {
            Kind::Missing
        } else if any(&["terminated", "exit status", "no longer running", "runner", "forcibly closed", "connection reset", "eof"])
        {
            Kind::Crashed
        } else {
            Kind::Refused
        };
        Fault::new(kind, said)
    }
    fn io(e: &reqwest::Error) -> Fault {
        let mut at: Option<&(dyn std::error::Error + 'static)> = Some(e);
        while let Some(x) = at {
            if let Some(io) = x.downcast_ref::<std::io::Error>()
                && io.kind() == std::io::ErrorKind::PermissionDenied
            {
                return Fault::new(Kind::Blocked, "");
            }
            at = x.source();
        }
        Fault::new(
            match (e.is_connect(), e.is_timeout()) {
                (true, true) => Kind::Blocked,
                (true, false) => Kind::Off,
                (false, true) => Kind::Silent,
                _ => Kind::Lost,
            },
            "",
        )
    }
}

/// How long to put up with silence. The first word is slow because the model may still have to load.
#[derive(Clone, Copy)]
pub struct Patience {
    pub first: Duration,
    pub gap: Duration,
    /// After this much silence, ask whether Ollama itself is still alive.
    pub ask: Duration,
}
impl Default for Patience {
    fn default() -> Self {
        // Ollama gives up on loading a model after five minutes and says why; let it speak first.
        Patience { first: Duration::from_secs(330), gap: Duration::from_secs(60), ask: Duration::from_secs(20) }
    }
}

#[allow(deprecated)] // the same ring provider as tls.rs
pub fn client() -> Result<reqwest::Client> {
    // The library stops the program without this, even though these requests use no encryption.
    let _ = rustls::crypto::ring::default_provider().install_default();
    // Windows retries a refused loopback connection for about two seconds, so a shorter limit would
    // make "not running" look like "blocked".
    Ok(reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_secs(5)).build()?)
}

/// Where Ollama may be. OLLAMA_HOST can move it to another port, but never sends us to another computer.
fn places() -> Vec<String> {
    if let Ok(x) = std::env::var("AFTERLIGHT_OLLAMA") {
        return vec![x];
    }
    let mut ports = vec![11434];
    if let Some(p) = std::env::var("OLLAMA_HOST").ok().and_then(|h| own_port(&h))
        && p != 11434
    {
        ports.insert(0, p);
    }
    ports.iter().flat_map(|p| [format!("http://127.0.0.1:{p}"), format!("http://[::1]:{p}")]).collect()
}
/// The port in an OLLAMA_HOST that means this computer.
fn own_port(h: &str) -> Option<u16> {
    let h = h.trim().trim_matches('"');
    let h = h.split_once("://").map_or(h, |x| x.1).split('/').next()?;
    let (host, port) = match h.rsplit_once(':') {
        Some((a, p)) if !a.contains(':') || a.ends_with(']') => (a, p.parse().ok()?),
        _ => (h, 11434),
    };
    let host = host.trim_matches(['[', ']']);
    (host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|i| i.is_loopback() || i.is_unspecified()))
    .then_some(port)
}

/// Finds a running Ollama, over IPv4 or IPv6. Returns its address and version.
pub async fn find() -> Result<(String, String), Fault> {
    let c = client().map_err(|e| Fault::new(Kind::Refused, &e.to_string()))?;
    let mut all: FuturesUnordered<_> = places()
        .into_iter()
        .map(|p| {
            let c = c.clone();
            async move {
                let ask = || c.get(format!("{p}/api/tags")).timeout(Duration::from_secs(10)).send();
                let r = match ask().await.map_err(|e| Fault::io(&e)) {
                    // Cut off on so small a question means it was just closing or opening. Look once more.
                    Err(f) if f.kind == Kind::Lost => {
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        ask().await.map_err(|e| Fault::io(&e))
                    }
                    r => r,
                }?;
                let ok = r.status().is_success();
                let v: Value = r.json().await.unwrap_or_default();
                if !ok || !v["models"].is_array() {
                    return Err(Fault {
                        kind: Kind::Refused,
                        text: "Another program is using Ollama's port, 11434. Close it, then start Ollama.".into(),
                    });
                }
                let v: Value = match c.get(format!("{p}/api/version")).timeout(Duration::from_secs(5)).send().await {
                    Ok(r) => r.json().await.unwrap_or_default(),
                    Err(_) => Value::Null,
                };
                Ok((p, v["version"].as_str().unwrap_or("").to_string()))
            }
        })
        .collect();
    let mut worst: Option<Fault> = None;
    while let Some(r) = all.next().await {
        match r {
            Ok(x) => return Ok(x),
            // "Nothing there" on one address says less than any other answer on another.
            Err(f) if worst.as_ref().is_none_or(|w| w.kind == Kind::Off) => worst = Some(f),
            Err(_) => {}
        }
    }
    Err(worst.unwrap_or_else(|| Fault::new(Kind::Off, "")))
}

/// Ollama's own program, if it is installed the usual way.
fn installed() -> Option<PathBuf> {
    if !cfg!(windows) || std::env::var("AFTERLIGHT_OLLAMA").is_ok() {
        return None;
    }
    let own = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs/Ollama"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    own.into_iter().chain(std::env::split_paths(&path)).map(|d| d.join("ollama.exe")).find(|p| p.is_file())
}

/// Finds Ollama, opening it first if it is installed but closed. Never stops or restarts a running one.
pub async fn ensure() -> Result<(String, String), Fault> {
    let f = match find().await {
        Err(f) if f.kind == Kind::Off => f,
        r => return r,
    };
    let Some(exe) = installed() else { return Err(f) };
    tracing::info!("Ollama is closed; opening it");
    // Ollama's command line opens its background app by itself, with the settings the user gave it.
    let mut c = tokio::process::Command::new(exe);
    c.arg("list").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    c.kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let _ = tokio::time::timeout(Duration::from_secs(25), c.status()).await;
    find().await
}

/// The names of the models Ollama has.
pub async fn tags(base: &str) -> Result<Vec<String>> {
    let v: Value = client()?.get(format!("{base}/api/tags")).timeout(Duration::from_secs(10)).send().await?.json().await?;
    Ok(v["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str().map(String::from)).collect())
}

/// How much of a loaded model is in memory, and how much of that on the graphics card.
pub async fn loaded(base: &str, model: &str) -> Option<(u64, u64)> {
    let r = client().ok()?.get(format!("{base}/api/ps")).timeout(Duration::from_secs(5)).send().await.ok()?;
    let v: Value = r.json().await.ok()?;
    let m = v["models"].as_array()?.iter().find(|m| m["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(model)))?;
    Some((m["size"].as_u64()?, m["size_vram"].as_u64().unwrap_or(0)))
}

/// Frees the graphics card at once instead of after Ollama's few minutes.
pub async fn unload(base: &str, model: &str) {
    if let Ok(c) = client() {
        let ask = c.post(format!("{base}/api/generate")).json(&json!({"model": model, "keep_alive": 0}));
        let _ = ask.timeout(Duration::from_secs(30)).send().await;
    }
}

/// An answer, and why it was cut short if the model didn't end it by itself.
#[derive(Debug)]
pub struct Answer {
    pub text: String,
    pub cut: Option<&'static str>,
}
/// Whether the text has ended in the same few characters over and over: a model that will not stop.
fn stuck(s: &str) -> bool {
    const SPAN: usize = 240;
    let mut tail: Vec<char> = s.chars().rev().take(SPAN).collect();
    tail.reverse();
    tail.len() == SPAN && (1..=60).any(|p| tail[p..] == tail[..SPAN - p])
}

/// One request, read as it is written. `alive` runs a few times a second; its error stops the request, and
/// closing the connection makes Ollama stop working on it too.
pub async fn chat(
    http: &reqwest::Client,
    base: &str,
    mut body: Value,
    limit: Patience,
    alive: &(dyn Fn() -> Result<()> + Send + Sync),
) -> Result<Answer> {
    body["stream"] = json!(true);
    let tick = Duration::from_millis(300);
    let (mut heard, mut asked, mut deaf) = (Instant::now(), Instant::now(), 0);
    let send = http.post(format!("{base}/api/chat")).json(&body).send();
    tokio::pin!(send);
    let mut r = loop {
        match tokio::time::timeout(tick, &mut send).await {
            Ok(r) => break r.map_err(|e| Fault::io(&e))?,
            Err(_) => alive()?,
        }
        if heard.elapsed() > limit.first {
            bail!(Fault::new(Kind::Silent, ""));
        }
        if asked.elapsed() > limit.ask {
            // Loading is quiet, but Ollama still answers other questions meanwhile.
            let ping = http.get(format!("{base}/api/version")).timeout(limit.ask.min(Duration::from_secs(5))).send().await;
            deaf = if ping.is_ok() { 0 } else { deaf + 1 };
            if deaf >= 3 {
                bail!(Fault::new(Kind::Silent, ""));
            }
            asked = Instant::now();
        }
    };
    if !r.status().is_success() {
        let status = r.status().as_u16();
        let v: Value = r.json().await.unwrap_or_default();
        bail!(Fault::said(status, v["error"].as_str().unwrap_or("request failed")));
    }
    heard = Instant::now();
    let (mut buf, mut out) = (Vec::new(), String::new());
    loop {
        // Dropping this future between tries loses nothing: data stays in the connection until it is taken.
        let part = match tokio::time::timeout(tick, r.chunk()).await {
            Ok(p) => p.map_err(|e| Fault::io(&e))?,
            Err(_) => {
                alive()?;
                let limit = if out.is_empty() { limit.first } else { limit.gap };
                if heard.elapsed() > limit {
                    bail!(Fault::new(Kind::Silent, ""));
                }
                continue;
            }
        };
        alive()?;
        heard = Instant::now();
        let end = part.is_none();
        buf.extend_from_slice(&part.unwrap_or_default());
        if end {
            buf.push(b'\n');
        }
        while let Some(n) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=n).collect();
            let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
            if let Some(e) = v["error"].as_str() {
                bail!(Fault::said(500, e));
            }
            out.push_str(v["message"]["content"].as_str().unwrap_or(""));
            if v["done"] == true {
                return Ok(Answer { text: out, cut: (v["done_reason"] == "length").then_some("too long") });
            }
        }
        // Seen with Gemma 4 on a real PC: an answer that goes on until the model's whole memory of the
        // conversation is full, a minute or more later. What came before is still good.
        if stuck(&out) {
            return Ok(Answer { text: out, cut: Some("repeating") });
        }
        if end {
            bail!(Fault::new(Kind::Lost, ""));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn stays_on_this_computer() {
        for (h, p) in [
            ("0.0.0.0", Some(11434)),
            ("127.0.0.1:5000", Some(5000)),
            ("http://localhost:5001/", Some(5001)),
            ("[::1]:5002", Some(5002)),
            ("::1", Some(11434)),
            (":5003", Some(5003)),
            ("192.168.1.20:11434", None),
            ("100.90.1.2", None),
            ("https://ai.example.com", None),
        ] {
            assert_eq!(own_port(h), p, "{h}");
        }
    }

    #[test]
    fn names_the_real_cause() {
        for (said, kind) in [
            ("model requires more system memory (9.1 GiB) than is available (4.0 GiB)", Kind::Memory),
            ("llama runner process has terminated: cudaMalloc failed: out of memory", Kind::Memory),
            ("llama runner process has terminated: exit status 0xc0000409", Kind::Crashed),
            ("timed out waiting for llama runner to start - progress 0.42", Kind::Loading),
            ("model 'gemma4:12b' not found", Kind::Missing),
            ("invalid format", Kind::Refused),
        ] {
            let f = Fault::said(500, said);
            assert_eq!(f.kind, kind, "{said}");
            assert!(f.text.contains(said) && !f.text.contains("Firewall"));
        }
    }

    /// Answers every connection with the same bytes, then keeps it open or closes it.
    async fn server(bytes: String, hold: bool) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let b = bytes.clone();
                tokio::spawn(async move {
                    let _ = s.read(&mut [0; 8192]).await;
                    let _ = s.write_all(b.as_bytes()).await;
                    if hold {
                        std::future::pending::<()>().await;
                    }
                });
            }
        });
        a
    }
    async fn ask(base: &str) -> Result<String> {
        let ms = Duration::from_millis;
        // Windows itself tries a closed port for two seconds before it says so.
        let limit = Patience { first: ms(if cfg!(windows) { 4000 } else { 1500 }), gap: ms(700), ask: ms(10_000) };
        let http = client().unwrap();
        let one = chat(&http, base, json!({}), limit, &|| Ok(()));
        let r = tokio::time::timeout(Duration::from_secs(10), one).await.expect("a silent Ollama froze the translation");
        r.map(|a| a.text)
    }
    fn kind(r: Result<String>) -> Kind {
        r.unwrap_err().downcast_ref::<Fault>().unwrap().kind
    }
    const OK: &str = "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n";
    fn word(t: &str, done: bool) -> String {
        format!("{}\n", json!({"message": {"content": t}, "done": done}))
    }

    #[tokio::test]
    async fn silence_ends_with_a_reason() {
        assert_eq!(kind(ask(&server(String::new(), true).await).await), Kind::Silent);
        assert_eq!(kind(ask(&server(format!("{OK}{}", word("half", false)), true).await).await), Kind::Silent);
        assert_eq!(kind(ask(&server(format!("{OK}{}", word("half", false)), false).await).await), Kind::Lost);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gone = format!("http://{}", l.local_addr().unwrap());
        drop(l);
        assert_eq!(kind(ask(&gone).await), Kind::Off);
    }

    #[tokio::test]
    async fn reads_an_answer_and_cuts_an_endless_one() {
        assert_eq!(ask(&server(format!("{OK}{}{}", word("مر", false), word("حبا", true)), false).await).await.unwrap(), "مرحبا");
        let blanks = word("\n\n\n\n\n\n\n\n", false).repeat(40);
        let got = ask(&server(format!("{OK}{}{blanks}", word("{\"lines\":[", false)), true).await).await.unwrap();
        assert_eq!(got.trim_end(), "{\"lines\":[");
    }

    #[test]
    fn ordinary_lines_are_not_mistaken_for_a_loop() {
        let lines: Vec<Value> =
            (0..20).map(|i| json!({"id": i, "text": if i % 2 == 0 { "لا، لا، لا!" } else { "ها ها ها ها ها" }})).collect();
        let whole = json!({"lines": lines}).to_string();
        assert!((0..whole.len()).filter(|n| whole.is_char_boundary(*n)).all(|n| !stuck(&whole[..n])));
        assert!(stuck(&format!("{whole}{}", "\n\t ".repeat(100))) && stuck(&"مرحبا ".repeat(50)));
    }

    #[tokio::test]
    async fn cancelling_does_not_wait_for_the_model() {
        let base = server(String::new(), true).await;
        let t = Instant::now();
        let r = chat(&client().unwrap(), &base, json!({}), Patience::default(), &|| bail!("Cancelled.")).await;
        assert_eq!(r.unwrap_err().to_string(), "Cancelled.");
        assert!(t.elapsed() < Duration::from_secs(2));
    }
}
