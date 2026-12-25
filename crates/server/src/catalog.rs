//! Looking up films, series and anime. Movies and TV come from TMDB, which needs the host's own free key;
//! Kitsu adds anime without one. Only the host's PC talks to them, so friends never see the key, and
//! answers are kept for a while so a busy evening doesn't ask the same thing twice.
use crate::{
    ApiError, App, R, auth, library,
    rpc::{de, js, media_room, need, picture, role, text},
};
use afterlight_protocol::*;
use axum::http::StatusCode;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::Semaphore;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

pub struct Catalog {
    token: Mutex<Option<String>>,
    http: OnceLock<reqwest::Client>,
    /// At most this many questions at once, and none before the time a source asked us to wait for.
    slots: Semaphore,
    wait_until: Mutex<HashMap<Source, i64>>,
}
impl Default for Catalog {
    fn default() -> Self {
        Catalog {
            token: Mutex::new(std::env::var("AFTERLIGHT_TMDB_TOKEN").ok().filter(|t| !t.is_empty())),
            http: OnceLock::new(),
            slots: Semaphore::new(4),
            wait_until: Default::default(),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    Tmdb,
    Kitsu,
}
impl Source {
    fn name(self) -> &'static str {
        if self == Source::Tmdb { "TMDB" } else { "Kitsu" }
    }
    fn base(self) -> String {
        // The variables exist so tests can stand in for the real services.
        match self {
            Source::Tmdb => std::env::var("AFTERLIGHT_TMDB").unwrap_or_else(|_| "https://api.themoviedb.org/3".into()),
            Source::Kitsu => std::env::var("AFTERLIGHT_KITSU").unwrap_or_else(|_| "https://kitsu.app/api/edge".into()),
        }
    }
}
fn trouble(m: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, m.into())
}

