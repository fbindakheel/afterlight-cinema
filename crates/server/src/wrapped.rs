//! One person's year in films, counted from what this host really recorded. Time is time spent watching, never the
//! length of the film, and anything that can't be placed in the year is reported as missing instead of guessed.
use crate::{
    ApiError, App, R,
    library::brief,
    rpc::{de, js, user},
    together,
};
use afterlight_protocol::*;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Films watched one after another with less than this between them are one session.
const BREAK: i64 = 45 * 60_000;

struct Seen {
    title: Option<String>,
    name: String,
    season: Option<u32>,
    episode: Option<u32>,
    duration: f64,
    rough: bool,
    seconds: f64,
    completed: bool,
    first: i64,
    last: i64,
}
impl Seen {
    fn key(&self) -> String {
        self.title.clone().unwrap_or_else(|| format!("~{}", self.name.to_lowercase()))
    }
}
/// One film, or one episode of something: its title, season and number.
type Part = (String, Option<u32>, Option<u32>);
struct Title {
    kind: String,
    info: TitleInfo,
}

pub(crate) fn wrapped(app: &App, me: &str, v: Value) -> R<Value> {
    #[derive(Deserialize)]
    struct A {
        year: i64,
        /// The first moment of each month where the reader lives, and of the next January.
        edges: Vec<i64>,
    }
    let a: A = de(v)?;
    if a.edges.len() != 13 || !a.edges.windows(2).all(|w| w[0] < w[1]) || !(1970..=9999).contains(&a.year) {
        return Err(ApiError::bad("That year isn't valid."));
    }
    let (from, to) = (a.edges[0], a.edges[12]);
    let c = app.db.lock();
    let mut q = c.prepare("SELECT p.title,p.name,p.season,p.episode,p.duration,p.rough,s.seconds,s.completed,s.first,s.last FROM seats s JOIN plays p ON p.id=s.play WHERE s.user=? AND s.seconds>=1 ORDER BY s.first")?;
    let ever: Vec<Seen> = q
        .query_map([me], |r| {
            Ok(Seen {
                title: r.get(0)?,
                name: r.get(1)?,
                season: r.get(2)?,
                episode: r.get(3)?,
                duration: r.get(4)?,
                rough: r.get(5)?,
                seconds: r.get(6)?,
                completed: r.get(7)?,
                first: r.get(8)?,
                last: r.get(9)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let inside = |t: i64| (from..to).contains(&t);
    // An older running total belongs to a year only when all of it does.
    let placed = |s: &&Seen| inside(s.first) && (!s.rough || inside(s.last));
    let year: Vec<&Seen> = ever.iter().filter(placed).collect();
    let undated: f64 =
        ever.iter().filter(|s| s.rough && !placed(s) && (inside(s.first) || inside(s.last))).map(|s| s.seconds).sum();

    let mut q = c.prepare("SELECT title,day FROM watches WHERE user=? ORDER BY day IS NULL DESC,day,at")?;
    let logs: Vec<(String, Option<String>)> = q.query_map([me], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let prefix = format!("{:04}-", a.year);
    // How often each title was logged this year, and whether one of those was the first time ever.
    let mut logged: BTreeMap<String, (u32, bool)> = BTreeMap::new();
    let mut known: BTreeSet<&str> = BTreeSet::new();
    for (t, day) in &logs {
        let new = known.insert(t);
        if day.as_ref().is_some_and(|d| d.starts_with(&prefix)) {
            let e = logged.entry(t.clone()).or_default();
            e.0 += 1;
            e.1 |= new;
        }
    }
    let mut titles: HashMap<String, Title> = HashMap::new();
    let mut q = c.prepare("SELECT kind,doc FROM titles WHERE id=?")?;
    for t in year.iter().filter_map(|s| s.title.as_ref()).chain(logged.keys()) {
        if !titles.contains_key(t) {
            let (kind, doc): (String, String) = q.query_row([t], |r| Ok((r.get(0)?, r.get(1)?)))?;
            titles.insert(t.clone(), Title { kind, info: serde_json::from_str(&doc).unwrap_or_default() });
        }
    }

    // What was finished: a film or an episode counts once, and again only as a rewatch.
    let (mut films, mut tv, mut anime) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut finished: BTreeMap<Part, (u32, bool)> = BTreeMap::new();
    for s in ever.iter().filter(|s| s.completed) {
        let e = finished.entry((s.key(), s.season, s.episode)).or_default();
        if placed(&s) {
            e.0 += 1;
        } else if s.first < from {
            e.1 = true;
        }
    }
    let mut again: BTreeMap<String, u32> = BTreeMap::new();
    for ((key, season, episode), (n, before)) in &finished {
        if *n == 0 {
            continue;
        }
        let t = titles.get(key);
        let series = t.map_or(episode.is_some(), |t| t.info.card.series);
        let one = (key.clone(), *season, *episode);
        match t.map(|t| t.kind.as_str()) {
            _ if !series => films.insert(one),
            Some("anime") => anime.insert(one),
            _ => tv.insert(one),
        };
        *again.entry(key.clone()).or_default() += n - u32::from(!before);
    }
    for (t, (n, first)) in &logged {
        if !titles.get(t).is_some_and(|x| x.info.card.series) {
            films.insert((t.clone(), None, None));
            // The rating window logs the same evening the player counted, so take the larger, never both.
            let r = again.entry(t.clone()).or_default();
            *r = (*r).max(n - u32::from(*first));
        }
    }
    let mut most: Vec<_> = again.iter().filter(|x| *x.1 > 0).collect();
    most.sort_by_key(|x| std::cmp::Reverse(x.1));
    let shown = |key: &str| {
        let card = titles.get(key).map(|t| brief(t.info.card.clone()));
        let name =
            card.as_ref().map(|c| c.title.clone()).or_else(|| ever.iter().find(|s| s.key() == key).map(|s| s.name.clone()));
        json!({"card": card, "name": name})
    };

    let mut months = [0f64; 12];
    for s in &year {
        let m = a.edges.partition_point(|e| *e <= s.first) - 1;
        if !s.rough || a.edges.partition_point(|e| *e <= s.last) - 1 == m {
            months[m] += s.seconds;
        }
    }
    let busiest = months.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).filter(|m| *m.1 > 0.0).map(|m| m.0);
    let mut longest: Option<(i64, f64, u32)> = None;
    let mut run: Option<(i64, i64, f64, u32)> = None;
    for s in year.iter().filter(|s| !s.rough) {
        run = Some(match run {
            Some((start, end, n, k)) if s.first - end < BREAK => (start, end.max(s.last), n + s.seconds, k + 1),
            _ => (s.first, s.last, s.seconds, 1),
        });
        let (start, _, n, k) = run.unwrap();
        if longest.is_none_or(|l| n > l.1) {
            longest = Some((start, n, k));
        }
    }

    // Taste, counted by title so one long series doesn't drown the rest.
    let mine: BTreeSet<&String> = year.iter().filter_map(|s| s.title.as_ref()).chain(logged.keys()).collect();
    let unmatched = year.iter().filter(|s| s.title.is_none()).map(|s| s.key()).collect::<BTreeSet<_>>().len();
    let (mut genres, mut cast, mut directors) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut credited = 0;
    for t in mine.iter().filter_map(|t| titles.get(*t)) {
        for g in &t.info.card.genres {
            *genres.entry(g.clone()).or_insert(0u32) += 1;
        }
        // Anime sources list characters, and the people behind them only sometimes.
        let who = |v: &[Person], n: usize| v.iter().take(n).map(|p| p.name.clone()).collect::<BTreeSet<_>>();
        if t.kind != "anime" {
            credited += u32::from(!t.info.cast.is_empty());
            for p in who(&t.info.cast, 10) {
                *cast.entry(p).or_insert(0u32) += 1;
            }
            for p in t.info.makers.iter().filter(|p| p.role == "Director") {
                *directors.entry(p.name.clone()).or_insert(0u32) += 1;
            }
        }
    }
    let top = |m: BTreeMap<String, u32>, least: u32| {
        let mut v: Vec<_> = m.into_iter().filter(|x| x.1 >= least).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v.into_iter().take(6).map(|(name, count)| json!({"name": name, "count": count})).collect::<Vec<_>>()
    };

    let mut spread = [0u32; 10];
    let mut q = c.prepare("SELECT rating FROM library WHERE user=? AND rating IS NOT NULL AND rated_at>=? AND rated_at<?")?;
    for r in q.query_map(params![me, from, to], |r| r.get::<_, u32>(0))? {
        spread[r?.clamp(1, 10) as usize - 1] += 1;
    }
    let mut q = c.prepare("SELECT rating FROM library WHERE user=? AND title=? AND rating IS NOT NULL")?;
    let mut best = vec![];
    for t in &mine {
        if let Some(r) = q.query_map([me, t.as_str()], |r| r.get::<_, u32>(0))?.next() {
            best.push((r?, (*t).clone()));
        }
    }
    best.sort_by_key(|x| std::cmp::Reverse(x.0));

    // With friends: only sittings everyone in them still shares, and only ratings the reader may see.
    let all = together::plays(&c, me)?;
    let ours: Vec<&together::Play> = all.iter().filter(|p| inside(p.started) && (!p.rough || inside(p.last))).collect();
    let o = together::opinions(&c, me)?;
    let shared = together::shared(&ours, &o);
    let mut q = c.prepare("SELECT s.together FROM seats s WHERE s.play=? AND s.user=?")?;
    let mut both: f64 = 0.0;
    for p in &ours {
        both += q.query_row([&p.id, me], |r| r.get::<_, f64>(0))?;
    }
    let mut q = c.prepare("SELECT other,seconds FROM beside WHERE play=? AND user=?")?;
    let mut with: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    for p in &ours {
        for r in q.query_map([&p.id, me], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))? {
            let (u, s) = r?;
            let e = with.entry(u).or_default();
            e.0 += s;
            e.1 += 1;
        }
    }
    let mut with: Vec<_> = with.into_iter().collect();
    with.sort_by(|a, b| b.1.0.partial_cmp(&a.1.0).unwrap());
    let friends = with
        .iter()
        .take(8)
        .map(|(u, (s, n))| Ok(json!({"user": user(app, &c, u)?, "seconds": s, "sessions": n})))
        .collect::<R<Vec<_>>>()?;

    let there: BTreeSet<&str> = ours.iter().flat_map(|p| &p.people).map(|s| s.user.as_str()).collect();
    let people = there.into_iter().map(|u| user(app, &c, u)).collect::<R<Vec<_>>>()?;
    let logged_years: BTreeSet<&str> = logs.iter().filter_map(|l| l.1.as_deref()?.get(..4)).collect();
    js(json!({
        "year": a.year, "me": user(app, &c, me)?, "seconds": year.iter().map(|s| s.seconds).sum::<f64>(),
        "lengths": year.iter().filter(|s| s.completed).map(|s| s.duration).sum::<f64>(),
        "films": films.len(), "tv": tv.len(), "anime": anime.len(), "titles": mine.len() + unmatched, "unmatched": unmatched,
        "logged": logged.len(), "rewatches": again.values().sum::<u32>(), "rewatched": most.first().map(|x| { let mut j = shown(x.0); j["times"] = json!(x.1); j }),
        "months": months, "busiest": busiest, "longest": longest.map(|l| json!({"at": l.0, "seconds": l.1, "plays": l.2})),
        "genres": top(genres, 1), "cast": top(cast, 2), "directors": top(directors, 2), "credited": credited,
        "spread": spread, "best": best.iter().take(10).map(|b| { let mut j = shown(&b.1); j["rating"] = json!(b.0); j }).collect::<Vec<_>>(),
        "together": {"seconds": both, "sessions": ours.len(), "friends": friends, "best": together::best(&shared).iter().take(5).map(|x| x.json()).collect::<Vec<_>>(),
            "split": together::split(&shared).first().map(|x| x.json()), "people": people},
        // What the reader should know about the gaps in all of this.
        "undated": undated, "rough": year.iter().filter(|s| s.rough).map(|s| s.seconds).sum::<f64>(),
        "since": ever.iter().filter(|s| !s.rough).map(|s| s.first).min(), "earliest": ever.iter().map(|s| if s.rough { s.last } else { s.first }).min(), "logged_years": logged_years,
    }))
}
