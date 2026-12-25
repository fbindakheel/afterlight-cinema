//! Finding, fetching and installing new versions.
//!
//! The list of releases comes from GitHub. An installer is run only when its signature matches the public key
//! built into this app; whoever controls the download page alone can't get anything installed. Signatures are the
//! ones `tauri signer sign` makes. Nothing is ever installed by itself, or while a film is on.
use crate::{Engine, arg};
use afterlight_protocol::now_ms;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use futures_util::StreamExt;
use minisign_verify::{PublicKey, Signature};
use parking_lot::Mutex;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const REPO: &str = "https://api.github.com/repos/fbindakheel/afterlight-cinema/releases?per_page=30";
const FILES: &str = "https://github.com/fbindakheel/afterlight-cinema/releases/download";
pub const PAGE: &str = "https://github.com/fbindakheel/afterlight-cinema/releases";
/// The owner's public key, given to the build. Without one, new versions are announced but never installed.
const KEY: Option<&str> = option_env!("AFTERLIGHT_UPDATE_KEY");
const MOST: u64 = 1_500_000_000;
const DAY: i64 = 86_400_000;

/// How this copy came to this PC, which decides what can replace it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A development build: nothing is looked for by itself.
    None,
    Portable,
    Setup,
    Msi,
}
impl Kind {
    fn asset(self, v: &Version) -> Option<String> {
        match self {
            Kind::Setup => Some(format!("Afterlight-Cinema-{v}-setup.exe")),
            Kind::Msi => Some(format!("Afterlight-Cinema-{v}.msi")),
            _ => None,
        }
    }
}
/// Starts a checked installer. `true` opens Afterlight again afterwards.
pub type Launch = Box<dyn Fn(&Path, Kind, bool) -> Result<()> + Send + Sync>;

pub struct Updates {
    pub kind: Mutex<Kind>,
    pub launch: Mutex<Option<Launch>>,
    /// Where releases are listed and files are fetched from. Only tests change these.
    pub list: Mutex<String>,
    pub files: Mutex<String>,
    pub key: Mutex<Option<String>>,
    pub now: Mutex<Version>,
    s: Mutex<State>,
    turn: tokio::sync::Mutex<()>,
}
impl Default for Updates {
    fn default() -> Self {
        Updates {
            kind: Mutex::new(Kind::None),
            launch: Default::default(),
            list: Mutex::new(REPO.into()),
            files: Mutex::new(FILES.into()),
            key: Mutex::new(KEY.map(str::to_string).filter(|k| !k.trim().is_empty())),
            now: Mutex::new(Version::parse(env!("CARGO_PKG_VERSION")).unwrap()),
            s: Default::default(),
            turn: Default::default(),
        }
    }
}
#[derive(Default)]
struct State {
    found: Option<Found>,
    stage: Stage,
    progress: f64,
    error: Option<String>,
    checked: i64,
    /// Install once Afterlight is closed, and whether to open it again afterwards.
    go: Option<bool>,
    /// What the last start found out: a version that arrived, or one that didn't.
    news: Option<(String, bool)>,
}
#[derive(Default, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    #[default]
    Idle,
    Checking,
    Loading,
    Ready,
}
#[derive(Clone)]
struct Found {
    version: Version,
    notes: String,
    date: String,
    size: u64,
    /// The installer for this copy, when the release has one with a signature.
    asset: Option<String>,
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

/// The newest release worth offering: newer than what runs here, and stable unless betas are wanted.
fn newest(l: Vec<Release>, now: &Version, beta: bool, kind: Kind) -> Option<Found> {
    l.into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            (v > *now && (beta || (!r.prerelease && v.pre.is_empty()))).then_some((v, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, r)| {
            let name = kind.asset(&version);
            let of = |n: &str| r.assets.iter().find(|a| a.name == n);
            let asset = name.filter(|n| of(n).is_some() && of(&format!("{n}.sig")).is_some());
            Found {
                size: asset.as_deref().and_then(of).map_or(0, |a| a.size),
                notes: r.body.unwrap_or_default().chars().take(20_000).collect(),
                date: r.published_at.unwrap_or_default(),
                asset,
                version,
            }
        })
}
/// Checks a file against the key, and that it was signed as this very version, so an old installer can't be
/// passed off as a new one.
fn verify(f: &mut impl Read, sig: &str, key: &str, name: &str, v: &Version) -> Result<()> {
    let text = |s: &str| -> Result<String> { Ok(String::from_utf8(BASE64_STANDARD.decode(s.trim())?)?) };
    let key = PublicKey::decode(&text(key)?).map_err(|_| anyhow!("The key in this app can't be read."))?;
    let sig = Signature::decode(&text(sig)?).map_err(|_| anyhow!("The signature can't be read."))?;
    let mut s = key.verify_stream(&sig).map_err(|_| anyhow!("It was signed with another key."))?;
    let mut b = vec![0; 1 << 20];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        s.update(&b[..n]);
    }
    s.finalize().map_err(|_| anyhow!("Its signature doesn't match."))?;
    let c = sig.trusted_comment();
    let part = |k: &str| c.split('\t').find_map(|x| x.trim().strip_prefix(k));
    let right = part("file:").is_some_and(|x| x == name) && part("version:").is_none_or(|x| x == v.to_string());
    if !right {
        bail!("It was signed as something else.");
    }
    Ok(())
}