/// For the few public web services the app talks to, with ordinary certificate checks. Rooms use pinned ones.
#[allow(deprecated)] // the same provider the server uses
pub fn web() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let tls = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(6))
        .user_agent(concat!("AfterlightCinema/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("static client settings")
}

impl Catalog {
    pub fn set_token(&self, t: Option<String>) {
        *self.token.lock() = t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    }
    pub fn has_token(&self) -> bool {
        self.token.lock().is_some()
    }
    fn http(&self) -> reqwest::Client {
        self.http.get_or_init(web).clone()
    }
    /// Asks TMDB whether a key works, before it is kept.
    pub async fn check_token(&self, t: &str) -> anyhow::Result<()> {
        let r = signed(self.http().get(format!("{}/authentication", Source::Tmdb.base())), t).send().await;
        match r.map(|r| r.status().as_u16()) {
            Ok(200) => Ok(()),
            Ok(401 | 403) => anyhow::bail!("TMDB didn't accept that key. Copy the API Read Access Token again."),
            Ok(s) => anyhow::bail!("TMDB answered with error {s}. Try again later."),
            Err(_) => anyhow::bail!("Afterlight couldn't reach TMDB. Check your connection and try again."),
        }
    }
}
/// TMDB issues a long token for headers and a short key for the address. Either works here.
fn signed(r: reqwest::RequestBuilder, t: &str) -> reqwest::RequestBuilder {
    if t.len() == 32 { r.query(&[("api_key", t)]) } else { r.bearer_auth(t) }
}

fn cached(app: &App, k: &str) -> Option<(Value, i64)> {
    let c = app.db.lock();
    let r: Option<(String, i64)> = c
        .prepare_cached("SELECT body,at FROM catalog_cache WHERE url=?")
        .ok()?
        .query_row([k], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok();
    r.and_then(|(b, at)| Some((serde_json::from_str(&b).ok()?, at)))
}
/// A fresh copy if we have one, else the source, else an old copy: stale lists beat an error page.
async fn fetch(app: &App, s: Source, path: &str, keep: i64) -> R<Value> {
    let url = format!("{}{path}", s.base());
    let old = cached(app, &url);
    if let Some((v, at)) = &old
        && now_ms() - at < keep
    {
        return Ok(v.clone());
    }
    match ask(app, s, &url).await {
        Ok(v) => {
            let c = app.db.lock();
            c.execute("INSERT OR REPLACE INTO catalog_cache VALUES(?,?,?)", params![url, v.to_string(), now_ms()])?;
            Ok(v)
        }
        Err(e) => old.map(|o| o.0).ok_or(e),
    }
}
async fn ask(app: &App, s: Source, url: &str) -> R<Value> {
    let cat = &app.catalog;
    let token = cat.token.lock().clone();
    if s == Source::Tmdb && token.is_none() {
        return Err(trouble("Movies and TV need a TMDB key. The host can add one in Settings, under Ratings."));
    }
    let _slot = cat.slots.acquire().await.map_err(|_| trouble("The host is shutting down."))?;
    for attempt in 0..2 {
        let wait = cat.wait_until.lock().get(&s).copied().unwrap_or(0) - now_ms();
        if wait > 6000 {
            break;
        }
        if wait > 0 {
            tokio::time::sleep(Duration::from_millis(wait as u64)).await;
        }
        let r = cat.http().get(url);
        let r = match (&token, s) {
            (Some(t), Source::Tmdb) => signed(r, t),
            _ => r.header("Accept", "application/vnd.api+json"),
        };
        match r.send().await {
            Ok(r) if r.status().is_success() => {
                return r.json().await.map_err(|_| trouble(format!("{} sent something unreadable.", s.name())));
            }
            Ok(r) if r.status() == StatusCode::TOO_MANY_REQUESTS => {
                let secs = r.headers().get("retry-after").and_then(|x| x.to_str().ok()?.parse::<i64>().ok()).unwrap_or(2);
                cat.wait_until.lock().insert(s, now_ms() + secs.clamp(1, 300) * 1000);
            }
            Ok(r) if matches!(r.status().as_u16(), 401 | 403) && s == Source::Tmdb => {
                return Err(trouble("TMDB didn't accept the host's key. The host can replace it in Settings, under Ratings."));
            }
            Ok(r) if r.status() == StatusCode::NOT_FOUND => {
                return Err(ApiError(StatusCode::NOT_FOUND, "That title no longer exists.".into()));
            }
            Ok(r) => {
                tracing::warn!("{} answered {}", s.name(), r.status());
                if attempt == 1 || r.status().is_client_error() {
                    return Err(trouble(format!("{} is having problems. Try again later.", s.name())));
                }
            }
            // The address may hold a key, so only the kind of failure is logged.
            Err(e) => {
                tracing::warn!("{} unreachable: timeout={} connect={}", s.name(), e.is_timeout(), e.is_connect());
                if attempt == 1 || e.is_connect() {
                    return Err(trouble(format!("The host's PC couldn't reach {}.", s.name())));
                }
            }
        }
    }
    Err(trouble(format!("{} is busy. Try again in a minute.", s.name())))
}
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

// ── Reading the sources ───────────────────────────────────────────────────────
pub(crate) fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn year(s: &Value) -> Option<u32> {
    s.as_str()?.get(..4)?.parse().ok()
}
fn st(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn some(s: String) -> Option<String> {
    Some(s).filter(|s| !s.is_empty())
}
fn num(v: &Value) -> Option<u32> {
    v.as_u64().filter(|n| *n > 0).map(|n| n as u32)
}
/// One vocabulary for both sources, so "Sci-Fi & Fantasy" and "Science Fiction" land together.
fn genre(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names {
        for p in n.split(" & ") {
            let p = match p {
                "Science Fiction" => "Sci-Fi",
                "Film" | "" => continue,
                p => p,
            };
            if !out.iter().any(|x| x == p) {
                out.push(p.into());
            }
        }
    }
    out.truncate(8);
    out
}
fn tmdb_genre(id: u64) -> &'static str {
    match id {
        28 => "Action",
        12 => "Adventure",
        16 => "Animation",
        35 => "Comedy",
        80 => "Crime",
        99 => "Documentary",
        18 => "Drama",
        10751 => "Family",
        14 => "Fantasy",
        36 => "History",
        27 => "Horror",
        10402 => "Music",
        9648 => "Mystery",
        10749 => "Romance",
        878 => "Sci-Fi",
        53 => "Thriller",
        10752 => "War",
        37 => "Western",
        10759 => "Action & Adventure",
        10762 => "Kids",
        10763 => "News",
        10764 => "Reality",
        10765 => "Sci-Fi & Fantasy",
        10766 => "Soap",
        10767 => "Talk",
        10768 => "War & Politics",
        _ => "",
    }
}
/// TMDB pictures are kept as `tmdb:/file.jpg`; the interface asks for the size it needs.
fn tmdb_pic(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (s.starts_with('/')
        && s.len() < 80
        && s[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-'))
    .then(|| format!("tmdb:{s}"))
}
fn kitsu_pic(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    ["https://media.kitsu.app/", "https://media.kitsu.io/"].iter().any(|p| s.starts_with(p)).then(|| s.to_string())
}
fn tmdb_card(v: &Value, series: bool) -> Option<Card> {
    let title = some(st(&v[if series { "name" } else { "title" }]))?;
    let ids: Vec<u64> = match v["genre_ids"].as_array() {
        Some(a) => a.iter().filter_map(Value::as_u64).collect(),
        None => v["genres"].as_array().into_iter().flatten().filter_map(|g| g["id"].as_u64()).collect(),
    };
    // Japanese animation is what people here mean by anime, whichever source it came from.
    let anime = ids.contains(&16) && v["original_language"] == "ja";
    Some(Card {
        key: format!("tmdb-{}:{}", if series { "tv" } else { "movie" }, v["id"].as_u64()?),
        kind: if anime {
            "anime"
        } else if series {
            "tv"
        } else {
            "movie"
        }
        .into(),
        series,
        title,
        original: st(&v[if series { "original_name" } else { "original_title" }]),
        year: year(&v[if series { "first_air_date" } else { "release_date" }]),
        poster: tmdb_pic(&v["poster_path"]),
        backdrop: tmdb_pic(&v["backdrop_path"]),
        overview: st(&v["overview"]),
        genres: genre(ids.into_iter().map(|i| tmdb_genre(i).to_string())),
        score: v["vote_average"].as_f64().filter(|_| v["vote_count"].as_u64().unwrap_or(0) >= 5),
        ..Default::default()
    })
}
fn tmdb_list(v: &Value, series: Option<bool>) -> Vec<Card> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["adult"] != true)
        .filter_map(|x| {
            let s = match (series, x["media_type"].as_str()) {
                (Some(s), _) => s,
                (_, Some("tv")) => true,
                (_, Some("movie")) => false,
                _ => return None,
            };
            tmdb_card(x, s)
        })
        .collect()
}
fn kitsu_card(v: &Value, included: &Value) -> Option<Card> {
    let a = &v["attributes"];
    if a["nsfw"] == true || a["ageRating"] == "R18" {
        return None;
    }
    let t = &a["titles"];
    let title = [&t["en"], &t["en_us"], &a["canonicalTitle"], &t["en_jp"]].into_iter().find_map(|x| some(st(x)))?;
    let wanted: Vec<&str> =
        v["relationships"]["genres"]["data"].as_array().into_iter().flatten().filter_map(|g| g["id"].as_str()).collect();
    let names = included
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["type"] == "genres" && g["id"].as_str().is_some_and(|i| wanted.contains(&i)))
        .map(|g| st(&g["attributes"]["name"]));
    Some(Card {
        key: format!("kitsu:{}", v["id"].as_str()?),
        kind: "anime".into(),
        series: !(a["subtype"] == "movie" || (a["subtype"] == "special" && a["episodeCount"] == 1)),
        title,
        original: some(st(&t["ja_jp"])).unwrap_or_else(|| st(&t["en_jp"])),
        year: year(&a["startDate"]),
        poster: kitsu_pic(&a["posterImage"]["medium"]).or_else(|| kitsu_pic(&a["posterImage"]["original"])),
        backdrop: kitsu_pic(&a["coverImage"]["large"]).or_else(|| kitsu_pic(&a["coverImage"]["original"])),
        overview: st(&a["synopsis"]),
        genres: genre(names),
        score: a["averageRating"].as_str().and_then(|s| s.parse::<f64>().ok()).map(|x| x / 10.0),
        ..Default::default()
    })
}
fn kitsu_list(v: &Value) -> Vec<Card> {
    v["data"].as_array().into_iter().flatten().filter_map(|x| kitsu_card(x, &v["included"])).collect()
}
fn same(a: &Card, b: &Card) -> bool {
    if a.key == b.key {
        return true;
    }
    let near = match (a.year, b.year) {
        (Some(x), Some(y)) => x.abs_diff(y) <= 1,
        _ => false,
    };
    let names = |c: &Card| [norm(&c.title), norm(&c.original)];
    // Two titles within one source are different on purpose, however alike they look.
    a.key.split(':').next() != b.key.split(':').next()
        && a.kind == b.kind
        && a.series == b.series
        && near
        && names(a).iter().any(|x| !x.is_empty() && names(b).contains(x))
}
fn merge(lists: Vec<Vec<Card>>) -> Vec<Card> {
    let mut out: Vec<Card> = vec![];
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    for _ in 0..longest {
        for l in &mut lists {
            let Some(c) = l.next() else { continue };
            match out.iter_mut().find(|o| same(o, &c)) {
                // TMDB's copy brings cast, recommendations and larger pictures.
                Some(o) if o.key.starts_with("kitsu") => *o = c,
                Some(_) => {}
                None => out.push(c),
            }
        }
    }
    out
}

async fn details(app: &App, key: &str) -> R<(TitleInfo, Vec<String>)> {
    let (src, id) = key.split_once(':').ok_or_else(ApiError::hidden)?;
    if id.is_empty() || id.len() > 12 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::hidden());
    }
    let mut ids = vec![key.to_string()];
    let people = |v: &Value, role: &str, n: usize| -> Vec<Person> {
        v.as_array()
            .into_iter()
            .flatten()
            .take(n)
            .map(|p| Person { name: st(&p["name"]), role: st(&p[role]), photo: tmdb_pic(&p["profile_path"]) })
            .collect()
    };
    let t = match src {
        "tmdb-movie" | "tmdb-tv" => {
            let series = src == "tmdb-tv";
            let v = fetch(
                app,
                Source::Tmdb,
                &format!(
                    "/{}/{id}?append_to_response=credits,recommendations,similar,external_ids",
                    if series { "tv" } else { "movie" }
                ),
                7 * DAY,
            )
            .await?;
            let card = tmdb_card(&v, series).ok_or_else(ApiError::hidden)?;
            if let Some(i) = v["external_ids"]["imdb_id"].as_str().filter(|s| !s.is_empty()) {
                ids.push(format!("imdb:{i}"));
            }
            let makers = if series {
                people(&v["created_by"], "", 3).into_iter().map(|p| Person { role: "Creator".into(), ..p }).collect()
            } else {
                v["credits"]["crew"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["job"] == "Director")
                    .take(3)
                    .map(|p| Person { name: st(&p["name"]), role: "Director".into(), photo: tmdb_pic(&p["profile_path"]) })
                    .collect()
            };
            let recommended = tmdb_list(&v["recommendations"], Some(series));
            let related: Vec<Card> = tmdb_list(&v["similar"], Some(series))
                .into_iter()
                .filter(|c| c.poster.is_some() && !recommended.iter().any(|r| r.key == c.key))
                .take(20)
                .collect();
            TitleInfo {
                released: some(st(&v[if series { "first_air_date" } else { "release_date" }])),
                runtime: num(&v["runtime"]).or_else(|| num(&v["episode_run_time"][0])),
                seasons: num(&v["number_of_seasons"]),
                episodes: num(&v["number_of_episodes"]),
                language: st(&v["original_language"]),
                status: st(&v["status"]),
                cast: people(&v["credits"]["cast"], "character", 14),
                makers,
                link: Some(format!("https://www.themoviedb.org/{}/{id}", if series { "tv" } else { "movie" })),
                related,
                recommended,
                card,
                ..Default::default()
            }
        }
        "kitsu" => {
            let v = fetch(
                app,
                Source::Kitsu,
                &format!("/anime/{id}?include=genres,mappings,mediaRelationships.destination"),
                7 * DAY,
            )
            .await?;
            let (d, inc) = (&v["data"], &v["included"]);
            let a = &d["attributes"];
            for m in inc.as_array().into_iter().flatten().filter(|m| m["type"] == "mappings") {
                if m["attributes"]["externalSite"] == "myanimelist/anime"
                    && let Some(x) = m["attributes"]["externalId"].as_str()
                {
                    ids.push(format!("mal:{x}"));
                }
            }
            let card = kitsu_card(d, inc).ok_or_else(ApiError::hidden)?;
            let related = inc
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x["type"] == "anime")
                .filter_map(|x| kitsu_card(x, inc))
                .take(20)
                .collect();
            TitleInfo {
                released: some(st(&a["startDate"])),
                runtime: num(&a["episodeLength"]),
                episodes: num(&a["episodeCount"]).filter(|_| card.series),
                language: "ja".into(),
                status: match a["status"].as_str() {
                    Some("current") => "Airing".into(),
                    Some("finished") => "Finished".into(),
                    _ => "Not yet released".into(),
                },
                link: a["slug"].as_str().map(|s| format!("https://kitsu.app/anime/{s}")),
                related,
                card,
                ..Default::default()
            }
        }
        _ => return Err(ApiError::hidden()),
    };
    Ok((t, ids))
}
/// Keeps a title, joining it to one we already have when the two sources describe the same thing.
fn keep(c: &Connection, t: &TitleInfo, ids: &[String], made_by: Option<&str>) -> R<String> {
    let k = &t.card;
    let source = k.key.split([':', '-']).next().unwrap_or("").to_string();
    let mut id: Option<String> = None;
    for x in ids {
        id = id.or(library::title_of(c, x)?);
    }
    if id.is_none() && k.kind == "anime" {
        let (a, b) = (norm(&k.title), norm(&k.original));
        id = c
            .query_row(
                "SELECT id FROM titles WHERE kind='anime' AND series=?1 AND source<>?2 AND source<>'local' AND abs(year-?3)<=1 \
                 AND (norm IN (?4,?5) OR (norm_original<>'' AND norm_original IN (?4,?5))) LIMIT 1",
                params![k.series, source, k.year, a, b],
                |r| r.get(0),
            )
            .optional()?;
    }
    let same_source: bool = match &id {
        Some(i) => c.query_row("SELECT source=? FROM titles WHERE id=?", [&source, i], |r| r.get(0))?,
        None => true,
    };
    let id = id.unwrap_or_else(auth::random_id);
    if same_source {
        c.execute("INSERT INTO titles(id,kind,series,title,norm,norm_original,year,runtime,genres,source,made_by,doc,fetched) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13) \
            ON CONFLICT(id) DO UPDATE SET kind=?2,series=?3,title=?4,norm=?5,norm_original=?6,year=?7,runtime=?8,genres=?9,doc=?12,fetched=?13",
            params![id, k.kind, k.series, k.title, norm(&k.title), norm(&k.original), k.year, t.runtime, serde_json::to_string(&k.genres).unwrap(), source, made_by, serde_json::to_string(t).unwrap(), now_ms()])?;
    }
    for x in ids {
        c.execute("INSERT OR IGNORE INTO title_ids VALUES(?,?)", [x, &id])?;
    }
    Ok(id)
}
fn stored(c: &Connection, id: &str) -> R<(TitleInfo, i64)> {
    let (d, at): (String, i64) =
        c.query_row("SELECT doc,fetched FROM titles WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((serde_json::from_str(&d).unwrap_or_default(), at))
}
/// Titles typed in by hand belong to whoever added them, and to those allowed to see an entry that uses them.
fn may_see(c: &Connection, me: &str, id: &str) -> R<bool> {
    Ok(c.query_row(
        &format!("SELECT source<>'local' OR made_by=?1 OR EXISTS(SELECT 1 FROM library l WHERE l.title=titles.id AND {}) FROM titles WHERE id=?2", library::VISIBLE),
        [me, id],
        |r| r.get(0),
    )?)
}
/// The stored id for a key, asking its source the first time it's used.
async fn ensure(app: &App, me: &str, key: &str, refresh: bool) -> R<String> {
    let have = {
        let c = app.db.lock();
        match library::title_of(&c, key)? {
            Some(id) if !may_see(&c, me, &id)? => return Err(ApiError::hidden()),
            Some(id) => {
                let (t, at) = stored(&c, &id)?;
                let stale = refresh && !t.card.key.starts_with("local:") && now_ms() - at > 14 * DAY;
                Some((id, t.card.key, stale))
            }
            None => None,
        }
    };
    match have {
        Some((id, _, false)) => Ok(id),
        // An old description is better than none when the source can't be reached.
        Some((id, k, true)) => {
            if let Ok((t, ids)) = details(app, &k).await {
                keep(&app.db.lock(), &t, &ids, None)?;
            }
            Ok(id)
        }
        None => {
            let (t, ids) = details(app, key).await?;
            keep(&app.db.lock(), &t, &ids, None)
        }
    }
}

// ── Lists ─────────────────────────────────────────────────────────────────────
const ANIME: &str = "with_genres=16&with_original_language=ja";
const SHOWS: &str = "without_genres=10763,10764,10766,10767";
/// What a shelf asks TMDB for. The flag says whether results are series; `None` means each says for itself.
fn shelf_paths(id: &str, kind: &str) -> Vec<(String, Option<bool>)> {
    let t = library::today();
    let (now, recent) = (library::day_string(t), library::day_string(t - 60));
    let film = |q: String| (format!("/discover/movie?include_adult=false&{q}"), Some(false));
    let show = |q: String| (format!("/discover/tv?include_adult=false&{q}"), Some(true));
    let pop = "sort_by=popularity.desc";
    let v = match (id, kind) {
        ("trending", "") => vec![("/trending/all/week?".into(), None)],
        ("trending", "movie") => vec![("/trending/movie/week?".into(), Some(false))],
        ("trending", "tv") => vec![("/trending/tv/week?".into(), Some(true))],
        ("trending", "anime") => vec![show(format!("{ANIME}&{pop}&air_date.gte={recent}&air_date.lte={now}"))],
        ("popular", "movie") => vec![("/movie/popular?".into(), Some(false))],
        ("popular", "tv") => vec![show(format!("{SHOWS}&{pop}&vote_count.gte=50"))],
        ("popular", "anime") => vec![show(format!("{ANIME}&{pop}")), film(format!("{ANIME}&{pop}"))],
        ("top", "movie") => vec![("/movie/top_rated?".into(), Some(false))],
        ("top", "tv") => vec![("/tv/top_rated?".into(), Some(true))],
        ("top", "anime") => {
            let q = format!("{ANIME}&sort_by=vote_average.desc&vote_count.gte=400");
            vec![show(q.clone()), film(q)]
        }
        ("top", _) => vec![("/movie/top_rated?".into(), Some(false)), ("/tv/top_rated?".into(), Some(true))],
        ("recent", k) => {
            let f = film(format!("{pop}&primary_release_date.gte={recent}&primary_release_date.lte={now}"));
            let s = show(format!("{SHOWS}&{pop}&first_air_date.gte={recent}&first_air_date.lte={now}"));
            match k {
                "movie" => vec![f],
                "tv" => vec![s],
                "anime" => vec![show(format!(
                    "{ANIME}&{pop}&first_air_date.gte={}&first_air_date.lte={now}",
                    library::day_string(t - 120)
                ))],
                _ => vec![f, s],
            }
        }
        ("korean", _) => vec![show(format!("{SHOWS}&{pop}&with_original_language=ko&vote_count.gte=20"))],
        ("arabic", "movie") => vec![film(format!("{pop}&with_original_language=ar"))],
        ("arabic", "tv") => vec![show(format!("{pop}&with_original_language=ar"))],
        ("arabic", _) => vec![film(format!("{pop}&with_original_language=ar")), show(format!("{pop}&with_original_language=ar"))],
        ("documentary", _) => vec![film(format!("{pop}&with_genres=99&vote_count.gte=20"))],
        ("miniseries", _) => vec![show(format!("{SHOWS}&{pop}&with_type=2"))],
        ("animated", _) => vec![film(format!("{pop}&with_genres=16"))],
        _ => vec![],
    };
    // Films in the cinema and shows on air mix anime in; the filters keep each row to its own kind.
    v.into_iter().map(|(p, s)| (p.trim_end_matches('?').to_string(), s)).collect()
}
fn kitsu_shelf(id: &str, page: u32) -> Option<String> {
    let q = match id {
        "trending" if page == 1 => return Some("/trending/anime?limit=20".into()),
        "trending" => "filter[status]=current&sort=-userCount".to_string(),
        "popular" => "sort=-userCount".to_string(),
        "top" => "sort=ratingRank".to_string(),
        "recent" => "filter[status]=current&sort=-startDate".to_string(),
        _ => return None,
    };
    Some(format!("/anime?{q}&page[limit]=20&page[offset]={}&include=genres", (page - 1) * 20))
}
struct Found {
    cards: Vec<Card>,
    more: bool,
    notes: Vec<String>,
}
type Answer<'a> = std::pin::Pin<Box<dyn Future<Output = R<(Vec<Card>, bool)>> + Send + 'a>>;
async fn gather(app: &App, tmdb: Vec<(String, Option<bool>)>, kitsu: Option<String>, page: u32, keep: i64) -> R<Found> {
    let mut jobs: Vec<Answer> = vec![];
    for (p, series) in tmdb {
        jobs.push(Box::pin(async move {
            let j = if p.contains('?') { '&' } else { '?' };
            let v = fetch(app, Source::Tmdb, &format!("{p}{j}page={page}"), keep).await?;
            Ok((tmdb_list(&v, series), v["total_pages"].as_u64().unwrap_or(1).min(500) > u64::from(page)))
        }));
    }
    if let Some(p) = kitsu {
        jobs.push(Box::pin(async move {
            let v = fetch(app, Source::Kitsu, &p, keep).await?;
            Ok((kitsu_list(&v), v["links"]["next"].is_string() || p.starts_with("/trending")))
        }));
    }
    let (mut lists, mut more, mut notes, mut last) = (vec![], false, vec![], None);
    for r in futures_util::future::join_all(jobs).await {
        match r {
            Ok((c, m)) => {
                more |= m;
                lists.push(c);
            }
            Err(e) => {
                if !notes.contains(&e.1) {
                    notes.push(e.1.clone());
                }
                last = Some(e);
            }
        }
    }
    match last {
        Some(e) if lists.is_empty() => Err(e),
        _ => Ok(Found { cards: merge(lists), more, notes }),
    }
}
/// Built from what the reader rated highly and what those titles' own pages recommend.
fn for_you(c: &Connection, me: &str, kind: &str) -> R<Vec<Card>> {
    let mut q = c.prepare("SELECT t.doc FROM library l JOIN titles t ON t.id=l.title WHERE l.user=? AND (l.rating>=8 OR l.favorite) ORDER BY l.favorite DESC,l.rating DESC,l.changed DESC LIMIT 6")?;
    let docs: Vec<String> = q.query_map([me], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let lists = docs
        .iter()
        .filter_map(|d| serde_json::from_str::<TitleInfo>(d).ok())
        .map(|t| t.recommended.into_iter().filter(|k| k.poster.is_some() && (kind.is_empty() || k.kind == kind)).collect())
        .collect();
    let mut out = merge(lists);
    let mut seen = std::collections::HashSet::new();
    out.retain(|k| seen.insert(k.key.clone()));
    library::annotate(c, me, &mut out)?;
    out.retain(|k| k.mine.as_ref().is_none_or(|m| !m.watched));
    out.truncate(24);
    Ok(out)
}
fn local_matches(c: &Connection, me: &str, q: &str, kind: &str) -> R<Vec<Card>> {
    let like = format!("%{}%", norm(q));
    let mut s = c.prepare("SELECT id,doc FROM titles WHERE source='local' AND (norm LIKE ?1 OR norm_original LIKE ?1) AND (?2='' OR kind=?2) LIMIT 20")?;
    let rows: Vec<(String, String)> = s.query_map([&like, kind], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let mut out = vec![];
    for (id, d) in rows {
        if may_see(c, me, &id)? {
            out.extend(serde_json::from_str::<TitleInfo>(&d).ok().map(|t| t.card));
        }
    }
    Ok(out)
}
fn search_paths(q: &str, kind: &str) -> Vec<(String, Option<bool>)> {
    let e = enc(q);
    match kind {
        "movie" => vec![(format!("/search/movie?include_adult=false&query={e}"), Some(false))],
        "tv" => vec![(format!("/search/tv?include_adult=false&query={e}"), Some(true))],
        _ => vec![(format!("/search/multi?include_adult=false&query={e}"), None)],
    }
}
fn kitsu_search(q: &str, page: u32) -> String {
    format!("/anime?filter[text]={}&page[limit]=20&page[offset]={}&include=genres", enc(q), (page - 1) * 20)
}

/// Finds which title a shared file is. `sure` only when the name matches exactly and nothing else does.
async fn identify(app: &App, media: &str) -> R<(Vec<Card>, bool)> {
    let (title, year, series): (String, Option<u32>, bool) = app.db.lock().query_row(
        "SELECT title,year,season IS NOT NULL OR episode IS NOT NULL FROM media WHERE id=?",
        [media],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let kitsu = (series || !app.catalog.has_token()).then(|| kitsu_search(&title, 1));
    let f = gather(app, search_paths(&title, if series { "tv" } else { "movie" }), kitsu, 1, DAY).await?;
    let n = norm(&title);
    let exact = |c: &Card| norm(&c.title) == n || norm(&c.original) == n;
    let mut cards: Vec<Card> = f.cards.into_iter().filter(|c| c.series == series).collect();
    // Stable, so the source's own order decides between equals.
    cards.sort_by_key(|c| (!exact(c), year.is_some() && c.year != year));
    let hits = cards.iter().filter(|c| exact(c) && (year.is_none() || c.year == year)).count();
    let sure = hits == 1 && f.notes.is_empty();
    cards.truncate(8);
    Ok((cards, sure))
}
async fn link_of(app: &App, me: &str, media: &str) -> R<(Option<Card>, Vec<Card>)> {
    let known: Option<(Option<String>, i64)> = {
        let c = app.db.lock();
        role(&c, &media_room(&c, media)?, me)?;
        c.query_row("SELECT title,at FROM media_titles WHERE media=?", [media], |r| Ok((r.get(0)?, r.get(1)?))).optional()?
    };
    match known {
        Some((Some(t), _)) => return Ok((Some(stored(&app.db.lock(), &t)?.0.card), vec![])),
        // Looked recently and wasn't certain: offer the choices again without treating one as settled.
        Some((None, at)) if now_ms() - at < DAY => {
            return Ok((None, identify(app, media).await.map(|x| x.0).unwrap_or_default()));
        }
        _ => {}
    }
    let (cards, sure) = identify(app, media).await?;
    let id = match cards.first() {
        Some(k) if sure => Some(ensure(app, me, &k.key, false).await?),
        _ => None,
    };
    let c = app.db.lock();
    c.execute("INSERT OR REPLACE INTO media_titles VALUES(?,?,?)", params![media, id, now_ms()])?;
    c.execute("UPDATE plays SET title=? WHERE media=?", params![id, media])?;
    Ok(match id {
        Some(t) => (Some(stored(&c, &t)?.0.card), vec![]),
        None => (None, cards),
    })
}

pub(crate) async fn call(app: &App, me: &str, method: &str, v: Value) -> R<Value> {
    #[derive(Deserialize)]
    struct Key {
        key: String,
    }
    #[derive(Deserialize)]
    struct MediaArg {
        media: String,
    }
    let good_kind =
        |k: &str| if ["", "movie", "tv", "anime"].contains(&k) { Ok(()) } else { Err(ApiError::bad("Unknown category.")) };
    match method {
        "cat.status" => js(json!({"tmdb": app.catalog.has_token()})),
        "cat.search" => {
            #[derive(Deserialize)]
            struct A {
                q: String,
                #[serde(default)]
                kind: String,
                #[serde(default)]
                page: u32,
            }
            let a: A = de(v)?;
            good_kind(&a.kind)?;
            let (q, page) = (need(&a.q, 100, "Search")?, a.page.clamp(1, 50));
            let kitsu = matches!(a.kind.as_str(), "" | "anime").then(|| kitsu_search(&q, page));
            let local = if page == 1 { local_matches(&app.db.lock(), me, &q, &a.kind)? } else { vec![] };
            let mut f = match gather(app, search_paths(&q, &a.kind), kitsu, page, DAY).await {
                Ok(f) => f,
                Err(e) if !local.is_empty() => Found { cards: vec![], more: false, notes: vec![e.1] },
                Err(e) => return Err(e),
            };
            f.cards.retain(|c| a.kind.is_empty() || c.kind == a.kind);
            // Exact names first, whichever source found them; otherwise keep the sources' own order.
            let n = norm(&q);
            f.cards.sort_by_key(|c| norm(&c.title) != n && norm(&c.original) != n);
            let mut cards = local;
            cards.append(&mut f.cards);
            library::annotate(&app.db.lock(), me, &mut cards)?;
            js(json!({"items": cards, "more": f.more, "notes": f.notes}))
        }
        "cat.shelf" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
                #[serde(default)]
                kind: String,
                #[serde(default)]
                page: u32,
            }
            let a: A = de(v)?;
            good_kind(&a.kind)?;
            let page = a.page.clamp(1, 50);
            let f = match a.id.as_str() {
                "foryou" => Found { cards: for_you(&app.db.lock(), me, &a.kind)?, more: false, notes: vec![] },
                "friends" => {
                    let cards = library::popular_with_friends(&app.db.lock(), me, &a.kind, (page - 1) * 20)?;
                    Found { more: cards.len() == 20, cards, notes: vec![] }
                }
                id => {
                    let tmdb = app.catalog.has_token();
                    // Without a key, anime still works; with one, TMDB alone keeps rows consistent.
                    let kitsu = if !tmdb && matches!(a.kind.as_str(), "" | "anime") { kitsu_shelf(id, page) } else { None };
                    if !tmdb && kitsu.is_none() {
                        return js(
                            json!({"items": [], "more": false, "notes": ["Movies and TV need a TMDB key. The host can add one in Settings, under Ratings."]}),
                        );
                    }
                    let mut f = gather(app, if tmdb { shelf_paths(id, &a.kind) } else { vec![] }, kitsu, page, 6 * HOUR).await?;
                    f.cards.retain(|c| (a.kind.is_empty() || c.kind == a.kind) && c.poster.is_some());
                    f
                }
            };
            let mut cards = f.cards;
            library::annotate(&app.db.lock(), me, &mut cards)?;
            js(json!({"items": cards, "more": f.more, "notes": f.notes}))
        }
        "cat.title" => {
            let a: Key = de(v)?;
            let id = ensure(app, me, &a.key, true).await?;
            let c = app.db.lock();
            let mut t = stored(&c, &id)?.0;
            library::annotate(&c, me, std::slice::from_mut(&mut t.card))?;
            library::annotate(&c, me, &mut t.related)?;
            library::annotate(&c, me, &mut t.recommended)?;
            t.watches = library::watches(&c, me, &id)?;
            t.friends = library::friend_ratings(app, &c, me, &id)?;
            js(t)
        }
        "cat.add" => {
            #[derive(Deserialize)]
            struct A {
                title: String,
                kind: String,
                #[serde(default)]
                series: bool,
                year: Option<u32>,
                runtime: Option<u32>,
                #[serde(default)]
                overview: String,
                #[serde(default)]
                genres: Vec<String>,
                poster: Option<String>,
            }
            let a: A = de(v)?;
            if a.kind.is_empty() {
                return Err(ApiError::bad("Choose a type."));
            }
            good_kind(&a.kind)?;
            if a.year.is_some_and(|y| !(1870..=2100).contains(&y)) || a.runtime.is_some_and(|m| !(1..=2000).contains(&m)) {
                return Err(ApiError::bad("Check the year and length."));
            }
            let title = need(&a.title, 200, "Title")?;
            let c = app.db.lock();
            let twin: Option<String> = c
                .query_row(
                    "SELECT doc FROM titles WHERE source='local' AND made_by=? AND kind=? AND norm=? AND year IS ?",
                    params![me, a.kind, norm(&title), a.year],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(d) = twin {
                return js(serde_json::from_str::<TitleInfo>(&d).unwrap_or_default().card);
            }
            let mut genres = vec![];
            for g in a.genres.iter().take(6) {
                genres.push(need(g, 30, "Genre")?);
            }
            let card = Card {
                key: format!("local:{}", auth::random_id()),
                series: a.kind == "tv" || (a.kind == "anime" && a.series),
                kind: a.kind,
                title,
                year: a.year,
                overview: text(&a.overview, 2000, "Synopsis")?,
                genres,
                poster: picture(a.poster, 400_000)?,
                ..Default::default()
            };
            let t = TitleInfo { runtime: a.runtime, card, ..Default::default() };
            keep(&c, &t, std::slice::from_ref(&t.card.key), Some(me))?;
            js(t.card)
        }
        // Which catalog title a shared file is, for its artwork and for the rating prompt.
        "cat.media" => {
            let a: MediaArg = de(v)?;
            let (mut card, mut options) = match link_of(app, me, &a.media).await {
                Ok(x) => x,
                // Artwork is a bonus; without a key or a connection the film's own still is used.
                Err(e) if e.0 == StatusCode::BAD_GATEWAY => (None, vec![]),
                Err(e) => return Err(e),
            };
            let c = app.db.lock();
            library::annotate(&c, me, card.as_mut_slice())?;
            library::annotate(&c, me, &mut options)?;
            let asked: bool =
                c.query_row("SELECT count(*)>0 FROM rating_asked WHERE user=? AND media=?", [me, &a.media], |r| r.get(0))?;
            js(json!({"card": card, "options": options, "asked": asked}))
        }
        "cat.link" => {
            #[derive(Deserialize)]
            struct A {
                media: String,
                key: String,
            }
            let a: A = de(v)?;
            {
                let c = app.db.lock();
                role(&c, &media_room(&c, &a.media)?, me)?;
            }
            let id = ensure(app, me, &a.key, false).await?;
            let room = {
                let c = app.db.lock();
                c.execute("INSERT OR REPLACE INTO media_titles VALUES(?,?,?)", params![a.media, id, now_ms()])?;
                c.execute("UPDATE plays SET title=? WHERE media=?", params![id, a.media])?;
                media_room(&c, &a.media)?
            };
            app.changed(&room, "art");
            js(json!({}))
        }
        "cat.asked" => {
            let a: MediaArg = de(v)?;
            let c = app.db.lock();
            role(&c, &media_room(&c, &a.media)?, me)?;
            c.execute("INSERT OR IGNORE INTO rating_asked VALUES(?,?)", [me, &a.media])?;
            js(json!({}))
        }
        "lib.save" => {
            let k: Key = de(json!({"key": v["key"]}))?;
            let id = ensure(app, me, &k.key, false).await?;
            let (app, me) = (Arc::clone(app), me.to_string());
            tokio::task::spawn_blocking(move || library::save(&app, &me, &id, &v)).await.unwrap().and_then(js)
        }
        _ => Err(ApiError(StatusCode::NOT_FOUND, format!("Unknown method {method}."))),
    }
}

/// Lists are forgotten after a month and descriptions nobody uses after six.
pub(crate) fn cleanup(app: &App) {
    let c = app.db.lock();
    let now = now_ms();
    let _ = c.execute("DELETE FROM catalog_cache WHERE at<?", [now - 30 * DAY]);
    let _ =
        c.execute("DELETE FROM catalog_cache WHERE url NOT IN (SELECT url FROM catalog_cache ORDER BY at DESC LIMIT 2000)", []);
    let _ = c.execute("DELETE FROM titles WHERE fetched<? AND source<>'local' AND id NOT IN (SELECT title FROM library) AND id NOT IN (SELECT title FROM media_titles WHERE title IS NOT NULL) AND id NOT IN (SELECT title FROM plays WHERE title IS NOT NULL)", [now - 180 * DAY]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Inner, db, rpc};
    use axum::{Json, Router, extract::Query, http::Uri, routing::get};
    use std::sync::atomic::{AtomicU16, AtomicU32, Ordering::SeqCst};

    /// Both sources in one small server. `MODE` 0 works, 429 and 500 fail that way.
    static MODE: AtomicU16 = AtomicU16::new(0);
    static ASKED: AtomicU32 = AtomicU32::new(0);
    async fn sources() {
        let film = |id: u32, t: &str, y: u32| json!({"id": id, "title": t, "original_title": t, "release_date": format!("{y}-03-01"), "genre_ids": [878, 18], "genres": [{"id": 878, "name": "Science Fiction"}, {"id": 18, "name": "Drama"}], "original_language": "en", "poster_path": "/p.jpg", "backdrop_path": "/b.jpg", "vote_average": 7.5, "vote_count": 90, "overview": "o"});
        let show = json!({"id": 5, "name": "Paper Lanterns", "original_name": "紙灯籠", "first_air_date": "2020-04-01", "genre_ids": [16], "genres": [{"id": 16}], "original_language": "ja", "poster_path": "/l.jpg", "vote_average": 8.1, "vote_count": 50, "number_of_seasons": 1, "number_of_episodes": 12, "episode_run_time": [24], "created_by": [{"name": "A"}]});
        let kitsu = |id: &str, en: &str, ja: &str| json!({"id": id, "type": "anime", "attributes": {"titles": {"en": en, "ja_jp": ja}, "canonicalTitle": en, "startDate": "2020-04-02", "subtype": "TV", "averageRating": "82.10", "episodeCount": 12, "episodeLength": 24, "status": "finished", "slug": "x", "nsfw": false, "posterImage": {"medium": "https://media.kitsu.app/p.jpg"}}, "relationships": {"genres": {"data": [{"id": "1", "type": "genres"}]}}});
        let app = Router::new().fallback(get(move |uri: Uri, Query(q): Query<HashMap<String, String>>, h: axum::http::HeaderMap| {
            let (show, film) = (show.clone(), film);
            async move {
                ASKED.fetch_add(1, SeqCst);
                match MODE.load(SeqCst) {
                    429 => return Err((StatusCode::TOO_MANY_REQUESTS, [("retry-after", "60")])),
                    500 => return Err((StatusCode::INTERNAL_SERVER_ERROR, [("x", "")])),
                    _ => {}
                }
                let p = uri.path();
                if p.starts_with("/t/") && h.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer good") {
                    return Err((StatusCode::UNAUTHORIZED, [("x", "")]));
                }
                let typed = |mut v: Value, t: &str| { v["media_type"] = json!(t); v };
                Ok(Json(match p {
                    "/t/authentication" => json!({}),
                    "/t/search/multi" => json!({"total_pages": 3, "results": [typed(film(1, "Salt Road", 2021), "movie"), typed(show, "tv"), {"media_type": "person", "id": 7, "name": "X"}]}),
                    "/t/search/movie" if q["query"] == "Twice Told" => json!({"results": [film(3, "Twice Told", 1990), film(4, "Twice Told", 2015)]}),
                    "/t/search/movie" => json!({"results": [film(2, "Salt Road Returns", 2023), film(1, "Salt Road", 2021)]}),
                    "/t/search/tv" => json!({"results": [show]}),
                    "/t/movie/1" => { let mut f = film(1, "Salt Road", 2021); f["runtime"] = json!(120); f["external_ids"] = json!({"imdb_id": "tt1"}); f["credits"] = json!({"cast": [{"name": "C", "character": "R"}], "crew": [{"name": "D", "job": "Director"}, {"name": "E", "job": "Editor"}]}); f["recommendations"] = json!({"results": [film(2, "Salt Road Returns", 2023)]}); f }
                    "/t/movie/2" => film(2, "Salt Road Returns", 2023),
                    "/t/movie/3" => film(3, "Twice Told", 1990),
                    "/t/tv/5" => show,
                    "/k/anime/9" => json!({"data": kitsu("9", "Kami Toro", "紙灯籠"), "included": [{"id": "1", "type": "genres", "attributes": {"name": "Drama"}}, {"id": "2", "type": "mappings", "attributes": {"externalSite": "myanimelist/anime", "externalId": "77"}}]}),
                    x if x.starts_with("/k/") => json!({"data": [kitsu("9", "Kami Toro", "紙灯籠"), kitsu("8", "Glass Moon", "硝子の月")], "included": [{"id": "1", "type": "genres", "attributes": {"name": "Drama"}}], "links": {}}),
                    x if x.starts_with("/t/") => json!({"results": [film(1, "Salt Road", 2021)], "total_pages": 1}),
                    _ => return Err((StatusCode::NOT_FOUND, [("x", "")])),
                }))
            }
        }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        // SAFETY: only this one test reads or writes these.
        unsafe {
            std::env::set_var("AFTERLIGHT_TMDB", format!("{a}/t"));
            std::env::set_var("AFTERLIGHT_KITSU", format!("{a}/k"));
        }
    }

    /// Asks the real Kitsu, so a change on their side is noticed. Off unless AFTERLIGHT_TEST_LIVE is set.
    #[tokio::test]
    async fn live_kitsu() {
        if std::env::var("AFTERLIGHT_TEST_LIVE").is_err() {
            return;
        }
        let a: App = Arc::new(Inner {
            door: tokio::sync::Semaphore::new(3),
            addrs: Default::default(),
            db: Mutex::new(db::open(None).unwrap()),
            live: Default::default(),
            limiter: Default::default(),
            key: auth::signing_key(),
            setup_code: "SETUP".into(),
            catalog: Default::default(),
        });
        let me = rpc::register(&a, json!({"username": "layla", "display_name": "L", "password": "long enough", "code": "SETUP"}))
            .unwrap()["user"]
            .as_str()
            .unwrap()
            .to_string();
        for (m, q) in [
            ("cat.search", json!({"q": "moon", "kind": "anime"})),
            ("cat.shelf", json!({"id": "trending", "kind": "anime"})),
            ("cat.shelf", json!({"id": "top", "kind": "anime"})),
        ] {
            let v = call(&a, &me, m, q.clone()).await.unwrap();
            let l: Vec<Card> = serde_json::from_value(v["items"].clone()).unwrap();
            println!(
                "LIVE {q}: {} titles, {} with a poster, {} with a year, {} with genres",
                l.len(),
                l.iter().filter(|c| c.poster.is_some()).count(),
                l.iter().filter(|c| c.year.is_some()).count(),
                l.iter().filter(|c| !c.genres.is_empty()).count()
            );
            assert!(l.len() > 5 && l.iter().filter(|c| c.poster.is_some()).count() > 5);
            let t = call(&a, &me, "cat.title", json!({"key": l[0].key})).await.unwrap();
            println!("LIVE details: {} episodes, {} related", t["episodes"], t["related"].as_array().unwrap().len());
            assert!(!t["card"]["overview"].as_str().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn ratings_from_search_to_statistics() {
        sources().await;
        let a: App = Arc::new(Inner {
            door: tokio::sync::Semaphore::new(3),
            addrs: Default::default(),
            db: Mutex::new(db::open(None).unwrap()),
            live: Default::default(),
            limiter: Default::default(),
            key: auth::signing_key(),
            setup_code: "SETUP".into(),
            catalog: Default::default(),
        });
        let reg = |n: &str, code: &str| {
            rpc::register(&a, json!({"username": n, "display_name": n, "password": "long enough", "code": code})).unwrap()["user"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let me = reg("layla", "SETUP");
        let sync = |u: &str, m: &str, v: Value| rpc::call(&a, u, m, v);
        let room = |u: &str| sync(u, "room.create", json!({"name": "R"})).unwrap()["id"].as_str().unwrap().to_string();
        let (r1, r2) = (room(&me), room(&me));
        let code = |r: &str| sync(&me, "invite.create", json!({"room": r})).unwrap()["code"].as_str().unwrap().to_string();
        // Omar shares a room with Layla. Sara has an account here but shares no room with anyone.
        let (omar, sara) = (reg("omar", &code(&r1)), reg("sara", &code(&r2)));
        sync(&omar, "room.join", json!({"code": code(&r1)})).unwrap();
        let go = |u: &str, m: &str, v: Value| {
            let (a, u, m) = (a.clone(), u.to_string(), m.to_string());
            async move { call(&a, &u, &m, v).await }
        };

        // Without a key anime still works, and the reason for the gap is given in words.
        let s = go(&me, "cat.search", json!({"q": "lanterns"})).await.unwrap();
        assert_eq!((s["items"].as_array().unwrap().len(), s["notes"].as_array().unwrap().len()), (2, 1), "{s}");
        assert!(go(&me, "cat.search", json!({"q": "salt", "kind": "movie"})).await.unwrap_err().1.contains("TMDB key"));
        assert!(a.catalog.check_token("bad").await.is_err());
        a.catalog.check_token("good").await.unwrap();
        a.catalog.set_token(Some(" good\n".into()));

        // The two sources' copies of one anime become one result; people are not titles.
        let s = go(&me, "cat.search", json!({"q": "salt road"})).await.unwrap();
        let keys: Vec<&str> = s["items"].as_array().unwrap().iter().map(|k| k["key"].as_str().unwrap()).collect();
        assert_eq!(keys, ["tmdb-movie:1", "tmdb-tv:5", "kitsu:8"]);
        assert_eq!(s["more"], true);

        // Ratings: only whole numbers 1 to 10, whoever sends them.
        for bad in [json!(0), json!(11), json!(7.5), json!(-1), json!("9"), json!(true)] {
            assert_eq!(
                go(&me, "lib.save", json!({"key": "tmdb-movie:1", "rating": bad})).await.unwrap_err().0,
                StatusCode::BAD_REQUEST,
                "{bad}"
            );
        }
        assert!(
            a.db.lock()
                .execute("INSERT INTO library(user,title,rating,added,changed) SELECT ?,id,11,0,0 FROM titles", [&me])
                .is_err(),
            "the database refuses it too"
        );
        let m = go(&me, "lib.save", json!({"key": "tmdb-movie:1", "watched": true, "day": "2026-01-05"})).await.unwrap();
        assert_eq!(
            (m["watched"].clone(), m["rating"].clone(), m["visibility"].clone()),
            (json!(true), Value::Null, json!("friends")),
            "watched needs no rating"
        );
        go(&me, "lib.save", json!({"key": "tmdb-movie:1", "rating": 8})).await.unwrap();
        let m = go(&me, "lib.save", json!({"key": "imdb:tt1", "rating": 9, "favorite": true, "review": "<b>x</b>\u{7}"}))
            .await
            .unwrap();
        assert_eq!(
            (m["rating"].clone(), m["times"].clone(), m["review"].clone()),
            (json!(9), json!(1), json!("<b>x</b>")),
            "one entry per title, however it is named"
        );
        let n: u32 = a.db.lock().query_row("SELECT count(*) FROM library", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            go(&me, "lib.save", json!({"key": "tmdb-movie:1", "again": true, "day": "2026-02-10"})).await.unwrap()["times"],
            2
        );
        assert!(go(&me, "lib.save", json!({"key": "tmdb-movie:1", "again": true, "day": "2999-01-01"})).await.is_err());
        assert!(go(&me, "lib.save", json!({"key": "tmdb-movie:1", "review": "x".repeat(2001)})).await.is_err());

        // The same anime reached through the other source lands on the same entry.
        go(&me, "lib.save", json!({"key": "tmdb-tv:5", "rating": 10})).await.unwrap();
        assert_eq!(go(&me, "lib.save", json!({"key": "kitsu:9", "favorite": true})).await.unwrap()["rating"], 10);

        // Friends see it, strangers don't, and nobody can write to someone else's shelf.
        let seen = |u: &str| {
            let f = go(u, "cat.title", json!({"key": "tmdb-movie:1"}));
            async move { f.await.unwrap()["friends"].as_array().unwrap().len() }
        };
        assert_eq!((seen(&omar).await, seen(&sara).await), (1, 0));
        let list = |u: &str, who: &str| sync(u, "lib.list", json!({"user": who})).unwrap()["total"].as_u64().unwrap();
        assert_eq!((list(&me, &me), list(&omar, &me), list(&sara, &me)), (2, 2, 0));
        go(&omar, "lib.save", json!({"key": "tmdb-movie:1", "rating": 3, "user": me})).await.unwrap();
        assert_eq!(go(&me, "cat.title", json!({"key": "tmdb-movie:1"})).await.unwrap()["card"]["mine"]["rating"], 9);
        let c = sync(&omar, "lib.compare", json!({"user": me})).unwrap();
        assert_eq!((c["both"].clone(), c["gap"].clone()), (json!(1), json!(6.0)));
        assert_eq!(sync(&sara, "lib.compare", json!({"user": me})).unwrap_err().0, StatusCode::NOT_FOUND);
        go(&me, "lib.save", json!({"key": "tmdb-movie:1", "visibility": "private"})).await.unwrap();
        let t = go(&omar, "cat.title", json!({"key": "tmdb-movie:1"})).await.unwrap();
        assert!(t["friends"].as_array().unwrap().is_empty() && t["card"]["friends"].is_null(), "no list and no average either");
        assert_eq!((list(&omar, &me), sync(&omar, "lib.compare", json!({"user": me})).unwrap()["both"].clone()), (1, json!(0)));
        assert!(!sync(&omar, "lib.friends", json!({})).unwrap().to_string().contains("Salt Road"));
        assert!(!go(&omar, "cat.shelf", json!({"id": "friends"})).await.unwrap().to_string().contains("Salt Road"));
        go(&me, "lib.save", json!({"key": "tmdb-movie:1", "visibility": "public"})).await.unwrap();
        assert_eq!(seen(&sara).await, 1);
        assert!(go(&me, "lib.save", json!({"key": "tmdb-movie:1", "visibility": "everyone"})).await.is_err());

        // Titles added by hand stay with their owner until an entry they shared uses them.
        let k = go(&me, "cat.add", json!({"title": "Home Movie", "kind": "movie", "year": 2001})).await.unwrap()["key"].clone();
        assert_eq!(go(&me, "cat.add", json!({"title": "home movie", "kind": "movie", "year": 2001})).await.unwrap()["key"], k);
        assert!(go(&omar, "cat.title", json!({"key": k})).await.is_err());
        assert!(!go(&omar, "cat.search", json!({"q": "home movie"})).await.unwrap().to_string().contains("Home Movie"));
        assert_eq!(go(&me, "cat.search", json!({"q": "home movie"})).await.unwrap()["items"][0]["key"], k);
        go(&me, "lib.save", json!({"key": k, "wanted": true})).await.unwrap();
        assert!(go(&omar, "cat.title", json!({"key": k})).await.is_ok());

        // Statistics are counted from the entries above: a 120-minute film twice, one series.
        let s = sync(&me, "lib.stats", json!({"year": 2026})).unwrap();
        assert_eq!(
            (
                s["watched"].clone(),
                s["rated"].clone(),
                s["movies"].clone(),
                s["anime"].clone(),
                s["average"].clone(),
                s["masterpieces"].clone()
            ),
            (json!(2), json!(2), json!(1), json!(1), json!(9.5), json!(1)),
            "{s}"
        );
        assert_eq!(
            (
                s["film_minutes"].clone(),
                s["months"][0].clone(),
                s["months"][1].clone(),
                s["undated"].clone(),
                s["decade"].clone()
            ),
            (json!(240), json!(1), json!(1), json!(1), json!(2020))
        );
        assert_eq!(
            (s["spread"][8].clone(), s["spread"][9].clone(), s["tracked_seconds"].clone()),
            (json!(1), json!(1), json!(0.0))
        );

        // Sorting and filters.
        let first = |v: Value| sync(&me, "lib.list", v).unwrap()["items"][0]["card"]["title"].clone();
        assert_eq!(
            (first(json!({"sort": "rating"})), first(json!({"sort": "rating-low"})), first(json!({"sort": "title"}))),
            (json!("Paper Lanterns"), json!("Salt Road"), json!("Paper Lanterns"))
        );
        let total = |v: Value| sync(&me, "lib.list", v).unwrap()["total"].as_u64().unwrap();
        assert_eq!(
            (
                total(json!({"genre": "Sci-Fi"})),
                total(json!({"kind": "tv"})),
                total(json!({"show": "favorites"})),
                total(json!({"show": "wanted"})),
                total(json!({"show": "unrated"})),
                total(json!({"q": "%"}))
            ),
            (1, 0, 2, 1, 0, 0)
        );

        // Recommendations come from what was rated highly, minus what's been seen.
        let y = go(&me, "cat.shelf", json!({"id": "foryou"})).await.unwrap();
        assert_eq!(y["items"][0]["key"], "tmdb-movie:2");
        go(&me, "lib.save", json!({"key": "tmdb-movie:2", "watched": true})).await.unwrap();
        assert!(go(&me, "cat.shelf", json!({"id": "foryou"})).await.unwrap()["items"].as_array().unwrap().is_empty());

        // Removing things.
        let w = go(&me, "cat.title", json!({"key": "tmdb-movie:1"})).await.unwrap()["watches"][0]["id"].clone();
        assert!(sync(&omar, "lib.unwatch", json!({"id": w})).is_err(), "not yours");
        sync(&me, "lib.unwatch", json!({"id": w})).unwrap();
        assert!(
            go(&me, "lib.save", json!({"key": "tmdb-movie:1", "rating": null})).await.unwrap()["watched"].as_bool().unwrap(),
            "removing a rating keeps the watch"
        );
        go(&me, "lib.save", json!({"key": "tmdb-movie:2", "watched": false})).await.unwrap();
        assert!(
            go(&me, "cat.title", json!({"key": "tmdb-movie:2"})).await.unwrap()["card"]["mine"].is_null(),
            "an empty entry leaves nothing behind"
        );

        // Shared files are matched only when there is no doubt, and members can correct it.
        let share = |t: &str, y: Option<u32>, h: char| {
            sync(&me, "media.add", json!({"room": r1, "hash": h.to_string().repeat(64), "size": 10, "name": "a.mkv", "kind": "video", "title": t, "year": y, "info": {"duration": 60.0}, "manifest": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="})).unwrap()["id"].as_str().unwrap().to_string()
        };
        let (sure, unsure, dated) =
            (share("Salt Road", None, 'a'), share("Twice Told", None, 'b'), share("Twice Told", Some(1990), 'c'));
        let art = |id: &str| go(&omar, "cat.media", json!({"media": id}));
        assert_eq!(art(&sure).await.unwrap()["card"]["key"], "tmdb-movie:1");
        let u = art(&unsure).await.unwrap();
        assert!(u["card"].is_null() && u["options"].as_array().unwrap().len() == 2, "{u}");
        assert_eq!(art(&dated).await.unwrap()["card"]["key"], "tmdb-movie:3");
        assert!(go(&sara, "cat.media", json!({"media": sure})).await.is_err(), "outside the room");
        go(&omar, "cat.link", json!({"media": unsure, "key": "tmdb-movie:2"})).await.unwrap();
        assert_eq!(art(&unsure).await.unwrap()["card"]["key"], "tmdb-movie:2");
        go(&omar, "cat.asked", json!({"media": unsure})).await.unwrap();
        assert_eq!(art(&unsure).await.unwrap()["asked"], true);
        assert_eq!(
            go(&me, "cat.media", json!({"media": unsure})).await.unwrap()["asked"],
            false,
            "each person is asked separately"
        );

        // Trouble at the source: old answers stay, new questions get a plain sentence, saved titles open.
        let asked = ASKED.load(SeqCst);
        go(&me, "cat.search", json!({"q": "salt road"})).await.unwrap();
        assert_eq!(ASKED.load(SeqCst), asked, "answered from the cache");
        a.db.lock().execute("UPDATE catalog_cache SET at=0", []).unwrap();
        MODE.store(429, SeqCst);
        assert_eq!(go(&me, "cat.search", json!({"q": "salt road"})).await.unwrap()["items"].as_array().unwrap().len(), 3);
        assert!(go(&me, "cat.search", json!({"q": "new"})).await.unwrap_err().1.contains("busy"));
        let asked = ASKED.load(SeqCst);
        assert!(go(&me, "cat.search", json!({"q": "newer"})).await.is_err());
        assert_eq!(ASKED.load(SeqCst), asked, "a source that asked us to wait is left alone");
        a.db.lock().execute("UPDATE titles SET fetched=0", []).unwrap();
        assert_eq!(go(&me, "cat.title", json!({"key": "tmdb-movie:1"})).await.unwrap()["card"]["title"], "Salt Road");
        for k in ["tmdb-movie:1?x", "../x:1", "kitsu:", "x:1", "tmdb-movie:1/images"] {
            assert_eq!(go(&me, "cat.title", json!({"key": k})).await.unwrap_err().0, StatusCode::NOT_FOUND, "{k}");
        }
        assert!(
            !a.db
                .lock()
                .query_row("SELECT group_concat(url||body) FROM catalog_cache", [], |r| r.get::<_, String>(0))
                .unwrap()
                .contains("good"),
            "the key isn't stored with the cache"
        );
    }
    fn card(key: &str, kind: &str, title: &str, original: &str, y: u32) -> Card {
        Card {
            key: key.into(),
            kind: kind.into(),
            series: true,
            title: title.into(),
            original: original.into(),
            year: Some(y),
            ..Default::default()
        }
    }
    #[test]
    fn joins_the_same_anime_from_two_sources() {
        let t = card("tmdb-tv:1", "anime", "Paper Lanterns", "紙灯籠", 2020);
        let k = card("kitsu:9", "anime", "Kami Tōrō", "紙灯籠", 2020);
        let remake = card("kitsu:10", "anime", "Paper Lanterns", "", 2031);
        let twin = card("tmdb-tv:2", "anime", "Paper Lanterns", "", 2020);
        assert_eq!(
            merge(vec![vec![t.clone(), twin], vec![k, remake]]).iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["tmdb-tv:1", "tmdb-tv:2", "kitsu:10"]
        );
        assert!(!same(&t, &card("kitsu:9", "tv", "Paper Lanterns", "", 2020)));
    }
    #[test]
    fn reads_only_expected_pictures_and_words() {
        assert_eq!(tmdb_pic(&json!("/aB_1-2.jpg")).unwrap(), "tmdb:/aB_1-2.jpg");
        assert!(tmdb_pic(&json!("//evil.example/x.jpg")).is_none() && tmdb_pic(&json!("/a?b")).is_none());
        assert!(kitsu_pic(&json!("https://media.kitsu.app.evil.example/x.jpg")).is_none());
        assert_eq!(
            genre(["Sci-Fi & Fantasy", "Science Fiction", "Fantasy", ""].map(String::from).into_iter()),
            ["Sci-Fi", "Fantasy"]
        );
        assert_eq!(norm("Dune: Part Two"), "duneparttwo");
        assert_eq!(enc("كفر ناحوم &x"), "%D9%83%D9%81%D8%B1%20%D9%86%D8%A7%D8%AD%D9%88%D9%85%20%26x");
    }
}
