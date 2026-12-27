//! Looking for subtitles online, only when somebody asks.
//!
//! Two services with a documented, free API: OpenSubtitles.com and SubDL. Each needs a key of the person's own,
//! which Windows keeps. What leaves this PC is the title, year, episode and languages, and for OpenSubtitles a
//! checksum of the file when it is here. What comes back is only ever read as text and goes the way of any
//! imported file: seen first, added by hand, shared by the room's own rules.
use crate::{Engine, media};
use afterlight_protocol::*;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Larger than any subtitle file, and small enough to be harmless.
const MOST: usize = 8 << 20;
const KEEP: Duration = Duration::from_secs(15 * 60);

pub struct Finder {
    /// Where the services are. Only tests change these.
    pub open: Mutex<String>,
    pub subdl: Mutex<String>,
    pub subdl_files: Mutex<String>,
    /// Answers by question, so opening the list again costs nobody anything.
    seen: Mutex<HashMap<String, (Instant, Vec<Hit>)>>,
    /// A service that said to wait, and until when.
    rest: Mutex<HashMap<&'static str, Instant>>,
}
impl Default for Finder {
    fn default() -> Self {
        Finder {
            open: Mutex::new("https://api.opensubtitles.com/api/v1".into()),
            subdl: Mutex::new("https://api.subdl.com/api/v1".into()),
            subdl_files: Mutex::new("https://dl.subdl.com".into()),
            seen: Default::default(),
            rest: Default::default(),
        }
    }
}
#[derive(Debug, Clone)]
struct Hit {
    from: &'static str,
    id: String,
    lang: String,
    release: String,
    format: String,
    hearing: bool,
    machine: bool,
    trusted: bool,
    foreign: bool,
    /// Made for this very file.
    exact: bool,
    downloads: u64,
    fps: Option<f64>,
    season: Option<u32>,
    episode: Option<u32>,
    year: Option<u32>,
    title: String,
    score: f64,
}

