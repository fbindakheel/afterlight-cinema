//! What people have watched and what they thought of it. Who may see an entry is decided here, in SQL,
//! so nothing private ever leaves this computer.
use crate::{
    ApiError, App, R, auth,
    rpc::{de, js, text, user},
};
use afterlight_protocol::*;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// Whether reader `?1` may see library row `l`. Friends are people who share a room.
pub(crate) const VISIBLE: &str = "(l.user=?1 OR l.visibility='public' OR (l.visibility='friends' AND EXISTS(\
SELECT 1 FROM members a JOIN members b ON a.room=b.room WHERE a.user=?1 AND b.user=l.user)))";
const FRIEND: &str = "EXISTS(SELECT 1 FROM members a JOIN members b ON a.room=b.room WHERE a.user=?1 AND b.user=l.user)";
const PAGE: u32 = 60;

pub(crate) fn friends_of(c: &Connection, me: &str) -> R<Vec<String>> {
    let mut q =
        c.prepare_cached("SELECT DISTINCT b.user FROM members a JOIN members b ON a.room=b.room WHERE a.user=?1 AND b.user<>?1")?;
    Ok(q.query_map([me], |r| r.get(0))?.collect::<Result<_, _>>()?)
}

/// Days since 1970 to a calendar date (Howard Hinnant's algorithm), and back.
pub(crate) fn day_string(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}
pub(crate) fn today() -> i64 {
    now_ms() / 86_400_000
}
/// Accepts a real date that isn't in the future anywhere on Earth.
fn good_day(s: &str) -> R<String> {
    let bad = || ApiError::bad("That date isn't valid.");
    let p: Vec<i64> = s.split('-').map(|x| x.parse().map_err(|_| bad())).collect::<R<_>>()?;
    let [y, m, d] = p[..] else { return Err(bad()) };
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let (era, yoe) = (y2.div_euclid(400), y2.rem_euclid(400));
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
    if !(1900..=9999).contains(&y) || day_string(days) != s {
        return Err(bad());
    }
    if days > today() + 1 {
        return Err(ApiError::bad("The date watched can't be in the future."));
    }
    Ok(s.into())
}

const MINE: &str = "l.watched,l.rating,l.favorite,l.wanted,l.review,l.visibility,l.rated_at,\
(SELECT max(day) FROM watches w WHERE w.user=l.user AND w.title=l.title),(SELECT count(*) FROM watches w WHERE w.user=l.user AND w.title=l.title)";
fn mine_row(r: &Row, i: usize) -> rusqlite::Result<Mine> {
    Ok(Mine {
        watched: r.get(i)?,
        rating: r.get(i + 1)?,
        favorite: r.get(i + 2)?,
        wanted: r.get(i + 3)?,
        review: r.get(i + 4)?,
        visibility: r.get(i + 5)?,
        rated_at: r.get(i + 6)?,
        last: r.get(i + 7)?,
        times: r.get(i + 8)?,
    })
}
pub(crate) fn title_of(c: &Connection, key: &str) -> R<Option<String>> {
    Ok(c.prepare_cached("SELECT title FROM title_ids WHERE ext=?")?.query_row([key], |r| r.get(0)).optional()?)
}
/// Adds the reader's own record and their friends' average to cards that came from anywhere.
pub(crate) fn annotate(c: &Connection, me: &str, cards: &mut [Card]) -> R<()> {
    let mut own = c.prepare_cached(&format!("SELECT {MINE} FROM library l WHERE l.user=? AND l.title=?"))?;
    let mut avg = c.prepare_cached(&format!(
        "SELECT avg(l.rating),count(l.rating) FROM library l WHERE l.title=?2 AND l.user<>?1 AND {FRIEND} AND {VISIBLE}"
    ))?;
    for k in cards {
        let Some(t) = title_of(c, &k.key)? else { continue };
        k.mine = own.query_row([me, &t], |r| mine_row(r, 0)).optional()?;
        k.friends = avg.query_row([me, &t], |r| Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, u32>(1)?)))?.into_pair();
    }
    Ok(())
}
trait Pair {
    fn into_pair(self) -> Option<(f64, u32)>;
}
impl Pair for (Option<f64>, u32) {
    fn into_pair(self) -> Option<(f64, u32)> {
        self.0.map(|a| (a, self.1))
    }
}
pub(crate) fn watches(c: &Connection, me: &str, title: &str) -> R<Vec<Watch>> {
    let mut q = c.prepare_cached("SELECT id,day FROM watches WHERE user=? AND title=? ORDER BY day IS NULL,day DESC,at DESC")?;
    Ok(q.query_map([me, title], |r| Ok(Watch { id: r.get(0)?, day: r.get(1)? }))?.collect::<Result<_, _>>()?)
}
pub(crate) fn friend_ratings(app: &App, c: &Connection, me: &str, title: &str) -> R<Vec<FriendRating>> {
    let mut q = c.prepare_cached(&format!("SELECT l.user,{MINE} FROM library l WHERE l.title=?2 AND l.user<>?1 AND {VISIBLE} AND (l.watched OR l.rating IS NOT NULL) ORDER BY l.rating DESC NULLS LAST,l.changed DESC LIMIT 50"))?;
    let rows: Vec<(String, Mine)> = q.query_map([me, title], |r| Ok((r.get(0)?, mine_row(r, 1)?)))?.collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(u, m)| {
            Ok(FriendRating { user: user(app, c, &u)?, rating: m.rating, review: m.review, favorite: m.favorite, last: m.last })
        })
        .collect()
}
fn default_visibility(c: &Connection, me: &str) -> R<String> {
    Ok(c.query_row("SELECT visibility FROM library_defaults WHERE user=?", [me], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| "friends".into()))
}
fn good_visibility(v: &str) -> R<()> {
    if ["private", "friends", "public"].contains(&v) { Ok(()) } else { Err(ApiError::bad("Unknown visibility.")) }
}