impl Engine {
    pub fn update_view(&self) -> Value {
        let (u, set) = (&self.updates, self.store.settings());
        let (kind, signed, now) = (*u.kind.lock(), u.key.lock().is_some(), u.now.lock().to_string());
        let s = u.s.lock();
        let f = s.found.as_ref();
        let why = match kind {
            Kind::None | Kind::Portable => Some("portable"),
            _ if !signed => Some("unsigned"),
            _ if f.is_some_and(|f| f.asset.is_none()) => Some("missing"),
            _ => None,
        };
        let quiet = f.is_some_and(|f| set.update_skip == f.version.to_string()) || now_ms() < set.update_later;
        json!({
            "now": now, "kind": kind, "stage": s.stage, "progress": s.progress, "error": s.error, "checked": s.checked.max(set.update_last),
            "found": f.map(|f| json!({"version": f.version.to_string(), "notes": f.notes, "date": f.date, "size": f.size})),
            "by_hand": why, "on_close": s.go == Some(false), "quiet": quiet, "busy": self.update_busy().map(|b| b.0), "page": PAGE,
            "news": s.news.as_ref().map(|(v, ok)| json!({"version": v, "ok": ok})),
            "every": set.update_every, "beta": self.wants_beta(),
        })
    }
    fn wants_beta(&self) -> bool {
        match self.store.settings().update_channel.as_str() {
            "stable" => false,
            "beta" => true,
            // Whoever runs a beta wants the next one, until they say otherwise.
            _ => !self.updates.now.lock().pre.is_empty(),
        }
    }
    fn say_update(&self) {
        self.emit(json!({"t": "update"}));
    }
    /// Why this isn't the moment, and whether that can be overruled.
    fn update_busy(&self) -> Option<(&'static str, bool)> {
        let on = {
            let s = self.play.s.lock();
            s.media.is_some() && s.room.is_some()
        };
        if on {
            return Some(("A film is open. Close it first.", false));
        }
        // This PC's own connection is one of them.
        let guests = self.host.try_lock().ok().and_then(|h| h.as_ref().map(|h| h.connected())).unwrap_or_default();
        let mine: Vec<String> = self.store.hosts().into_iter().filter(|h| h.own).map(|h| h.user).collect();
        guests.iter().any(|g| !mine.contains(g)).then_some(("Friends are connected to your PC and would be cut off.", true))
    }
    pub async fn update_check(self: &Arc<Self>) -> Result<Value> {
        let u = &self.updates;
        let Ok(_turn) = u.turn.try_lock() else { return Ok(self.update_view()) };
        {
            let mut s = u.s.lock();
            if s.stage == Stage::Ready {
                drop(s);
                return Ok(self.update_view());
            }
            (s.stage, s.error) = (Stage::Checking, None);
        }
        self.say_update();
        let url = u.list.lock().clone();
        let r = async {
            let r = afterlight_server::catalog::web().get(url).header("accept", "application/vnd.github+json").send().await;
            let r = r.map_err(|_| anyhow!("GitHub can't be reached right now. Try again later."))?;
            if matches!(r.status().as_u16(), 403 | 429) {
                bail!("GitHub is limiting requests from your network. Try again in an hour.");
            }
            r.error_for_status()
                .map_err(|_| anyhow!("GitHub didn't give a list of versions. Try again later."))?
                .json::<Vec<Release>>()
                .await
                .map_err(|_| anyhow!("GitHub's answer couldn't be read. Try again later."))
        }
        .await;
        let mut set = self.store.settings();
        let (beta, kind, now) = (self.wants_beta(), *u.kind.lock(), u.now.lock().clone());
        let found = r.map(|l| newest(l, &now, beta, kind));
        {
            let mut s = u.s.lock();
            s.stage = Stage::Idle;
            match &found {
                Ok(f) => {
                    s.checked = now_ms();
                    s.found = f.clone();
                }
                Err(e) => s.error = Some(e.to_string()),
            }
        }
        if found.is_ok() {
            set.update_last = now_ms();
            self.store.save_settings(&set)?;
        }
        self.say_update();
        found?;
        Ok(self.update_view())
    }
    /// Fetches the installer beside nothing that matters, and keeps it only if its signature is right.
    pub async fn update_fetch(self: &Arc<Self>) -> Result<Value> {
        let u = &self.updates;
        let Ok(_turn) = u.turn.try_lock() else { return Ok(self.update_view()) };
        let (f, name, key) = {
            let s = u.s.lock();
            if s.stage == Stage::Ready {
                drop(s);
                return Ok(self.update_view());
            }
            let f = s.found.clone().ok_or_else(|| anyhow!("There is no newer version."))?;
            let name = f.asset.clone().ok_or_else(|| anyhow!("This version has to be installed by hand."))?;
            let key = u.key.lock().clone().ok_or_else(|| anyhow!("This version has to be installed by hand."))?;
            (f, name, key)
        };
        {
            let mut s = u.s.lock();
            (s.stage, s.progress, s.error) = (Stage::Loading, 0.0, None);
        }
        self.say_update();
        let r = self.fetch_checked(&f, &name, &key).await;
        {
            let mut s = u.s.lock();
            s.stage = if r.is_ok() { Stage::Ready } else { Stage::Idle };
            s.error = r.as_ref().err().map(|e| e.to_string());
        }
        self.say_update();
        r?;
        Ok(self.update_view())
    }
    fn update_dir(&self) -> PathBuf {
        self.dirs.cache.join("update")
    }
    async fn fetch_checked(self: &Arc<Self>, f: &Found, name: &str, key: &str) -> Result<()> {
        if f.size > MOST {
            bail!("The new version is far larger than it should be, so it wasn't downloaded.");
        }
        let dir = self.update_dir();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let base = format!("{}/v{}", self.updates.files.lock(), f.version);
        let gone = || anyhow!("The download stopped. Your current version is untouched; try again.");
        let web = afterlight_server::catalog::web();
        let ask = |n: String| web.get(format!("{base}/{n}")).timeout(Duration::from_secs(3600)).send();
        let r = ask(format!("{name}.sig")).await.and_then(|r| r.error_for_status()).map_err(|_| gone())?;
        let sig = r.text().await.map_err(|_| gone())?;
        let r = ask(name.to_string()).await.and_then(|r| r.error_for_status()).map_err(|_| gone())?;
        let (to, mut body, mut got) = (dir.join(name), r.bytes_stream(), 0u64);
        let part = dir.join("part");
        let mut out = std::fs::File::create(&part)?;
        let mut said = std::time::Instant::now();
        while let Some(b) = tokio::time::timeout(Duration::from_secs(60), body.next()).await.map_err(|_| gone())? {
            let b = b.map_err(|_| gone())?;
            got += b.len() as u64;
            if got > f.size {
                bail!("The download isn't what was announced, so it was thrown away.");
            }
            out.write_all(&b).context("The new version couldn't be saved. Check the free space on your disk.")?;
            self.updates.s.lock().progress = got as f64 / f.size.max(1) as f64;
            if said.elapsed() > Duration::from_millis(300) {
                said = std::time::Instant::now();
                self.say_update();
            }
        }
        out.sync_all()?;
        drop(out);
        if got != f.size {
            return Err(gone());
        }
        let (key, name, v, p, s) = (key.to_string(), name.to_string(), f.version.clone(), part.clone(), sig.clone());
        let ok = tokio::task::spawn_blocking(move || verify(&mut std::fs::File::open(p)?, &s, &key, &name, &v)).await?;
        if let Err(e) = ok {
            let _ = std::fs::remove_dir_all(&dir);
            tracing::warn!("update {} refused: {e}", f.version);
            bail!("The download isn't signed by Afterlight's owner, so it was thrown away. Your current version is untouched.");
        }
        std::fs::write(dir.join("sig"), sig)?;
        std::fs::rename(&part, &to)?;
        Ok(())
    }
    /// Checks the file once more. What comes back holds on to it, so nothing can take its place meanwhile.
    fn update_sound(&self) -> Result<(PathBuf, std::fs::File, Version)> {
        let u = &self.updates;
        let (f, ready) = {
            let s = u.s.lock();
            (s.found.clone(), s.stage == Stage::Ready)
        };
        let f = f.filter(|_| ready).ok_or_else(|| anyhow!("Download the new version first."))?;
        let (name, key) = (f.asset.clone().unwrap_or_default(), u.key.lock().clone().unwrap_or_default());
        let p = self.update_dir().join(&name);
        let mut o = std::fs::OpenOptions::new();
        o.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1); // others may read it, nobody may change it
        let sound = o.open(&p).map_err(anyhow::Error::from).and_then(|mut h| {
            verify(&mut h, &std::fs::read_to_string(self.update_dir().join("sig"))?, &key, &name, &f.version)?;
            Ok(h)
        });
        let Ok(h) = sound else {
            let _ = std::fs::remove_dir_all(self.update_dir());
            {
                let mut s = u.s.lock();
                (s.stage, s.go) = (Stage::Idle, None);
            }
            self.say_update();
            bail!("The downloaded file was changed or removed. Download it again.");
        };
        Ok((p, h, f.version))
    }
    /// Now, unless a film is on. `anyway` accepts that connected friends lose this PC for a minute.
    /// The app closes in its usual orderly way first; the installer starts after that.
    pub async fn update_install(self: &Arc<Self>, anyway: bool) -> Result<Value> {
        if let Some((why, _)) = self.update_busy().filter(|b| !(b.1 && anyway)) {
            bail!("{why}");
        }
        self.update_sound()?;
        self.updates.s.lock().go = Some(true);
        self.emit(json!({"t": "quit"}));
        Ok(json!({}))
    }
    /// The shell calls this last, after everything is saved. True asks it to open the app again, because the
    /// installer that would have done so didn't start.
    pub fn update_on_close(&self) -> bool {
        let Some(again) = self.updates.s.lock().go else { return false };
        let r = self.update_sound().and_then(|(p, _hold, v)| {
            let mut set = self.store.settings();
            set.update_to = v.to_string();
            self.store.save_settings(&set)?;
            let l = self.updates.launch.lock();
            l.as_ref().ok_or_else(|| anyhow!("nothing to start it with"))?(&p, *self.updates.kind.lock(), again)
        });
        if let Err(e) = &r {
            tracing::warn!("the update didn't start: {e:#}");
        }
        r.is_err() && again
    }
    pub(crate) async fn update_call(self: &Arc<Self>, method: &str, v: Value) -> Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct A {
            anyway: bool,
            on: bool,
            days: u32,
        }
        let a: A = arg(v)?;
        match method {
            // Only looking. Announcing it would make every open page look again, without end.
            "update.state" => return Ok(self.update_view()),
            "update.check" => return self.update_check().await,
            "update.fetch" => return self.update_fetch().await,
            "update.install" => return self.update_install(a.anyway).await,
            "update.on_close" => {
                let mut s = self.updates.s.lock();
                if s.stage != Stage::Ready {
                    bail!("Download the new version first.");
                }
                s.go = a.on.then_some(false);
            }
            "update.later" => {
                let mut s = self.store.settings();
                s.update_later = now_ms() + i64::from(a.days.clamp(1, 60)) * DAY;
                self.store.save_settings(&s)?;
            }
            "update.skip" => {
                let mut s = self.store.settings();
                s.update_skip = self.updates.s.lock().found.as_ref().map(|f| f.version.to_string()).unwrap_or_default();
                self.store.save_settings(&s)?;
            }
            "update.seen" => self.updates.s.lock().news = None,
            _ => bail!("Unknown method {method}."),
        }
        self.say_update();
        Ok(self.update_view())
    }
    /// Once the app is up: says how the last update went, clears what it left, and looks for new versions now and then.
    pub fn updates_begin(self: &Arc<Self>, kind: Kind, launch: Launch) {
        *self.updates.kind.lock() = kind;
        *self.updates.launch.lock() = Some(launch);
        let mut s = self.store.settings();
        if !s.update_to.is_empty() {
            let ok = s.update_to == self.updates.now.lock().to_string();
            self.updates.s.lock().news = Some((std::mem::take(&mut s.update_to), ok));
            if ok {
                s.update_skip.clear();
            }
            let _ = self.store.save_settings(&s);
        }
        let _ = std::fs::remove_dir_all(self.update_dir());
        let w = Arc::downgrade(self);
        // The window opens on a thread of its own, outside the runtime.
        self.rt.spawn(async move {
            // Not while the window is still opening.
            tokio::time::sleep(Duration::from_secs(20)).await;
            loop {
                let Some(e) = w.upgrade() else { return };
                let s = e.store.settings();
                if s.update_every > 0 && now_ms() - s.update_last >= i64::from(s.update_every) * DAY - DAY / 24 {
                    let _ = e.update_check().await;
                }
                drop(e);
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }
    fn list() -> Vec<Release> {
        let r = |tag: &str, pre: bool, draft: bool, files: &[&str]| json!({"tag_name": tag, "prerelease": pre, "draft": draft, "body": "notes", "assets": files.iter().map(|n| json!({"name": n, "size": 5})).collect::<Vec<_>>()});
        let all = ["Afterlight-Cinema-0.6.0-setup.exe", "Afterlight-Cinema-0.6.0-setup.exe.sig"];
        serde_json::from_value(json!([
            r("v0.9.0", false, true, &[]),
            r("v0.7.0-beta", true, false, &["Afterlight-Cinema-0.7.0-beta-setup.exe"]),
            r("v0.6.0", false, false, &all),
            r("v0.4.0-beta", true, false, &[]),
            r("nightly", false, false, &[]),
        ]))
        .unwrap()
    }
    /// Made with `tauri signer`, as the release workflow does. The private half was thrown away.
    #[test]
    fn reads_signatures_made_by_tauri() {
        let key = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDcyMTU0Nzc4RTBCRDUyMTAKUldRUVVyM2dlRWNWY2kxRjZwV2FuYVUzdGgwVDI4VHQyQlVRLzRQTE56SWJNTFhiOHRYYTZkZHcK";
        let sig = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRUVVyM2dlRWNWY3BVaWhKVlpKQ0VMNU1OSWQvSktZeVFtMWppcWlhdEJxQ2dTSnZVODB6dUV1dVAwUUJvRzFUaHBCRTdjSU9FSXhtamtmN3JFK2dTNjI5b2xlY3FiOHc4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MTQ5ODY3CWZpbGU6QWZ0ZXJsaWdodC1DaW5lbWEtOS4xLjAtc2V0dXAuZXhlCk00ZGYyMGxxUlZIQ1grZVFqNUEzZWRSalA5OC8wWTVzSnRKRlUvQjVTcVNxQVdXMkJQYU53ZGZHcWJkdVB5VTNKUGlhdEtRaFJJUVdrU3JndTM3OERnPT0K";
        let name = "Afterlight-Cinema-9.1.0-setup.exe";
        verify(&mut &b"hello"[..], sig, key, name, &v("9.1.0")).unwrap();
        assert!(verify(&mut &b"hellp"[..], sig, key, name, &v("9.1.0")).is_err());
        assert!(verify(&mut &b"hello"[..], sig, key, "Afterlight-Cinema-9.2.0-setup.exe", &v("9.2.0")).is_err());
    }
    #[test]
    fn the_right_version_is_offered() {
        let f = |now: &str, beta: bool| {
            newest(list(), &v(now), beta, Kind::Setup).map(|f| (f.version.to_string(), f.asset.is_some()))
        };
        assert_eq!(f("0.5.0-beta", false), Some(("0.6.0".into(), true)));
        assert_eq!(f("0.5.0-beta", true), Some(("0.7.0-beta".into(), false)), "no signature, so only announced");
        assert_eq!(f("0.6.0", false), None, "never the same");
        assert_eq!(f("0.8.0", true), None, "never an older one");
        assert!(v("0.5.0") > v("0.5.0-beta") && v("0.5.0-beta.2") > v("0.5.0-beta"));
        assert!(newest(list(), &v("0.5.0"), false, Kind::Portable).unwrap().asset.is_none());
    }
}
