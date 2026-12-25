//! Who watched what together, and what they thought of it afterwards. A sitting is a `play`; each person in it has a
//! seat. Only the people who sat there can read it, and each rating still follows its owner's own visibility.
use crate::{
    ApiError, App, R, auth,
    library::{VISIBLE, brief, card},
    rpc::{de, js, user},
};
use afterlight_protocol::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Coming back within this long continues the same sitting: a dropped connection, dinner, a long pause.
const GAP: i64 = 3 * 3_600_000;
/// Two people are watching together while both keep reporting, which happens every 30 seconds of film.
const BESIDE: i64 = 75_000;
/// Less than this in each other's company isn't watching together.
const ENOUGH: f64 = 60.0;
const PAGE: usize = 40;

pub(crate) struct Report<'a> {
    pub user: &'a str,
    pub room: &'a str,
    pub media: &'a str,
    pub solo: bool,
    pub at: i64,
    pub seconds: f64,
    pub position: f64,
    pub completed: bool,
}

/// Adds a stretch of watching to the right sitting, starting one when none fits.
pub(crate) fn record(c: &Connection, r: &Report) -> R<()> {
    let me = r.user;
    let (name, season, episode, info): (String, Option<u32>, Option<u32>, String) =
        c.query_row("SELECT title,season,episode,info FROM media WHERE id=?", [r.media], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
        })?;
    let dur = serde_json::from_str::<MediaInfo>(&info).unwrap_or_default().duration;
    // The same person on two PCs in one room is still one person: a minute counts once. A record from the future means
    // the host's clock was wrong once, and must not swallow what comes after.
    let mut secs = r.seconds;
    if !r.solo {
        let last: Option<i64> = c
            .prepare_cached(
                "SELECT max(s.last) FROM seats s JOIN plays p ON p.id=s.play WHERE s.user=? AND p.solo=0 AND s.last<?",
            )?
            .query_row(params![me, r.at + 60_000], |x| x.get(0))?;
        if let Some(l) = last {
            secs = secs.min(((r.at - l) as f64 / 1000.0 + 0.2).max(0.0));
        }
    }
    let mut q = c.prepare_cached(
        "SELECT p.id,s.position,s.completed,(SELECT max(position) FROM seats WHERE play=p.id) FROM plays p LEFT JOIN seats s ON s.play=p.id AND s.user=?1 \
         WHERE p.room=?2 AND p.media=?3 AND p.solo=?4 AND p.rough=0 AND p.last>=?5 AND p.started<=?6 AND (?4=0 OR s.user IS NOT NULL) ORDER BY p.started DESC LIMIT 3",
    )?;
    type Near = (String, Option<f64>, Option<bool>, f64);
    let near: Vec<Near> = q
        .query_map(params![me, r.room, r.media, r.solo, r.at - GAP, r.at + GAP], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    // A last report from the sitting that just ended, arriving after the film was started again, belongs to the old one.
    let late = near.len() > 1 && near[0].3 + 600.0 < r.position && near[1].1.is_some_and(|p| p <= r.position + 1.0);
    let found = near.get(usize::from(late)).filter(|n| {
        // Finished and back at the beginning: that's watching it again.
        !(n.2 == Some(true) && dur > 0.0 && r.position < dur * 0.2)
    });
    let play = match found {
        Some(n) => n.0.clone(),
        None => {
            let id = auth::random_id();
            c.execute(
                "INSERT INTO plays SELECT ?1,?2,r.name,?3,(SELECT title FROM media_titles WHERE media=?3),?4,?5,?6,?7,?8,?9,0,?10,?10 FROM rooms r WHERE r.id=?2",
                params![id, r.room, r.media, name, if episode.is_some() { "tv" } else { "movie" }, season, episode, dur, r.solo, r.at - (secs * 1000.0) as i64],
            )?;
            id
        }
    };
    let unlisted: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM unlisted WHERE user=?)", [me], |x| x.get(0))?;
    let hidden = unlisted
        || c.query_row("SELECT hidden FROM seats WHERE play=? AND user=?", [&play, me], |x| x.get(0))
            .optional()?
            .unwrap_or(false);
    let mut beside: Vec<String> = vec![];
    if !r.solo && !hidden {
        let mut q = c.prepare_cached("SELECT user FROM seats WHERE play=? AND user<>? AND hidden=0 AND last>=?")?;
        beside = q.query_map(params![play, me, r.at - BESIDE], |x| x.get(0))?.collect::<Result<_, _>>()?;
    }
    let tog = if beside.is_empty() { 0.0 } else { secs };
    c.execute(
        "INSERT INTO seats VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(play,user) DO UPDATE SET seconds=seconds+?3,together=together+?4,position=?5,\
         completed=max(completed,?6),last=max(last,?8)",
        params![play, me, secs, tog, r.position, r.completed, r.at - (secs * 1000.0) as i64, r.at, hidden],
    )?;
    for o in beside {
        c.execute(
            "INSERT INTO beside VALUES(?1,?2,?3,?4) ON CONFLICT DO UPDATE SET seconds=seconds+?4",
            params![play, me, o, secs],
        )?;
    }
    c.execute(
        "UPDATE plays SET last=max(last,?1),started=min(started,?2) WHERE id=?3",
        params![r.at, r.at - (secs * 1000.0) as i64, play],
    )?;
    Ok(())
}
fn sweep(c: &Connection) -> R<()> {
    c.execute("DELETE FROM plays WHERE id NOT IN (SELECT play FROM seats)", [])?;
    Ok(())
}
pub(crate) fn forget_all(c: &Connection, me: &str) -> R<()> {
    c.execute("DELETE FROM beside WHERE user=?1 OR other=?1", [me])?;
    c.execute("DELETE FROM seats WHERE user=?", [me])?;
    sweep(c)
}