/// Applies only the fields that were sent. One transaction, so a rating is never saved without its watch.
pub(crate) fn save(app: &App, me: &str, title: &str, v: &Value) -> R<Mine> {
    let bad = |what: &str| ApiError::bad(format!("Invalid {what}."));
    let flag = |k: &str| -> R<Option<bool>> {
        match &v[k] {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(*b)),
            _ => Err(bad(k)),
        }
    };
    let (watched, again, favorite, wanted) = (flag("watched")?, flag("again")?, flag("favorite")?, flag("wanted")?);
    let rating = match v.get("rating") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(x) => Some(Some(
            x.as_u64().filter(|n| (1..=10).contains(n)).ok_or_else(|| ApiError::bad("Ratings are whole numbers from 1 to 10."))?
                as u32,
        )),
    };
    let day = match v["day"].as_str() {
        Some(d) => Some(good_day(d)?),
        None if v["day"].is_null() => None,
        None => return Err(bad("day")),
    };
    let review = match &v["review"] {
        Value::Null => None,
        Value::String(s) => Some(text(s, 2000, "Reviews")?),
        _ => return Err(bad("review")),
    };
    let visibility = v["visibility"].as_str();
    if let Some(x) = visibility {
        good_visibility(x)?;
    }
    if watched == Some(false) && matches!(rating, Some(Some(_))) {
        return Err(ApiError::bad("Rate it after you've watched it."));
    }

    let (mine, tell) = {
        let mut g = app.db.lock();
        let c = g.transaction()?;
        let now = now_ms();
        c.execute(
            "INSERT OR IGNORE INTO library(user,title,visibility,added,changed) VALUES(?,?,?,?,?)",
            params![me, title, default_visibility(&c, me)?, now, now],
        )?;
        let was: bool = c.query_row("SELECT watched FROM library WHERE user=? AND title=?", [me, title], |r| r.get(0))?;
        // Rating something means you've seen it.
        let seen = watched == Some(true) || matches!(rating, Some(Some(_)));
        if watched == Some(false) {
            c.execute("DELETE FROM watches WHERE user=? AND title=?", [me, title])?;
            c.execute("UPDATE library SET watched=0,rating=NULL,rated_at=NULL WHERE user=? AND title=?", [me, title])?;
        } else if seen || again == Some(true) {
            c.execute("UPDATE library SET watched=1,wanted=0 WHERE user=? AND title=?", [me, title])?;
            if !was || again == Some(true) {
                let n: i64 = c.query_row("SELECT count(*) FROM watches WHERE user=? AND title=?", [me, title], |r| r.get(0))?;
                if n >= 1000 {
                    return Err(ApiError::bad("That's more often than anyone can watch it."));
                }
                c.execute("INSERT INTO watches VALUES(?,?,?,?,?)", params![auth::random_id(), me, title, day, now])?;
            }
        }
        if let Some(x) = rating {
            c.execute(
                "UPDATE library SET rating=?1,rated_at=CASE WHEN ?1 IS NULL THEN NULL ELSE ?2 END WHERE user=?3 AND title=?4",
                params![x, now, me, title],
            )?;
        }
        for (col, x) in [("favorite", favorite), ("wanted", wanted)] {
            if let Some(x) = x {
                c.execute(&format!("UPDATE library SET {col}=? WHERE user=? AND title=?"), params![x, me, title])?;
            }
        }
        if let Some(x) = &review {
            c.execute("UPDATE library SET review=? WHERE user=? AND title=?", [x, me, title])?;
        }
        if let Some(x) = visibility {
            c.execute("UPDATE library SET visibility=? WHERE user=? AND title=?", [x, me, title])?;
        }
        c.execute("UPDATE library SET changed=? WHERE user=? AND title=?", params![now, me, title])?;
        let mine =
            c.query_row(&format!("SELECT {MINE} FROM library l WHERE user=? AND title=?"), [me, title], |r| mine_row(r, 0))?;
        if !mine.watched && mine.rating.is_none() && !mine.favorite && !mine.wanted && mine.review.is_empty() {
            c.execute("DELETE FROM library WHERE user=? AND title=?", [me, title])?;
        }
        let tell = friends_of(&c, me)?;
        c.commit()?;
        (mine, tell)
    };
    // Carries no detail: each person re-reads what they're allowed to see.
    let ev = json!({"t":"changed","part":"library"});
    app.send(me, &ev);
    for u in tell {
        app.send(&u, &ev);
    }
    Ok(mine)
}