/// What a release name says about how it was cut and timed.
fn traits(s: &str) -> HashSet<String> {
    let low = s.to_lowercase().replace("web-dl", "webdl").replace("blu-ray", "bluray");
    let known = [
        "bluray",
        "brrip",
        "bdrip",
        "remux",
        "webdl",
        "webrip",
        "web",
        "hdtv",
        "dvdrip",
        "dvd",
        "hdrip",
        "extended",
        "unrated",
        "directors",
        "theatrical",
        "remastered",
        "imax",
        "2160p",
        "1080p",
        "720p",
        "480p",
        "amzn",
        "nf",
        "dsnp",
        "hmax",
        "atvp",
        "hulu",
    ];
    let mut out: HashSet<String> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| known.contains(w))
        .map(|w| if w == "webdl" { "web" } else { w }.into())
        .collect();
    // The group at the end tells the most: its releases share one source.
    let stem = low.trim_end_matches(".mkv").trim_end_matches(".mp4").trim_end_matches(".srt");
    if let Some((_, g)) = stem.rsplit_once('-')
        && (2..16).contains(&g.len())
        && g.chars().all(char::is_alphanumeric)
    {
        out.insert(format!("-{g}"));
    }
    out
}
fn plain(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}
/// How well something found fits this film, and None when it's plainly for something else.
fn score(m: &Media, h: &Hit) -> Option<f64> {
    if let (Some(a), Some(b)) = (m.episode, h.episode)
        && a != b
    {
        return None;
    }
    if let (Some(a), Some(b)) = (m.season, h.season)
        && a != b
    {
        return None;
    }
    if m.episode.is_none() && h.episode.is_some_and(|e| e > 0) {
        return None;
    }
    let mut s = 50.0;
    if h.exact {
        s += 100.0;
    }
    if !h.title.is_empty() && plain(&h.title) != plain(&m.title) {
        s -= if plain(&h.title).contains(&plain(&m.title)) { 8.0 } else { 20.0 };
    }
    match (m.year, h.year) {
        (Some(a), Some(b)) if m.episode.is_none() && a.abs_diff(b) > 1 => return None,
        (Some(a), Some(b)) if a == b => s += 8.0,
        _ => {}
    }
    let (mine, theirs) = (traits(&m.name), traits(&h.release));
    let same = mine.intersection(&theirs).count() as f64;
    s += same * 6.0 + if mine.iter().any(|x| x.starts_with('-') && theirs.contains(x)) { 14.0 } else { 0.0 };
    for cut in ["extended", "unrated", "directors", "theatrical", "imax"] {
        if mine.contains(cut) != theirs.contains(cut) {
            s -= 12.0;
        }
    }
    s += (h.downloads as f64 + 1.0).log10() * 3.0 + if h.trusted { 6.0 } else { 0.0 };
    s -= if h.machine { 35.0 } else { 0.0 } + if h.foreign { 45.0 } else { 0.0 } + if h.hearing { 4.0 } else { 0.0 };
    Some(s)
}
/// OpenSubtitles' checksum: the size and the first and last 64 KB, added up.
fn checksum(p: &Path) -> Option<String> {
    let mut f = std::fs::File::open(p).ok()?;
    let size = f.metadata().ok()?.len();
    if size < 131_072 {
        return None;
    }
    let (mut sum, mut b) = (size, vec![0u8; 65_536]);
    for at in [0, size - 65_536] {
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut b).ok()?;
        for w in b.as_chunks::<8>().0 {
            sum = sum.wrapping_add(u64::from_le_bytes(*w));
        }
    }
    Some(format!("{sum:016x}"))
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(300).collect()
}
fn num(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
}
/// The one file in an archive that is meant, never more than fits, never written under its own name.
fn unpack(b: &[u8], want: Option<u32>) -> Result<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|_| anyhow!("The downloaded archive is damaged."))?;
    let mut best: Option<(i32, usize, String)> = None;
    for i in 0..z.len().min(400) {
        let Ok(f) = z.by_index_raw(i) else { continue };
        let Ok(name) = f.name() else { continue };
        let name = name.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
        let Some(ext) = name.rsplit('.').next().filter(|e| ["srt", "ass", "ssa", "vtt"].contains(e)) else { continue };
        if f.size() as usize > MOST {
            continue;
        }
        let mut s = i32::from(ext == "srt") - i32::from(name.contains("forced")) * 4;
        if let Some(e) = want {
            let hit = [format!("e{e:02}"), format!("x{e:02}"), format!(" {e:02} "), format!("- {e:02}"), format!("ep{e}")];
            s += if hit.iter().any(|h| name.contains(h.as_str())) { 10 } else { 0 };
        }
        if best.as_ref().is_none_or(|b| s > b.0) {
            best = Some((s, i, ext.to_string()));
        }
    }
    let (s, i, ext) = best.ok_or_else(|| anyhow!("There are no subtitles in that download."))?;
    if want.is_some() && z.len() > 3 && s < 10 {
        bail!("That pack doesn't seem to contain this episode.");
    }
    let mut out = vec![];
    z.by_index(i)?.take(MOST as u64 + 1).read_to_end(&mut out).map_err(|_| anyhow!("The downloaded archive is damaged."))?;
    if out.len() > MOST {
        bail!("That file is too large to be subtitles.");
    }
    Ok((ext, out))
}
async fn body(r: reqwest::Response) -> Result<Vec<u8>> {
    let (mut s, mut b) = (r.bytes_stream(), vec![]);
    while let Some(x) = s.next().await {
        b.extend_from_slice(&x.map_err(|_| anyhow!("The download stopped. Try again."))?);
        if b.len() > MOST {
            bail!("That file is too large to be subtitles.");
        }
    }
    Ok(b)
}

