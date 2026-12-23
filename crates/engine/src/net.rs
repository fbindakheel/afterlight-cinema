//! Connection to one coordination host: JSON calls over HTTPS plus an event WebSocket that
//! reconnects by itself and keeps the clock estimate fresh.
use crate::{Engine, store::Host, tls};
use afterlight_protocol::*;
use afterlight_sync::ClockEstimator;
use anyhow::{Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt, future::select_ok};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    Connector,
    tungstenite::{Message as M, client::IntoClientRequest},
};

pub struct Link {
    pub host: Mutex<Host>,
    pub token: String,
    pub http: reqwest::Client,
    pub clock: Mutex<ClockEstimator>,
    pub up: AtomicBool,
    addr: Mutex<String>,
    tx: mpsc::Sender<Value>,
    pub active: Mutex<Option<String>>,
}

/// Finds the first address that answers with the pinned certificate.
pub async fn locate(http: &reqwest::Client, addrs: &[String]) -> Result<String> {
    if addrs.is_empty() {
        bail!("This invitation has no address in it. Ask the host for a new link.");
    }
    let tries = addrs.iter().take(12).map(|a| {
        let (h, a) = (http.clone(), a.clone());
        Box::pin(async move {
            h.post(format!("https://{a}/api/ping")).json(&json!({})).timeout(Duration::from_secs(5)).send().await.map(|_| a)
        })
    });
    select_ok(tries).await.map(|x| x.0).map_err(|e| {
        tracing::info!("no route to host: {e:?}");
        anyhow!("Couldn't reach the host. Check that their Afterlight is open and hosting. If you aren't on the same network, both of you need the same private network (such as Tailscale) or the host needs a forwarded port.")
    })
}
pub async fn post(http: &reqwest::Client, addr: &str, token: Option<&str>, method: &str, v: &Value) -> Result<Value> {
    let mut r = http.post(format!("https://{addr}/api/{method}")).json(v).timeout(Duration::from_secs(30));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    let r = r.send().await.map_err(|_| anyhow!("The host isn't responding. Reconnecting."))?;
    let ok = r.status().is_success();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    if ok { Ok(v) } else { bail!("{}", v["error"].as_str().unwrap_or("The host refused that request.")) }
}

impl Link {
    pub async fn call(&self, method: &str, v: Value) -> Result<Value> {
        let a = self.addr.lock().clone();
        post(&self.http, &a, Some(&self.token), method, &v).await
    }
    pub fn addr(&self) -> String {
        self.addr.lock().clone()
    }
    pub fn fp(&self) -> String {
        self.host.lock().fp.clone()
    }
    pub fn me(&self) -> String {
        self.host.lock().user.clone()
    }
    pub fn send(&self, v: Value) {
        let _ = self.tx.try_send(v);
    }
    pub fn server_now(&self) -> f64 {
        now_ms() as f64 + self.clock.lock().offset()
    }
    pub fn set_active(&self, room: Option<String>) {
        *self.active.lock() = room.clone();
        self.send(json!({"t":"active","room":room}));
    }

    pub fn start(eng: Arc<Engine>, host: Host, token: String, addr: String) -> (Arc<Link>, tokio::task::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(256);
        let l = Arc::new(Link {
            http: tls::client(&host.fp),
            host: Mutex::new(host),
            token,
            clock: Default::default(),
            up: false.into(),
            addr: Mutex::new(addr),
            tx,
            active: Default::default(),
        });
        (l.clone(), tokio::spawn(l.run(eng, rx)))
    }

    async fn run(self: Arc<Self>, eng: Arc<Engine>, mut rx: mpsc::Receiver<Value>) {
        let mut wait = 400;
        loop {
            match self.session(&eng, &mut rx).await {
                Ok(()) => wait = 400,
                Err(e) => tracing::info!("host link: {e}"),
            }
            if self.up.swap(false, Ordering::SeqCst) {
                eng.emit(json!({"t":"link","up":false}));
                wait = 400;
            }
            tokio::time::sleep(Duration::from_millis(wait)).await;
            wait = (wait * 2).min(8000);
            // The host may have moved to another address, e.g. from home Wi-Fi to a private network.
            let addrs = self.host.lock().addrs.clone();
            if let Ok(a) = locate(&self.http, &addrs).await {
                *self.addr.lock() = a;
            }
        }
    }

    async fn session(&self, eng: &Arc<Engine>, rx: &mut mpsc::Receiver<Value>) -> Result<()> {
        let addr = self.addr();
        let mut req = format!("wss://{addr}/ws").into_client_request()?;
        req.headers_mut().insert("authorization", format!("Bearer {}", self.token).parse()?);
        let conn = Connector::Rustls(Arc::new(tls::config(&self.fp())));
        let (ws, _) = tokio::time::timeout(
            Duration::from_secs(8),
            tokio_tungstenite::connect_async_tls_with_config(req, None, true, Some(conn)),
        )
        .await??;
        let (mut out, mut inp) = ws.split();
        self.clock.lock().reset();
        let endpoint = eng.peer_endpoint();
        for v in [json!({"t":"hello","endpoint":endpoint}), json!({"t":"active","room":*self.active.lock()})] {
            out.send(M::Text(v.to_string().into())).await?;
        }
        let (mut pings, mut last) = (0u32, now_ms());
        let tick = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(tick);
        loop {
            tokio::select! {
                _ = &mut tick => {
                    if now_ms() - last > 15_000 { bail!("host went silent"); }
                    out.send(M::Text(json!({"t":"ping","c":now_ms()}).to_string().into())).await?;
                    // A quick burst settles the clock before the first synchronized start.
                    pings += 1;
                    tick.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(if pings < 8 { 120 } else { 5000 }));
                }
                Some(v) = rx.recv() => out.send(M::Text(v.to_string().into())).await?,
                m = inp.next() => {
                    let Some(m) = m else { bail!("closed") };
                    last = now_ms();
                    let M::Text(t) = m? else { continue };
                    let v: Value = serde_json::from_str(&t)?;
                    if v["t"] == "pong" {
                        self.clock.lock().add(v["c"].as_i64().unwrap_or(0), v["s"].as_i64().unwrap_or(0), last);
                        if !self.up.swap(true, Ordering::SeqCst) { eng.emit(json!({"t":"link","up":true})); eng.clone().on_link_up(); }
                        continue;
                    }
                    eng.on_event(v);
                }
            }
        }
    }
}