pub(crate) struct Seat {
    pub user: String,
    pub seconds: f64,
    pub completed: bool,
}
pub(crate) struct Play {
    pub id: String,
    pub room: String,
    pub title: Option<String>,
    pub name: String,
    pub kind: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub duration: f64,
    pub started: i64,
    pub last: i64,
    pub rough: bool,
    pub card: Option<Card>,
    pub people: Vec<Seat>,
}
impl Play {
    /// Files of one title count as one, and so do files that were never matched but carry the same name.
    pub fn key(&self) -> String {
        self.title.clone().unwrap_or_else(|| format!("~{}", self.name.to_lowercase()))
    }
}
/// Every sitting this person shared with someone, newest first.
pub(crate) fn plays(c: &Connection, me: &str) -> R<Vec<Play>> {
    const GROUP: &str = "s.user=?1 AND s.hidden=0 AND s.together>=?2 AND p.solo=0 AND EXISTS(SELECT 1 FROM seats o WHERE o.play=p.id AND o.user<>?1 AND o.hidden=0 AND o.together>=?2)";
    let mut q = c.prepare_cached(&format!(
        "SELECT p.id,p.room_name,p.title,p.name,coalesce(t.kind,p.kind),p.season,p.episode,p.duration,p.started,p.last,p.rough,t.doc FROM plays p JOIN seats s ON s.play=p.id \
         LEFT JOIN titles t ON t.id=p.title WHERE {GROUP} ORDER BY p.started DESC"
    ))?;
    let mut docs: HashMap<String, Card> = HashMap::new();
    let mut all: Vec<Play> = q
        .query_map(params![me, ENOUGH], |r| {
            let title: Option<String> = r.get(2)?;
            let card = match (&title, r.get_ref(11)?.as_str_or_null()?) {
                (Some(t), Some(d)) => Some(docs.entry(t.clone()).or_insert_with(|| brief(card(d))).clone()),
                _ => None,
            };
            Ok(Play {
                id: r.get(0)?,
                room: r.get(1)?,
                title,
                name: r.get(3)?,
                kind: r.get(4)?,
                season: r.get(5)?,
                episode: r.get(6)?,
                duration: r.get(7)?,
                started: r.get(8)?,
                last: r.get(9)?,
                rough: r.get(10)?,
                card,
                people: vec![],
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut q = c.prepare_cached(&format!(
        "SELECT o.play,o.user,o.seconds,o.completed FROM plays p JOIN seats s ON s.play=p.id JOIN seats o ON o.play=p.id AND o.hidden=0 AND o.together>=?2 WHERE {GROUP} ORDER BY o.seconds DESC"
    ))?;
    let mut seats: HashMap<String, Vec<Seat>> = HashMap::new();
    for r in q.query_map(params![me, ENOUGH], |r| {
        Ok((r.get::<_, String>(0)?, Seat { user: r.get(1)?, seconds: r.get(2)?, completed: r.get(3)? }))
    })? {
        let (p, s) = r?;
        seats.entry(p).or_default().push(s);
    }
    for p in &mut all {
        p.people = seats.remove(&p.id).unwrap_or_default();
    }
    Ok(all)
}

/// What this reader may know of someone's opinion, by person and title.
pub(crate) type Opinions = HashMap<(String, String), (Option<u32>, String, u32)>;
pub(crate) fn opinions(c: &Connection, me: &str) -> R<Opinions> {
    let mut q = c.prepare_cached(&format!(
        "SELECT l.user,l.title,l.rating,l.review,(SELECT count(*) FROM watches w WHERE w.user=l.user AND w.title=l.title) FROM library l \
         WHERE {VISIBLE} AND l.title IN (SELECT p.title FROM plays p JOIN seats s ON s.play=p.id WHERE s.user=?1 AND p.title IS NOT NULL)"
    ))?;
    Ok(q.query_map([me], |r| Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?, r.get(4)?))))?.collect::<Result<_, _>>()?)
}

/// One title a group watched, with everyone's rating the reader may see.
pub(crate) struct Shared<'a> {
    pub play: &'a Play,
    pub times: usize,
    pub ratings: BTreeMap<&'a str, u32>,
}
impl Shared<'_> {
    pub fn average(&self) -> Option<f64> {
        (!self.ratings.is_empty()).then(|| f64::from(self.ratings.values().sum::<u32>()) / self.ratings.len() as f64)
    }
    pub fn gap(&self) -> u32 {
        self.ratings.values().max().unwrap_or(&0) - self.ratings.values().min().unwrap_or(&0)
    }
    pub fn json(&self) -> Value {
        json!({"card": self.play.card, "name": self.play.name, "times": self.times, "average": self.average(), "rated": self.ratings.len(), "gap": self.gap(),
            "ratings": self.ratings.iter().map(|(u, r)| json!({"user": u, "rating": r})).collect::<Vec<_>>()})
    }
}
pub(crate) fn shared<'a>(all: &[&'a Play], o: &Opinions) -> Vec<Shared<'a>> {
    let mut by: BTreeMap<String, Shared> = BTreeMap::new();
    for p in all {
        let e = by.entry(p.key()).or_insert(Shared { play: p, times: 0, ratings: BTreeMap::new() });
        e.times += 1;
        if let Some(t) = &p.title {
            for s in &p.people {
                if let Some(r) = o.get(&(s.user.clone(), t.clone())).and_then(|x| x.0) {
                    e.ratings.insert(&s.user, r);
                }
            }
        }
    }
    by.into_values().collect()
}
/// Best first, but only where at least two people said what they thought.
pub(crate) fn best<'a, 'b>(s: &'b [Shared<'a>]) -> Vec<&'b Shared<'a>> {
    let mut v: Vec<_> = s.iter().filter(|x| x.ratings.len() > 1).collect();
    v.sort_by(|a, b| b.average().partial_cmp(&a.average()).unwrap().then(b.ratings.len().cmp(&a.ratings.len())));
    v
}
pub(crate) fn split<'a, 'b>(s: &'b [Shared<'a>]) -> Vec<&'b Shared<'a>> {
    let mut v: Vec<_> = s.iter().filter(|x| x.gap() > 1).collect();
    v.sort_by_key(|x| std::cmp::Reverse((x.gap(), x.ratings.len())));
    v
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Filter {
    from: Option<i64>,
    to: Option<i64>,
    genre: String,
    kind: String,
    user: String,
    q: String,
    offset: usize,
}
impl Filter {
    fn fits(&self, p: &Play) -> bool {
        let q = self.q.trim().to_lowercase();
        self.from.is_none_or(|t| p.started >= t)
            && self.to.is_none_or(|t| p.started < t)
            && (self.kind.is_empty() || p.kind == self.kind)
            && (self.genre.is_empty() || p.card.as_ref().is_some_and(|c| c.genres.contains(&self.genre)))
            && (self.user.is_empty() || p.people.iter().any(|s| s.user == self.user))
            && (q.is_empty()
                || p.name.to_lowercase().contains(&q)
                || p.card.as_ref().is_some_and(|c| c.title.to_lowercase().contains(&q) || c.original.to_lowercase().contains(&q)))
    }
}
fn row(p: &Play, me: &str, o: &Opinions) -> Value {
    let said = |u: &str| p.title.as_ref().and_then(|t| o.get(&(u.to_string(), t.clone()))).and_then(|x| x.0);
    let r: Vec<u32> = p.people.iter().filter_map(|s| said(&s.user)).collect();
    json!({"id": p.id, "room": p.room, "name": p.name, "kind": p.kind, "season": p.season, "episode": p.episode, "duration": p.duration, "started": p.started, "last": p.last,
        "rough": p.rough, "card": p.card, "seconds": p.people.iter().find(|s| s.user == me).map(|s| s.seconds), "average": (!r.is_empty()).then(|| f64::from(r.iter().sum::<u32>()) / r.len() as f64),
        "people": p.people.iter().map(|s| json!({"user": s.user, "seconds": s.seconds, "completed": s.completed, "rating": said(&s.user)})).collect::<Vec<_>>()})
}
fn people(app: &App, c: &Connection, ids: BTreeSet<&str>) -> R<Vec<User>> {
    ids.into_iter().map(|u| user(app, c, u)).collect()
}

pub(crate) fn call(app: &App, me: &str, method: &str, v: Value) -> R<Value> {
    #[derive(Deserialize)]
    struct Id {
        id: String,
    }
    match method {
        "group.list" => {
            let f: Filter = de(v)?;
            let c = app.db.lock();
            let (all, o) = (plays(&c, me)?, opinions(&c, me)?);
            let hit: Vec<&Play> = all.iter().filter(|p| f.fits(p)).collect();
            let genres: BTreeSet<&String> = all.iter().filter_map(|p| p.card.as_ref()).flat_map(|c| &c.genres).collect();
            js(json!({
                "items": hit.iter().skip(f.offset).take(PAGE).map(|p| row(p, me, &o)).collect::<Vec<_>>(), "total": hit.len(), "all": all.len(), "genres": genres,
                "first": all.last().map(|p| p.started), "people": people(app, &c, all.iter().flat_map(|p| &p.people).map(|s| s.user.as_str()).collect())?,
            }))
        }
        "group.stats" => {
            let f: Filter = de(v)?;
            let c = app.db.lock();
            let (all, o) = (plays(&c, me)?, opinions(&c, me)?);
            let hit: Vec<&Play> = all.iter().filter(|p| f.fits(p)).collect();
            let s = shared(&hit, &o);
            let mut spread = [0u32; 10];
            // Someone's rating of a title counts once however often it was watched.
            let mut pairs: BTreeMap<(&str, &str), Vec<(u32, &str)>> = BTreeMap::new();
            for x in &s {
                let r: Vec<_> = x.ratings.iter().collect();
                for (i, (u, a)) in r.iter().enumerate() {
                    spread[**a as usize - 1] += 1;
                    for (w, b) in &r[i + 1..] {
                        let name = x.play.card.as_ref().map_or(x.play.name.as_str(), |c| c.title.as_str());
                        pairs.entry((u, w)).or_default().push((a.abs_diff(**b), name));
                    }
                }
            }
            let mut between: Vec<Value> = vec![];
            for ((a, b), g) in &pairs {
                let far = g.iter().max_by_key(|x| x.0).filter(|x| x.0 > 0);
                between.push(
                    json!({"a": a, "b": b, "both": g.len(), "gap": g.iter().map(|x| f64::from(x.0)).sum::<f64>() / g.len() as f64,
                    "far": far.map(|x| json!({"name": x.1, "gap": x.0}))}),
                );
            }
            between.sort_by(|a, b| a["gap"].as_f64().partial_cmp(&b["gap"].as_f64()).unwrap());
            let mine = hit.iter().flat_map(|p| &p.people).filter(|x| x.user == me).map(|x| x.seconds).sum::<f64>();
            js(json!({
                "sessions": hit.len(), "seconds": mine, "titles": s.len(), "spread": spread, "best": best(&s).iter().take(10).map(|x| x.json()).collect::<Vec<_>>(),
                "split": split(&s).iter().take(10).map(|x| x.json()).collect::<Vec<_>>(), "between": between,
                "people": people(app, &c, hit.iter().flat_map(|p| &p.people).map(|s| s.user.as_str()).collect())?,
            }))
        }
        "group.get" => {
            let a: Id = de(v)?;
            let c = app.db.lock();
            let (all, o) = (plays(&c, me)?, opinions(&c, me)?);
            let p = all.iter().find(|p| p.id == a.id).ok_or_else(ApiError::hidden)?;
            let mut r = row(p, me, &o);
            for x in r["people"].as_array_mut().into_iter().flatten() {
                let u = x["user"].as_str().unwrap_or_default().to_string();
                let said = p.title.as_ref().and_then(|t| o.get(&(u.clone(), t.clone())));
                x["review"] = json!(said.map_or("", |s| s.1.as_str()));
                x["times"] = json!(said.map_or(0, |s| s.2));
            }
            let who = people(app, &c, p.people.iter().map(|s| s.user.as_str()).collect())?;
            let others: Vec<Value> =
                all.iter().filter(|x| x.id != p.id && x.key() == p.key()).take(100).map(|x| row(x, me, &o)).collect();
            js(json!({"play": r, "people": who, "others": others}))
        }
        // Takes only the reader out. Everyone else keeps their own evening.
        "group.leave" => {
            let a: Id = de(v)?;
            let mut g = app.db.lock();
            let c = g.transaction()?;
            let n = c.execute("UPDATE seats SET hidden=1,together=0 WHERE play=? AND user=?", [&a.id, me])?;
            if n == 0 {
                return Err(ApiError::hidden());
            }
            c.execute("DELETE FROM beside WHERE play=?1 AND (user=?2 OR other=?2)", [&a.id, me])?;
            c.commit()?;
            js(json!({}))
        }
        "group.privacy" => {
            #[derive(Deserialize)]
            struct A {
                hidden: Option<bool>,
                #[serde(default)]
                past: bool,
            }
            let a: A = de(v)?;
            let mut g = app.db.lock();
            let c = g.transaction()?;
            match a.hidden {
                Some(true) => c.execute("INSERT OR IGNORE INTO unlisted VALUES(?)", [me])?,
                Some(false) => c.execute("DELETE FROM unlisted WHERE user=?", [me])?,
                None => 0,
            };
            if a.hidden == Some(true) && a.past {
                c.execute("UPDATE seats SET hidden=1,together=0 WHERE user=?", [me])?;
                c.execute("DELETE FROM beside WHERE user=?1 OR other=?1", [me])?;
            }
            let h: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM unlisted WHERE user=?)", [me], |r| r.get(0))?;
            c.commit()?;
            js(json!({"hidden": h}))
        }
        _ => Err(ApiError(axum::http::StatusCode::NOT_FOUND, format!("Unknown method {method}."))),
    }
}