impl Engine {
    fn find_key(&self, from: &str) -> Option<String> {
        self.store.secret(&format!("find-{from}"))
    }
    /// Turns a service's refusal into something a person can act on. Addresses may hold a key, so none is repeated.
    fn refused(&self, from: &'static str, name: &str, code: u16) -> anyhow::Error {
        match code {
            401 | 403 => anyhow!("{name} doesn't accept your key. Check it in Settings, under Subtitles."),
            429 => {
                self.finder.rest.lock().insert(from, Instant::now() + Duration::from_secs(30));
                anyhow!("{name} asked to slow down. Try again in half a minute.")
            }
            406 => anyhow!("Today's free downloads from {name} are used up. They come back tomorrow."),
            500.. => anyhow!("{name} isn't working right now. Try again later."),
            _ => anyhow!("{name} couldn't answer that."),
        }
    }
    fn resting(&self, from: &'static str, name: &str) -> Result<()> {
        if self.finder.rest.lock().get(from).is_some_and(|t| *t > Instant::now()) {
            bail!("{name} asked to slow down. Try again in half a minute.");
        }
        Ok(())
    }
    async fn find_open(&self, m: &Media, langs: &[String], title: &str, sum: Option<String>) -> Result<Vec<Hit>> {
        let name = "OpenSubtitles";
        let key = self.find_key("open").context("no key")?;
        self.resting("open", name)?;
        let base = self.finder.open.lock().clone();
        // Their codes, in the order they ask for, so an answer can come from their cache.
        let mut l: Vec<String> = langs
            .iter()
            .flat_map(|l| match l.as_str() {
                "pt" => vec!["pt-br", "pt-pt"],
                "zh" => vec!["zh-cn", "zh-tw"],
                x => vec![x],
            })
            .map(String::from)
            .collect();
        l.sort();
        let mut q: Vec<(&str, String)> = vec![];
        if let Some(e) = m.episode {
            q.push(("episode_number", e.to_string()));
        }
        q.push(("languages", l.join(",")));
        if let Some(s) = sum {
            q.push(("moviehash", s));
        }
        q.push(("query", title.to_lowercase()));
        if let Some(s) = m.season {
            q.push(("season_number", s.to_string()));
        }
        if m.episode.is_some() {
            q.push(("type", "episode".into()));
        } else if let Some(y) = m.year {
            q.push(("year", y.to_string()));
        }
        let key = crate::net::private_header(&key).map_err(|_| anyhow!("Invalid request."))?;
        let r = afterlight_server::catalog::web().get(format!("{base}/subtitles")).query(&q).header("Api-Key", key).send().await;
        let r = r.map_err(|_| anyhow!("{name} can't be reached. Check your internet connection, or try again later."))?;
        if !r.status().is_success() {
            return Err(self.refused("open", name, r.status().as_u16()));
        }
        let v: Value =
            serde_json::from_slice(&body(r).await?).map_err(|_| anyhow!("{name} gave an answer that can't be read."))?;
        let one = |x: &Value| {
            let (a, d) = (&x["attributes"], &x["attributes"]["feature_details"]);
            let f = a["files"].as_array()?.first()?;
            let file = text(&f["file_name"]);
            let release = Some(text(&a["release"])).filter(|r| !r.is_empty()).unwrap_or_else(|| file.clone());
            Some(Hit {
                from: "open",
                id: f["file_id"].as_u64()?.to_string(),
                lang: media::normalize_lang(a["language"].as_str()?),
                // They convert whatever was uploaded.
                format: "srt".into(),
                release,
                hearing: a["hearing_impaired"] == true,
                machine: a["ai_translated"] == true || a["machine_translated"] == true,
                trusted: a["from_trusted"] == true,
                foreign: a["foreign_parts_only"] == true,
                exact: a["moviehash_match"] == true,
                downloads: a["download_count"].as_u64().unwrap_or(0),
                fps: a["fps"].as_f64().filter(|f| *f > 1.0),
                season: num(&d["season_number"]),
                episode: num(&d["episode_number"]),
                year: num(&d["year"]),
                title: text(if d["parent_title"].is_string() { &d["parent_title"] } else { &d["title"] }),
                score: 0.0,
            })
        };
        Ok(v["data"].as_array().into_iter().flatten().filter_map(one).collect())
    }
    async fn find_subdl(&self, m: &Media, langs: &[String], title: &str) -> Result<Vec<Hit>> {
        let name = "SubDL";
        let key = self.find_key("subdl").context("no key")?;
        self.resting("subdl", name)?;
        let base = self.finder.subdl.lock().clone();
        let l: Vec<String> = langs.iter().map(|l| if l == "pt" { "PT,BR_PT".into() } else { l.to_uppercase() }).collect();
        let mut q: Vec<(&str, String)> = vec![
            ("api_key", key),
            ("film_name", title.into()),
            ("type", if m.episode.is_some() { "tv" } else { "movie" }.into()),
            ("languages", l.join(",")),
            ("subs_per_page", "30".into()),
            ("client", "custom_integration".into()),
        ];
        if let Some(e) = m.episode {
            q.push(("episode_number", e.to_string()));
            q.push(("season_number", m.season.unwrap_or(1).to_string()));
        } else if let Some(y) = m.year {
            q.push(("year", y.to_string()));
        }
        let r = afterlight_server::catalog::web().get(format!("{base}/subtitles")).query(&q).send().await;
        let r = r.map_err(|_| anyhow!("{name} can't be reached. Check your internet connection, or try again later."))?;
        if !r.status().is_success() {
            return Err(self.refused("subdl", name, r.status().as_u16()));
        }
        let v: Value =
            serde_json::from_slice(&body(r).await?).map_err(|_| anyhow!("{name} gave an answer that can't be read."))?;
        if v["status"] == false {
            let e = text(&v["error"]).to_lowercase();
            if e.contains("find") || e.contains("no result") {
                return Ok(vec![]);
            }
            return Err(self.refused("subdl", name, if e.contains("key") { 401 } else { 400 }));
        }
        let first = &v["results"][0];
        let one = |x: &Value| {
            let id = x["url"].as_str()?;
            let clean = id.starts_with("/subtitle/") && id.ends_with(".zip") && !id.contains("..");
            if !clean || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b)) {
                return None;
            }
            let code = x["language"].as_str().or(x["lang"].as_str())?.to_lowercase().replace("br_pt", "pt");
            let pack = x["full_season"] == true;
            let (a, b) = (num(&x["episode_from"]), num(&x["episode_end"]));
            // A pack counts as this episode when it covers it.
            let covers = matches!((m.episode, a, b), (Some(e), Some(a), Some(b)) if a < b && (a..=b).contains(&e));
            Some(Hit {
                from: "subdl",
                id: id.into(),
                lang: media::normalize_lang(&code),
                release: Some(text(&x["release_name"])).filter(|r| !r.is_empty()).unwrap_or_else(|| text(&x["name"])),
                format: "srt".into(),
                hearing: x["hi"] == true,
                machine: false,
                trusted: false,
                foreign: false,
                exact: false,
                downloads: 0,
                fps: x["fps"].as_f64().or_else(|| x["fps"].as_str()?.parse().ok()).filter(|f| *f > 1.0),
                season: num(&x["season"]),
                episode: if pack || covers { m.episode } else { num(&x["episode"]) },
                year: num(&first["year"]),
                title: text(&first["name"]),
                score: if pack || covers { -5.0 } else { 0.0 },
            })
        };
        Ok(v["subtitles"].as_array().into_iter().flatten().filter_map(one).collect())
    }
    pub(crate) async fn find_call(self: &Arc<Self>, method: &str, v: Value) -> Result<Value> {
        match method {
            // Keys go in and are never read back out.
            "subs.find.state" => Ok(json!({"open": self.find_key("open").is_some(), "subdl": self.find_key("subdl").is_some()})),
            "subs.find.key" => {
                #[derive(Deserialize)]
                struct A {
                    from: String,
                    key: Option<String>,
                }
                let a: A = crate::arg(v)?;
                if a.from != "open" && a.from != "subdl" {
                    bail!("Unknown service.");
                }
                let slot = format!("find-{}", a.from);
                let k = a.key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
                if k.as_ref().is_some_and(|k| k.len() > 200 || !k.bytes().all(|b| b.is_ascii_graphic())) {
                    bail!("That doesn't look like a key.");
                }
                let old = self.store.secret(&slot);
                self.store.set_secret(&slot, k.as_deref())?;
                if k.is_some() {
                    // Tried on a film everybody has, before it is kept.
                    let m = Media { title: "The Matrix".into(), year: Some(1999), ..Default::default() };
                    let en = ["en".to_string()];
                    let r = if a.from == "open" {
                        self.find_open(&m, &en, &m.title, None).await
                    } else {
                        self.find_subdl(&m, &en, &m.title).await
                    };
                    if let Err(e) = r {
                        self.store.set_secret(&slot, old.as_deref())?;
                        return Err(e);
                    }
                }
                self.finder.seen.lock().clear();
                self.emit(json!({"t": "settings"}));
                Ok(json!({}))
            }
            "subs.find" => {
                #[derive(Deserialize)]
                struct A {
                    media: String,
                    langs: Vec<String>,
                    #[serde(default)]
                    title: String,
                }
                let mut a: A = crate::arg(v)?;
                a.langs.retain(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()));
                a.langs.truncate(6);
                if a.langs.is_empty() {
                    bail!("Choose at least one language.");
                }
                self.find(&a.media, &a.langs, a.title.trim()).await
            }
            "subs.find.get" => {
                #[derive(Deserialize)]
                struct A {
                    from: String,
                    id: String,
                    media: String,
                }
                let a: A = crate::arg(v)?;
                // Only something that was found. The interface can't ask for other addresses.
                let hit = self.finder.seen.lock().values().flat_map(|x| &x.1).find(|h| h.from == a.from && h.id == a.id).cloned();
                let h = hit.ok_or_else(|| anyhow!("Search again first."))?;
                let m = self.find_media(&a.media).await?;
                Ok(json!({"path": self.find_get(&h, &m).await?, "lang": h.lang}))
            }
            _ => bail!("Unknown method {method}."),
        }
    }
    async fn find_media(&self, id: &str) -> Result<Media> {
        Ok(serde_json::from_value(self.link()?.call("media.get", json!({"id": id})).await?)?)
    }
    async fn find(self: &Arc<Self>, media: &str, langs: &[String], title: &str) -> Result<Value> {
        let m = self.find_media(media).await?;
        let title: String = if title.is_empty() { m.title.clone() } else { title.chars().take(200).collect() };
        let has = |k| self.find_key(k).is_some();
        let (open, subdl) = (has("open"), has("subdl"));
        if !open && !subdl {
            bail!("Add a free key for OpenSubtitles or SubDL first, in Settings under Subtitles.");
        }
        let q = format!("{media} {} {title}", langs.join(","));
        let old = self.finder.seen.lock().get(&q).filter(|x| x.0.elapsed() < KEEP).map(|x| x.1.clone());
        let (mut notes, mut all) = (vec![], old.unwrap_or_default());
        if all.is_empty() {
            let sum = match self
                .store
                .file(&m.hash)
                .map(|f| f.path)
                .or_else(|| self.store.linked(&m.hash).filter(|l| l.2).map(|l| l.0))
            {
                Some(p) => tokio::task::spawn_blocking(move || checksum(&p)).await?,
                None => None,
            };
            let (a, b) =
                tokio::join!(async { if open { self.find_open(&m, langs, &title, sum).await } else { Ok(vec![]) } }, async {
                    if subdl { self.find_subdl(&m, langs, &title).await } else { Ok(vec![]) }
                },);
            // One service being down doesn't hide what the other found.
            for r in [a, b] {
                match r {
                    Ok(l) => all.extend(l),
                    Err(e) => notes.push(e.to_string()),
                }
            }
            all.retain(|h| langs.contains(&h.lang));
            all.retain_mut(|h| score(&m, h).map(|s| h.score += s).is_some());
            all.sort_by(|a, b| b.score.total_cmp(&a.score));
            let mut dup = HashSet::new();
            all.retain(|h| dup.insert((h.from, h.id.clone())));
            all.truncate(60);
            if !all.is_empty() && notes.is_empty() {
                let mut s = self.finder.seen.lock();
                s.retain(|_, x| x.0.elapsed() < KEEP);
                s.insert(q, (Instant::now(), all.clone()));
            } else if !all.is_empty() {
                // Incomplete: usable now, but asked again next time.
                self.finder.seen.lock().insert(format!("{q} partly"), (Instant::now(), all.clone()));
            }
        }
        let rate = |s: f64| {
            if s >= 140.0 {
                "exact"
            } else if s >= 75.0 {
                "likely"
            } else {
                "maybe"
            }
        };
        let list: Vec<Value> = all
            .iter()
            .map(|h| {
                json!({"from": h.from, "id": h.id, "lang": h.lang, "release": h.release, "format": h.format, "hearing": h.hearing, "machine": h.machine,
                    "trusted": h.trusted, "foreign": h.foreign, "downloads": h.downloads, "fps": h.fps, "fit": if h.exact { "exact" } else { rate(h.score.min(139.0)) }})
            })
            .collect();
        Ok(json!({"title": title, "notes": notes, "list": list}))
    }
    /// Fetches one file, or takes it from where an earlier fetch left it.
    async fn find_get(&self, h: &Hit, m: &Media) -> Result<PathBuf> {
        let dir = self.dirs.cache.join("found");
        std::fs::create_dir_all(&dir)?;
        let tag = &blake3::hash(format!("{} {} {:?}", h.from, h.id, m.episode).as_bytes()).to_hex()[..10];
        let name = crate::transfer::safe_name(&h.release.replace('.', " "));
        let name: String = name.chars().take(80).collect();
        let at = |ext: &str| dir.join(format!("{} {tag}.{ext}", name.trim()));
        if let Some(p) = ["srt", "ass", "ssa", "vtt"].iter().map(|e| at(e)).find(|p| p.exists()) {
            return Ok(p);
        }
        let web = afterlight_server::catalog::web();
        let (ext, b) = if h.from == "open" {
            let name = "OpenSubtitles";
            self.resting("open", name)?;
            let (key, base) = (self.find_key("open").context("Add your key first.")?, self.finder.open.lock().clone());
            let ask = json!({"file_id": h.id.parse::<u64>()?, "sub_format": "srt"});
            let r = web
                .post(format!("{base}/download"))
                .header("Api-Key", crate::net::private_header(&key).map_err(|_| anyhow!("Invalid request."))?)
                .header("accept", "application/json")
                .json(&ask)
                .send()
                .await;
            let r = r.map_err(|_| anyhow!("{name} can't be reached. Try again later."))?;
            if !r.status().is_success() {
                return Err(self.refused("open", name, r.status().as_u16()));
            }
            let v: Value =
                serde_json::from_slice(&body(r).await?).map_err(|_| anyhow!("{name} gave an answer that can't be read."))?;
            let link =
                reqwest::Url::parse(v["link"].as_str().unwrap_or("")).map_err(|_| anyhow!("{name} didn't give a file."))?;
            let theirs = link.scheme() == "https"
                && link.host_str().is_some_and(|d| d == "opensubtitles.com" || d.ends_with(".opensubtitles.com"));
            if !theirs && !base.starts_with("http://127.0.0.1") {
                bail!("{name} pointed somewhere else, so nothing was downloaded.");
            }
            let r = web
                .get(link)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|_| anyhow!("The download stopped. Try again."))?;
            (h.format.clone(), body(r).await?)
        } else {
            let base = self.finder.subdl_files.lock().clone();
            let r = web
                .get(format!("{base}{}", h.id))
                .send()
                .await
                .map_err(|_| anyhow!("SubDL can't be reached. Try again later."))?;
            if !r.status().is_success() {
                return Err(self.refused("subdl", "SubDL", r.status().as_u16()));
            }
            let (b, e) = (body(r).await?, m.episode);
            tokio::task::spawn_blocking(move || unpack(&b, e)).await??
        };
        let p = at(&ext);
        crate::subgen::atomic_write(&p, &b)?;
        // Whatever it calls itself, it has to read as subtitles.
        if let Err(e) = self.read_sub_file(&p).await {
            let _ = std::fs::remove_file(&p);
            return Err(e);
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn film() -> Media {
        Media {
            title: "The Salt Road".into(),
            year: Some(2021),
            name: "The.Salt.Road.2021.1080p.BluRay.x264-DUNE.mkv".into(),
            ..Default::default()
        }
    }
    fn hit(release: &str) -> Hit {
        Hit {
            from: "open",
            id: "1".into(),
            lang: "ar".into(),
            release: release.into(),
            format: "srt".into(),
            hearing: false,
            machine: false,
            trusted: false,
            foreign: false,
            exact: false,
            downloads: 100,
            fps: None,
            season: None,
            episode: None,
            year: Some(2021),
            title: "The Salt Road".into(),
            score: 0.0,
        }
    }
    #[test]
    fn the_best_fit_comes_first() {
        let m = film();
        let s = |h: Hit| score(&m, &h);
        let same = s(hit("The.Salt.Road.2021.1080p.BluRay.x264-DUNE")).unwrap();
        let source = s(hit("The.Salt.Road.2021.720p.BluRay.x264-OTHER")).unwrap();
        let other = s(hit("The.Salt.Road.2021.WEB-DL.AMZN")).unwrap();
        assert!(same > source && source > other, "subtitle matches should rank by release fit");
        assert!(s(Hit { exact: true, ..hit("whatever") }).unwrap() > same);
        assert!(s(Hit { machine: true, ..hit("The.Salt.Road.2021.1080p.BluRay.x264-DUNE") }).unwrap() < other);
        assert!(s(hit("The.Salt.Road.2021.EXTENDED.BluRay")).unwrap() < source, "another cut");
        assert!(s(Hit { year: Some(1998), ..hit("x") }).is_none(), "another film of that name");
        assert!(s(Hit { episode: Some(3), ..hit("x") }).is_none(), "an episode of something");
        let ep = Media { season: Some(1), episode: Some(2), year: None, ..film() };
        assert!(score(&ep, &Hit { season: Some(1), episode: Some(3), ..hit("x") }).is_none());
        assert!(score(&ep, &Hit { season: Some(1), episode: Some(2), ..hit("x") }).is_some());
    }
    #[test]
    fn archives_are_opened_with_care() {
        let pack = |files: &[(&str, &[u8])]| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            for (n, b) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b).unwrap();
            }
            z.finish().unwrap().into_inner()
        };
        let season =
            pack(&[("../../S01E01.srt", b"one"), ("a/S01E02.srt", b"two"), ("S01E03.srt", b"three"), ("readme.exe", b"no")]);
        assert_eq!(unpack(&season, Some(2)).unwrap(), ("srt".into(), b"two".to_vec()));
        assert!(unpack(&season, Some(9)).is_err());
        assert!(unpack(&pack(&[("setup.exe", b"MZ")]), None).is_err());
        assert!(unpack(b"not a zip", None).is_err());
        // A few kilobytes that would grow to far more than any subtitles.
        assert!(unpack(&pack(&[("big.srt", &vec![b'a'; MOST + 10])]), None).is_err());
    }
    #[test]
    fn the_checksum_is_theirs() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        // Zeros add nothing, so what is left is the size.
        std::fs::write(&p, vec![0u8; 200_000]).unwrap();
        assert_eq!(checksum(&p).unwrap(), format!("{:016x}", 200_000));
        std::fs::write(&p, b"small").unwrap();
        assert!(checksum(&p).is_none());
    }
}