pub(crate) fn card(doc: &str) -> Card {
    serde_json::from_str::<TitleInfo>(doc).map(|t| t.card).unwrap_or_default()
}
pub(crate) fn brief(mut k: Card) -> Card {
    k.overview.clear();
    k
}

pub(crate) fn call(app: &App, me: &str, method: &str, v: Value) -> R<Value> {
    match method {
        "lib.list" => {
            #[derive(Deserialize)]
            struct A {
                user: Option<String>,
                #[serde(default)]
                q: String,
                #[serde(default)]
                kind: String,
                #[serde(default)]
                genre: String,
                #[serde(default)]
                show: String,
                #[serde(default)]
                sort: String,
                #[serde(default)]
                offset: u32,
            }
            let a: A = de(v)?;
            let who = a.user.as_deref().unwrap_or(me);
            let show = match a.show.as_str() {
                "wanted" => "l.wanted=1",
                "favorites" => "l.favorite=1",
                "unrated" => "l.watched=1 AND l.rating IS NULL",
                "rated" => "l.rating IS NOT NULL",
                _ => "(l.watched=1 OR l.rating IS NOT NULL)",
            };
            let sort = match a.sort.as_str() {
                "rating" => "l.rating DESC NULLS LAST,l.rated_at DESC",
                "rating-low" => "l.rating ASC NULLS LAST,l.rated_at DESC",
                "rated" => "l.rated_at DESC NULLS LAST",
                "year" => "t.year DESC NULLS LAST,t.title",
                "title" => "t.title COLLATE NOCASE",
                "added" => "l.added DESC",
                _ => "(SELECT max(day) FROM watches w WHERE w.user=l.user AND w.title=l.title) DESC NULLS LAST,l.changed DESC",
            };
            // Someone else's plans and favorites follow the same visibility as their ratings.
            let cond = format!(
                "l.user=?2 AND {VISIBLE} AND {show} AND (?3='' OR t.kind=?3) AND (?4='' OR EXISTS(SELECT 1 FROM json_each(t.genres) WHERE value=?4)) \
                 AND (t.title LIKE ?5 ESCAPE '\\' OR json_extract(t.doc,'$.card.original') LIKE ?5 ESCAPE '\\')"
            );
            let like = format!("%{}%", a.q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let c = app.db.lock();
            let args = params![me, who, a.kind, a.genre, like];
            let total: u32 =
                c.query_row(&format!("SELECT count(*) FROM library l JOIN titles t ON t.id=l.title WHERE {cond}"), args, |r| {
                    r.get(0)
                })?;
            let mut q = c.prepare(&format!(
                "SELECT t.doc,l.title,{MINE},t.runtime FROM library l JOIN titles t ON t.id=l.title WHERE {cond} ORDER BY {sort} LIMIT {PAGE} OFFSET {}",
                a.offset
            ))?;
            let rows: Vec<(String, String, Mine, Option<u32>)> =
                q.query_map(args, |r| Ok((r.get(0)?, r.get(1)?, mine_row(r, 2)?, r.get(11)?)))?.collect::<Result<_, _>>()?;
            let mut own = c.prepare_cached("SELECT rating FROM library WHERE user=? AND title=?")?;
            let items = rows
                .into_iter()
                .map(|(doc, t, m, runtime)| {
                    let yours: Option<u32> =
                        if who == me { None } else { own.query_row([me, &t], |r| r.get(0)).optional()?.flatten() };
                    Ok(json!({"card": brief(card(&doc)), "entry": m, "yours": yours, "runtime": runtime}))
                })
                .collect::<R<Vec<_>>>()?;
            let mut g = c.prepare(&format!("SELECT DISTINCT j.value FROM library l JOIN titles t ON t.id=l.title,json_each(t.genres) j WHERE l.user=?2 AND {VISIBLE} ORDER BY 1"))?;
            let genres: Vec<String> = g.query_map([me, who], |r| r.get(0))?.collect::<Result<_, _>>()?;
            js(json!({"items": items, "total": total, "genres": genres}))
        }
        "lib.unwatch" => {
            #[derive(Deserialize)]
            struct A {
                id: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            let title: String = c
                .query_row("SELECT title FROM watches WHERE id=? AND user=?", [&a.id, me], |r| r.get(0))
                .optional()?
                .ok_or_else(ApiError::hidden)?;
            let n: u32 = c.query_row("SELECT count(*) FROM watches WHERE user=? AND title=?", [me, &title], |r| r.get(0))?;
            if n < 2 {
                return Err(ApiError::bad("That's the only time on record. Mark it as not watched instead."));
            }
            c.execute("DELETE FROM watches WHERE id=? AND user=?", [&a.id, me])?;
            drop(c);
            app.send(me, &json!({"t":"changed","part":"library"}));
            js(json!({}))
        }
        "lib.defaults" => {
            #[derive(Deserialize)]
            struct A {
                visibility: Option<String>,
                #[serde(default)]
                existing: bool,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            if let Some(x) = &a.visibility {
                good_visibility(x)?;
                c.execute("INSERT OR REPLACE INTO library_defaults VALUES(?,?)", [me, x])?;
                if a.existing {
                    c.execute("UPDATE library SET visibility=? WHERE user=?", [x, me])?;
                }
            }
            let r = json!({"visibility": default_visibility(&c, me)?});
            let tell = if a.existing { friends_of(&c, me)? } else { vec![] };
            drop(c);
            for u in tell.iter().map(String::as_str).chain([me]) {
                app.send(u, &json!({"t":"changed","part":"library"}));
            }
            js(r)
        }
        "lib.friends" => friends(app, me),
        "lib.compare" => {
            #[derive(Deserialize)]
            struct A {
                user: String,
            }
            let a: A = de(v)?;
            let c = app.db.lock();
            if !friends_of(&c, me)?.contains(&a.user) {
                return Err(ApiError::hidden());
            }
            let mut q = c.prepare(&format!("SELECT t.doc,m.rating,l.rating,m.favorite AND l.favorite FROM library l JOIN library m ON m.title=l.title AND m.user=?1 JOIN titles t ON t.id=l.title WHERE l.user=?2 AND {VISIBLE} AND ((m.rating IS NOT NULL AND l.rating IS NOT NULL) OR (m.favorite AND l.favorite)) ORDER BY abs(coalesce(m.rating-l.rating,0)) DESC,t.title LIMIT 500"))?;
            type Both = (String, Option<u32>, Option<u32>, bool);
            let rows: Vec<Both> =
                q.query_map([me, &a.user], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
            let gaps: Vec<f64> = rows.iter().filter_map(|r| Some(f64::from(r.1?.abs_diff(r.2?)))).collect();
            js(
                json!({"user": user(app, &c, &a.user)?, "both": gaps.len(), "gap": (!gaps.is_empty()).then(|| gaps.iter().sum::<f64>() / gaps.len() as f64),
                "items": rows.into_iter().map(|(d, m, t, f)| json!({"card": brief(card(&d)), "yours": m, "theirs": t, "favorite": f})).collect::<Vec<_>>()}),
            )
        }
        "lib.stats" => stats(app, me, v["year"].as_i64()),
        _ => Err(ApiError(axum::http::StatusCode::NOT_FOUND, format!("Unknown method {method}."))),
    }
}

/// What friends watched and rated lately, only as far as each of them allows.
fn friends(app: &App, me: &str) -> R<Value> {
    let c = app.db.lock();
    let mut people = vec![];
    let mut n = c.prepare(&format!(
        "SELECT count(CASE WHEN l.watched THEN 1 END),count(l.rating),avg(l.rating) FROM library l WHERE l.user=?2 AND {VISIBLE}"
    ))?;
    for u in friends_of(&c, me)? {
        let (w, r, avg): (u32, u32, Option<f64>) = n.query_row([me, &u], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        people.push(json!({"user": user(app, &c, &u)?, "watched": w, "rated": r, "average": avg}));
    }
    let mut q = c.prepare(&format!("SELECT l.user,t.doc,{MINE},l.changed FROM library l JOIN titles t ON t.id=l.title WHERE l.user<>?1 AND {FRIEND} AND {VISIBLE} AND (l.watched OR l.rating IS NOT NULL) ORDER BY l.changed DESC LIMIT 40"))?;
    let rows: Vec<(String, String, Mine, i64)> =
        q.query_map([me], |r| Ok((r.get(0)?, r.get(1)?, mine_row(r, 2)?, r.get(11)?)))?.collect::<Result<_, _>>()?;
    let recent = rows
        .into_iter()
        .map(|(u, d, m, at)| Ok(json!({"user": user(app, &c, &u)?, "card": brief(card(&d)), "entry": m, "at": at})))
        .collect::<R<Vec<_>>>()?;
    js(json!({"people": people, "recent": recent}))
}
/// Titles friends think most of: how many rated it, then how highly.
pub(crate) fn popular_with_friends(c: &Connection, me: &str, kind: &str, offset: u32) -> R<Vec<Card>> {
    let mut q = c.prepare(&format!("SELECT t.doc FROM library l JOIN titles t ON t.id=l.title WHERE l.user<>?1 AND {FRIEND} AND {VISIBLE} AND (?2='' OR t.kind=?2) AND (l.watched OR l.rating IS NOT NULL) GROUP BY t.id HAVING avg(l.rating) IS NULL OR avg(l.rating)>=6 ORDER BY count(*) DESC,avg(l.rating) DESC LIMIT 20 OFFSET {offset}"))?;
    Ok(q.query_map([me, kind], |r| r.get::<_, String>(0))?.map(|d| d.map(|d| card(&d))).collect::<Result<_, _>>()?)
}

fn stats(app: &App, me: &str, year: Option<i64>) -> R<Value> {
    let c = app.db.lock();
    let mut q = c.prepare(&format!("SELECT t.kind,t.series,t.year,t.runtime,t.genres,t.doc,{MINE} FROM library l JOIN titles t ON t.id=l.title WHERE l.user=?1 AND l.watched=1"))?;
    struct T {
        kind: String,
        series: bool,
        year: Option<i64>,
        runtime: Option<u64>,
        genres: Vec<String>,
        doc: String,
        m: Mine,
    }
    let all: Vec<T> = q
        .query_map([me], |r| {
            Ok(T {
                kind: r.get(0)?,
                series: r.get(1)?,
                year: r.get(2)?,
                runtime: r.get::<_, Option<i64>>(3)?.map(|x| x.max(0) as u64),
                genres: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                doc: r.get(5)?,
                m: mine_row(r, 6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let count = |f: &dyn Fn(&T) -> bool| all.iter().filter(|t| f(t)).count();
    let ratings: Vec<u32> = all.iter().filter_map(|t| t.m.rating).collect();
    let mut spread = [0u32; 10];
    for r in &ratings {
        spread[*r as usize - 1] += 1;
    }
    let mut genres: HashMap<&str, u32> = HashMap::new();
    let mut decades: BTreeMap<i64, u32> = BTreeMap::new();
    for t in &all {
        for g in &t.genres {
            *genres.entry(g).or_default() += 1;
        }
        if let Some(y) = t.year {
            *decades.entry(y / 10 * 10).or_default() += 1;
        }
    }
    let mut genres: Vec<_> = genres.into_iter().collect();
    genres.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    // A tie goes to the more recent decade.
    let decade = decades.iter().max_by_key(|(d, n)| (**n, **d)).map(|x| *x.0);
    let films: Vec<&T> = all.iter().filter(|t| !t.series).collect();
    let minutes: u64 = films.iter().filter_map(|t| Some(t.runtime? * u64::from(t.m.times.max(1)))).sum();

    let mut q = c.prepare(
        "SELECT substr(day,1,4),substr(day,6,2),count(*) FROM watches WHERE user=? AND day IS NOT NULL GROUP BY 1,2 ORDER BY 1,2",
    )?;
    let months: Vec<(i64, usize, u32)> = q
        .query_map([me], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?)))?
        .flatten()
        .filter_map(|(y, m, n)| Some((y.parse().ok()?, m.parse().ok()?, n)))
        .collect();
    let mut years: BTreeMap<i64, u32> = BTreeMap::new();
    for (y, _, n) in &months {
        *years.entry(*y).or_default() += n;
    }
    let show = year.or_else(|| years.keys().last().copied());
    let mut by_month = [0u32; 12];
    for (y, m, n) in &months {
        if Some(*y) == show && (1..=12).contains(m) {
            by_month[m - 1] = *n;
        }
    }
    let undated: u32 = c.query_row("SELECT count(*) FROM watches WHERE user=? AND day IS NULL", [me], |r| r.get(0))?;
    let tracked: f64 = c.query_row("SELECT coalesce(sum(seconds),0) FROM history WHERE user=?", [me], |r| r.get(0))?;
    let mut best: Vec<&T> = all.iter().filter(|t| t.m.rating.is_some()).collect();
    best.sort_by_key(|t| (std::cmp::Reverse(t.m.rating), std::cmp::Reverse(t.m.rated_at)));
    js(json!({
        "watched": all.len(), "rated": ratings.len(),
        "movies": count(&|t| t.kind == "movie"), "tv": count(&|t| t.kind == "tv"), "anime": count(&|t| t.kind == "anime"),
        "average": (!ratings.is_empty()).then(|| f64::from(ratings.iter().sum::<u32>()) / ratings.len() as f64),
        "masterpieces": spread[9], "favorites": count(&|t| t.m.favorite), "spread": spread,
        "genre": genres.first().map(|g| g.0), "genres": genres.iter().take(8).map(|g| json!({"name": g.0, "count": g.1})).collect::<Vec<_>>(),
        "decade": decade, "decades": decades.iter().map(|d| json!({"decade": d.0, "count": d.1})).collect::<Vec<_>>(),
        "film_minutes": minutes, "films_without_length": films.iter().filter(|t| t.runtime.is_none()).count(), "tracked_seconds": tracked,
        "years": years.iter().map(|y| json!({"year": y.0, "count": y.1})).collect::<Vec<_>>(), "year": show, "months": by_month, "undated": undated,
        "best": best.iter().take(10).map(|t| { let mut k = brief(card(&t.doc)); k.mine = Some(t.m.clone()); k }).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(
            (day_string(0), day_string(20_446), day_string(-1)),
            ("1970-01-01".into(), "2025-12-24".into(), "1969-12-31".into())
        );
        assert!(good_day("2024-02-29").is_ok());
        for d in ["2023-02-29", "2024-13-01", "24-1-1", "2999-01-01", "x", "2024-1-05"] {
            assert!(good_day(d).is_err(), "{d}");
        }
    }
}
