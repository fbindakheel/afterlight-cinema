//! Connection to one coordination host: JSON calls over HTTPS plus an event WebSocket that
//! reconnects by itself and keeps the clock estimate fresh.
use crate::{Engine, store::Host, tls};
use afterlight_protocol::*;
use afterlight_sync::ClockEstimator;
use anyhow::{Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::{
    Connector,
    tungstenite::{Message as M, client::IntoClientRequest},
};

/// How long a token is used before it is exchanged.
const RENEW: i64 = 12 * 3_600_000;

pub struct Link {
    pub host: Mutex<Host>,
    token: Mutex<String>,
    pub http: reqwest::Client,
    pub clock: Mutex<ClockEstimator>,
    pub up: AtomicBool,
    addr: Mutex<String>,
    /// The address whose version was looked at. The token goes nowhere before that.
    sure: Mutex<Option<String>>,
    /// One exchange of the token at a time.
    renewing: tokio::sync::Mutex<()>,
    tx: mpsc::Sender<Value>,
    pub active: Mutex<Option<String>>,
    /// Asks for another look at which path is best.
    pub look: Notify,
    pub drops: AtomicU32,
    /// Tests make this PC's clock wrong by so many milliseconds.
    skew: i64,
    /// The host wants two-step sign-in turned on before this account does anything else.
    pub two: AtomicBool,
    /// Another server answers where this one was. Nothing is sent to it.
    pub other: AtomicBool,
    /// The connection is being moved to a better path on purpose.
    moving: Mutex<bool>,
}

pub const OLD_HOST: &str = "This host uses an older version of Afterlight Cinema, without today's protections. Ask them to update their app, then try again.";

/// Keep custom credential headers out of HTTP Debug output.
pub(crate) fn private_header(text: &str) -> Result<reqwest::header::HeaderValue, reqwest::header::InvalidHeaderValue> {
    let mut value = reqwest::header::HeaderValue::from_str(text)?;
    value.set_sensitive(true);
    Ok(value)
}

/// Finds the best address that answers with the pinned certificate.
pub async fn locate(eng: &Engine, http: &reqwest::Client, addrs: &[String]) -> Result<String> {
    if addrs.is_empty() {
        bail!("This invitation has no address in it. Ask the host for a new link.");
    }
    let all = crate::paths::survey(http, addrs, "/api/ping").await;
    let (now, old): (Vec<_>, Vec<_>) = all.into_iter().partition(|a| a.wire >= OLDEST);
    if let Some(a) = eng.ranked(now).into_iter().next() {
        return Ok(a.addr);
    }
    // Known before a name or password is sent anywhere.
    if !old.is_empty() {
        bail!("{OLD_HOST}");
    }
    Err(eng.no_answer(addrs).await)
}
pub async fn post(http: &reqwest::Client, addr: &str, token: Option<&str>, method: &str, v: &Value) -> Result<Value> {
    let mut r = http.post(format!("https://{addr}/api/{method}")).json(v).timeout(Duration::from_secs(30));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    let r = r.send().await.map_err(|_| anyhow!("The host isn't responding. Reconnecting."))?;
    if afterlight_server::wire_of(r.headers()) < OLDEST {
        bail!("{OLD_HOST}");
    }
    let ok = r.status().is_success();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    if ok { Ok(v) } else { bail!("{}", v["error"].as_str().unwrap_or("The host refused that request.")) }
}

impl Link {
    pub async fn call(&self, method: &str, v: Value) -> Result<Value> {
        let a = self.sure().await?;
        post(&self.http, &a, Some(&self.token()), method, &v).await
    }
    /// The host's address, once it showed there that it follows today's rules. Nothing about this person is sent for it.
    async fn sure(&self) -> Result<String> {
        let a = self.addr();
        if self.sure.lock().as_ref() == Some(&a) {
            return Ok(a);
        }
        // Any answer will do, also that nobody is signed in: it names the version.
        let r = self.http.post(format!("https://{a}/api/ping")).json(&json!({})).timeout(Duration::from_secs(8)).send().await;
        let r = r.map_err(|_| anyhow!("The host isn't responding. Reconnecting."))?;
        if afterlight_server::wire_of(r.headers()) < OLDEST {
            bail!("{OLD_HOST}");
        }
        *self.sure.lock() = Some(a.clone());
        Ok(a)
    }
    pub fn token(&self) -> String {
        self.token.lock().clone()
    }
    /// Exchanges the token for a new one now and then, so that a copy of it is worth little for long.
    pub async fn renew(&self, eng: &Engine) -> Result<()> {
        let _one = self.renewing.lock().await;
        let key = format!("renewed:{}", self.fp());
        let at = eng.store.kv(&key).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        if (0..RENEW).contains(&(now_ms() - at)) {
            return Ok(());
        }
        let v = self.call("session.renew", json!({})).await?;
        let t = v["token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| anyhow!("no new token"))?;
        // Kept first: the host counts the old one until this one is used.
        eng.store.set_secret(&self.fp(), Some(t))?;
        *self.token.lock() = t.into();
        eng.store.put_kv(&key, &now_ms().to_string())?;
        // Used at once, which ends the old one.
        self.call("me", json!({})).await.map(|_| ())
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
        self.local_now() as f64 + self.clock.lock().offset()
    }
    /// This PC's own clock, as the room's clock is compared with it. Never jumps.
    fn local_now(&self) -> i64 {
        steady_ms() + self.skew
    }
    pub fn set_active(&self, room: Option<String>) {
        *self.active.lock() = room.clone();
        self.send(json!({"t":"active","room":room}));
    }

    pub fn start(eng: Arc<Engine>, host: Host, token: String, addr: String) -> (Arc<Link>, tokio::task::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(256);
        let l = Arc::new(Link {
            http: tls::client_as(&host.fp, host.own.then_some(&eng.here)),
            host: Mutex::new(host),
            token: Mutex::new(token),
            clock: Default::default(),
            up: false.into(),
            addr: Mutex::new(addr),
            sure: Default::default(),
            renewing: Default::default(),
            tx,
            active: Default::default(),
            look: Notify::new(),
            drops: 0.into(),
            skew: eng.skew.load(Ordering::SeqCst),
            two: false.into(),
            other: false.into(),
            moving: Default::default(),
        });
        (l.clone(), tokio::spawn(l.run(eng, rx)))
    }

    async fn run(self: Arc<Self>, eng: Arc<Engine>, mut rx: mpsc::Receiver<Value>) {
        let mut wait = 400;
        loop {
            match self.session(&eng, &mut rx).await {
                Ok(()) => wait = 400,
                Err(_) => tracing::debug!("host link disconnected"),
            }
            // Whoever answers next may run another version.
            *self.sure.lock() = None;
            if self.up.swap(false, Ordering::SeqCst) {
                eng.emit(json!({"t":"link","up":false}));
                wait = 400;
                if !std::mem::take(&mut *self.moving.lock()) {
                    self.drops.fetch_add(1, Ordering::SeqCst);
                    eng.learn(&self.addr(), |p| p.fails += 1);
                }
            }
            tokio::time::sleep(Duration::from_millis(wait)).await;
            wait = if self.two.load(Ordering::SeqCst) { 1500 } else { (wait * 2).min(8000) };
            // The host may have moved to another address, e.g. from home Wi-Fi to a private network.
            let addrs = self.host.lock().addrs.clone();
            if let Some(a) = eng.best(&self.http, &addrs, "/api/ping", None).await.first() {
                *self.addr.lock() = a.addr.clone();
            } else if !self.host.lock().own {
                // Nobody with the right certificate. Somebody with another one is worth a warning instead of waiting.
                let other = crate::knock::peek(&self.addr()).await.is_ok_and(|x| x.0 != self.fp());
                if other != self.other.swap(other, Ordering::SeqCst) {
                    eng.emit(json!({"t":"link","up":false}));
                }
            }
        }
    }

    pub fn needs_two(&self, eng: &Engine, on: bool) {
        if self.two.swap(on, Ordering::SeqCst) != on {
            eng.emit(json!({"t":"link","up":false}));
        }
    }
    /// Sees whether another address would be clearly better. The current connection stays up meanwhile.
    fn look_around(&self, eng: &Arc<Engine>, found: mpsc::Sender<String>) {
        let (eng, http, addrs, now) = (eng.clone(), self.http.clone(), self.host.lock().addrs.clone(), self.addr());
        if self.host.lock().own || addrs.len() < 2 {
            return;
        }
        tokio::spawn(async move {
            let l = eng.best(&http, &addrs, "/api/ping", Some(&now)).await;
            if let Some(a) = l.first().filter(|a| a.addr != now) {
                let _ = found.try_send(a.addr.clone());
            }
        });
    }
    /// The host signs with a new key after an emergency stop.
    pub fn hear_key(&self, eng: &Engine, k: &str) {
        let mut h = self.host.lock();
        if !k.is_empty() && k != h.ticket_key {
            h.ticket_key = k.into();
            let _ = eng.store.save_host(&h);
        }
    }
    /// The host says where else it can be reached. The certificate still has to match, so a wrong address is
    /// only a wasted try.
    pub fn hear_addrs(&self, eng: &Engine, l: Vec<String>) {
        let mut h = self.host.lock();
        if h.own || l.is_empty() {
            return;
        }
        let mut all: Vec<String> = l.into_iter().filter(|a| is_address(a)).take(10).collect();
        for a in &h.addrs {
            if !all.contains(a) && all.len() < 16 {
                all.push(a.clone());
            }
        }
        if all != h.addrs {
            let new = all.iter().any(|a| !h.addrs.contains(a));
            h.addrs = all;
            let _ = eng.store.save_host(&h);
            if new {
                self.look.notify_one();
            }
        }
    }
    /// Bytes per second from the host to here, over at most 4 MB and four seconds.
    pub async fn speed_test(&self) -> Result<f64> {
        let url = format!("https://{}/speed", self.sure().await?);
        let mut s = self.http.get(url).bearer_auth(self.token()).send().await?.error_for_status()?.bytes_stream();
        let (mut n, mut from) = (0usize, None);
        let stop = tokio::time::Instant::now() + Duration::from_secs(5);
        while let Ok(Some(b)) = tokio::time::timeout_at(stop, s.next()).await {
            let len = b?.len();
            // The first pieces say more about distance than about speed.
            n += len;
            if n >= 256 * 1024 && from.is_none() {
                from = Some((std::time::Instant::now(), n));
            }
        }
        let (t, n0) = from.ok_or_else(|| anyhow!("too slow to measure"))?;
        if n <= n0 {
            bail!("too short to measure");
        }
        Ok((n - n0) as f64 / t.elapsed().as_secs_f64().max(0.001))
    }

    async fn session(&self, eng: &Arc<Engine>, rx: &mut mpsc::Receiver<Value>) -> Result<()> {
        let addr = self.sure().await?;
        let mut req = format!("wss://{addr}/ws").into_client_request()?;
        req.headers_mut().insert("authorization", private_header(&format!("Bearer {}", self.token()))?);
        req.headers_mut().insert(afterlight_server::WIRE_HEADER, WIRE.into());
        if self.host.lock().own {
            req.headers_mut().insert(afterlight_server::HERE, private_header(&eng.here)?);
        }
        let conn = Connector::Rustls(Arc::new(tls::config(&self.fp())));
        let r = tokio::time::timeout(
            Duration::from_secs(8),
            tokio_tungstenite::connect_async_tls_with_config(req, None, true, Some(conn)),
        )
        .await?;
        let (ws, hello) = match r {
            // The only thing it refuses someone who is signed in for.
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 403 => {
                self.needs_two(eng, true);
                bail!("two-step sign-in comes first");
            }
            r => r?,
        };
        self.needs_two(eng, false);
        self.other.store(false, Ordering::SeqCst);
        if afterlight_server::wire_of(hello.headers()) < OLDEST {
            bail!("{OLD_HOST}");
        }
        let (mut out, mut inp) = ws.split();
        let mut stale = true;
        let endpoint = eng.peer_endpoint();
        for v in [json!({"t":"hello","endpoint":endpoint}), json!({"t":"active","room":*self.active.lock()})] {
            out.send(M::Text(v.to_string().into())).await?;
        }
        // One look at a time, away from this loop, so nothing here waits for it.
        let (found, mut better) = mpsc::channel::<String>(1);
        let (mut pings, mut last) = (0u32, self.local_now());
        let mut bad = 0u32;
        let tick = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(tick);
        loop {
            tokio::select! {
                _ = &mut tick => {
                    if self.local_now() - last > 15_000 { bail!("host went silent"); }
                    out.send(M::Text(json!({"t":"ping","c":self.local_now()}).to_string().into())).await?;
                    // A quick burst settles the clock before the first synchronized start.
                    pings += 1;
                    tick.as_mut().reset(tokio::time::Instant::now() + Duration::from_millis(if pings < 8 { 120 } else { 5000 }));
                }
                _ = self.look.notified() => self.look_around(eng, found.clone()),
                Some(a) = better.recv() => {
                    tracing::info!("a better path to the host: {}", crate::paths::kind_of(&a));
                    *self.moving.lock() = true;
                    *self.addr.lock() = a;
                    bail!("moving to a better path");
                }
                Some(v) = rx.recv() => out.send(M::Text(v.to_string().into())).await?,
                m = inp.next() => {
                    let Some(m) = m else { bail!("closed") };
                    last = self.local_now();
                    let M::Text(t) = m? else { continue };
                    let v: Value = serde_json::from_str(&t)?;
                    if v["t"] == "pong" {
                        let sent = v["c"].as_i64().unwrap_or(0);
                        // What was learned over the last connection holds until this one has answered.
                        if std::mem::take(&mut stale) { self.clock.lock().reset(); }
                        let usual = self.clock.lock().rtt();
                        self.clock.lock().add(sent, v["s"].as_i64().unwrap_or(0), last);
                        // Much slower than it was, six times in a row: maybe another path is better now.
                        bad = if usual.is_some_and(|u| (last - sent) as f64 > u * 4.0 + 150.0) { bad + 1 } else { 0 };
                        if bad == 6 { self.look.notify_one(); }
                        if !self.up.swap(true, Ordering::SeqCst) { eng.emit(json!({"t":"link","up":true})); eng.clone().on_link_up(); }
                        continue;
                    }
                    eng.on_event(v);
                }
            }
        }
    }
}
