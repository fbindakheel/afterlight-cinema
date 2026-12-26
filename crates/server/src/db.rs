use anyhow::{Result, bail};
use rusqlite::Connection;
use std::path::Path;

/// Ordered, append-only. Each entry runs once, inside a transaction.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE users(id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE COLLATE NOCASE, display_name TEXT NOT NULL,
  avatar TEXT, status TEXT NOT NULL DEFAULT '', pass TEXT NOT NULL, created INTEGER NOT NULL);
CREATE TABLE sessions(hash BLOB PRIMARY KEY, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, expires INTEGER NOT NULL);
CREATE TABLE rooms(id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', artwork TEXT,
  temporary INTEGER NOT NULL DEFAULT 0, pass TEXT, member_limit INTEGER NOT NULL DEFAULT 20, perms TEXT NOT NULL,
  autoplay INTEGER NOT NULL DEFAULT 1, smart_pause INTEGER NOT NULL DEFAULT 1, pause_on_leave INTEGER NOT NULL DEFAULT 0, playback TEXT NOT NULL, created INTEGER NOT NULL);
CREATE TABLE members(room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role TEXT NOT NULL, joined INTEGER NOT NULL, read_at INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(room,user));
CREATE INDEX members_user ON members(user);
CREATE TABLE invites(code TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, by TEXT NOT NULL,
  expires INTEGER, uses_left INTEGER);
CREATE TABLE media(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, hash TEXT NOT NULL, size INTEGER NOT NULL,
  name TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, season INTEGER, episode INTEGER, year INTEGER, info TEXT NOT NULL,
  uploader TEXT NOT NULL, created INTEGER NOT NULL, thumb BLOB, manifest BLOB NOT NULL, intro_a REAL, intro_b REAL, credits REAL, UNIQUE(room,hash));
CREATE TABLE sources(hash TEXT NOT NULL, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, PRIMARY KEY(hash,user));
CREATE TABLE subs(id TEXT PRIMARY KEY, media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, lang TEXT NOT NULL, format TEXT NOT NULL,
  origin TEXT NOT NULL, detail TEXT NOT NULL, flagged INTEGER NOT NULL, cues INTEGER NOT NULL, body TEXT NOT NULL, created INTEGER NOT NULL);
CREATE INDEX subs_media ON subs(media);
CREATE TABLE queue(room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  pos INTEGER NOT NULL, PRIMARY KEY(room,media));
CREATE TABLE messages(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, author TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  text TEXT NOT NULL, reply_to TEXT, media_time REAL, media TEXT, image TEXT, attachment TEXT, created INTEGER NOT NULL, edited INTEGER NOT NULL DEFAULT 0);
CREATE INDEX messages_room ON messages(room, created);
CREATE TABLE reactions(message TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE, user TEXT NOT NULL, emoji TEXT NOT NULL, PRIMARY KEY(message,user,emoji));
CREATE TABLE watchlist(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, title TEXT NOT NULL, kind TEXT NOT NULL,
  genre TEXT NOT NULL, year INTEGER, minutes INTEGER, note TEXT NOT NULL, added_by TEXT NOT NULL, watched INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
CREATE TABLE votes(item TEXT NOT NULL REFERENCES watchlist(id) ON DELETE CASCADE, user TEXT NOT NULL, PRIMARY KEY(item,user));
CREATE TABLE ratings(media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, user TEXT NOT NULL, stars INTEGER NOT NULL, PRIMARY KEY(media,user));
CREATE TABLE history(user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
  media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, seconds REAL NOT NULL, together REAL NOT NULL, position REAL NOT NULL,
  completed INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL, PRIMARY KEY(user,room,media));
CREATE TABLE parties(id TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, title TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE activity(room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, at INTEGER NOT NULL, user TEXT NOT NULL, what TEXT NOT NULL);
CREATE INDEX activity_room ON activity(room, at);
"#,
    r#"
-- 0.3: ratings. Nothing above changes, so everything saved before stays as it was.
CREATE TABLE titles(id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('movie','tv','anime')), series INTEGER NOT NULL, title TEXT NOT NULL,
  norm TEXT NOT NULL, norm_original TEXT NOT NULL, year INTEGER, runtime INTEGER, genres TEXT NOT NULL DEFAULT '[]', source TEXT NOT NULL,
  made_by TEXT, doc TEXT NOT NULL, fetched INTEGER NOT NULL);
CREATE INDEX titles_norm ON titles(norm);
CREATE TABLE title_ids(ext TEXT PRIMARY KEY, title TEXT NOT NULL REFERENCES titles(id) ON DELETE CASCADE);
CREATE INDEX title_ids_title ON title_ids(title);
CREATE TABLE library(user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, title TEXT NOT NULL REFERENCES titles(id),
  watched INTEGER NOT NULL DEFAULT 0, rating INTEGER CHECK(rating BETWEEN 1 AND 10), favorite INTEGER NOT NULL DEFAULT 0, wanted INTEGER NOT NULL DEFAULT 0,
  review TEXT NOT NULL DEFAULT '', visibility TEXT NOT NULL DEFAULT 'friends' CHECK(visibility IN ('private','friends','public')),
  rated_at INTEGER, added INTEGER NOT NULL, changed INTEGER NOT NULL, PRIMARY KEY(user,title));
CREATE INDEX library_title ON library(title);
CREATE INDEX library_changed ON library(user, changed);
CREATE TABLE watches(id TEXT PRIMARY KEY, user TEXT NOT NULL, title TEXT NOT NULL, day TEXT, at INTEGER NOT NULL,
  FOREIGN KEY(user,title) REFERENCES library(user,title) ON DELETE CASCADE);
CREATE INDEX watches_entry ON watches(user, title);
CREATE TABLE library_defaults(user TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, visibility TEXT NOT NULL);
CREATE TABLE media_titles(media TEXT PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE, title TEXT REFERENCES titles(id), at INTEGER NOT NULL);
CREATE TABLE media_frames(media TEXT PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE, jpeg BLOB NOT NULL);
CREATE TABLE rating_asked(user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, PRIMARY KEY(user,media));
CREATE TABLE catalog_cache(url TEXT PRIMARY KEY, body TEXT NOT NULL, at INTEGER NOT NULL);
"#,
    r#"
-- 0.3: shared subtitle timing. The body stays as it was added; how to move it is kept beside it.
ALTER TABLE subs ADD COLUMN by_user TEXT NOT NULL DEFAULT '';
ALTER TABLE subs ADD COLUMN hash TEXT NOT NULL DEFAULT '';
ALTER TABLE subs ADD COLUMN rev INTEGER NOT NULL DEFAULT 1;
ALTER TABLE subs ADD COLUMN pieces TEXT NOT NULL DEFAULT '[]';
ALTER TABLE subs ADD COLUMN shift REAL NOT NULL DEFAULT 0;
ALTER TABLE subs ADD COLUMN confidence INTEGER;
"#,
    r#"
-- 0.4: ways to watch. Rooms that already exist keep letting everyone download without asking.
ALTER TABLE rooms ADD COLUMN rules TEXT NOT NULL DEFAULT '{}';
CREATE TABLE grants(media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  state TEXT NOT NULL CHECK(state IN ('asked','granted','denied','paused','done')), by_user TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL, PRIMARY KEY(media,user));
CREATE TABLE prints(hash TEXT PRIMARY KEY, data BLOB NOT NULL, at INTEGER NOT NULL);
"#,
    r#"
-- 0.5: openings and endings found by sound. Everything that is there already was set by a person.
ALTER TABLE media ADD COLUMN credits_end REAL;
ALTER TABLE media ADD COLUMN intro_sure INTEGER;
ALTER TABLE media ADD COLUMN credits_sure INTEGER;
ALTER TABLE media ADD COLUMN intro_hand INTEGER NOT NULL DEFAULT 0;
ALTER TABLE media ADD COLUMN credits_hand INTEGER NOT NULL DEFAULT 0;
UPDATE media SET intro_hand=1 WHERE intro_a IS NOT NULL;
UPDATE media SET credits_hand=1 WHERE credits IS NOT NULL;
"#,
    r#"
-- 0.5: how much of the film a track covers while it is being made.
ALTER TABLE subs ADD COLUMN part REAL;
"#,
    r#"
-- 0.5: each sitting, who was there and for how long. It keeps the names it needs, so it outlives the file and the room.
CREATE TABLE plays(id TEXT PRIMARY KEY, room TEXT NOT NULL, room_name TEXT NOT NULL, media TEXT NOT NULL, title TEXT REFERENCES titles(id),
  name TEXT NOT NULL, kind TEXT NOT NULL, season INTEGER, episode INTEGER, duration REAL NOT NULL, solo INTEGER NOT NULL,
  rough INTEGER NOT NULL DEFAULT 0, started INTEGER NOT NULL, last INTEGER NOT NULL);
CREATE INDEX plays_media ON plays(room,media,last);
CREATE TABLE seats(play TEXT NOT NULL REFERENCES plays(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  seconds REAL NOT NULL, together REAL NOT NULL, position REAL NOT NULL, completed INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
  hidden INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(play,user));
CREATE INDEX seats_user ON seats(user,last);
CREATE TABLE beside(play TEXT NOT NULL REFERENCES plays(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  other TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, seconds REAL NOT NULL, PRIMARY KEY(play,user,other));
CREATE TABLE unlisted(user TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE);
-- Earlier versions kept one running total per film. Those become one record each, marked as rough.
INSERT INTO plays SELECT 'old-'||h.room||'-'||h.media,h.room,r.name,h.media,t.title,m.title,CASE WHEN m.episode IS NULL THEN 'movie' ELSE 'tv' END,
  m.season,m.episode,coalesce(json_extract(m.info,'$.duration'),0),0,1,min(h.first),max(h.last)
  FROM history h JOIN rooms r ON r.id=h.room JOIN media m ON m.id=h.media LEFT JOIN media_titles t ON t.media=h.media WHERE h.together>=1 GROUP BY h.room,h.media;
INSERT INTO seats SELECT 'old-'||room||'-'||media,user,min(together,seconds),min(together,seconds),position,completed,first,last,0 FROM history WHERE together>=1;
INSERT INTO plays SELECT 'own-'||h.user||'-'||h.media,h.room,r.name,h.media,t.title,m.title,CASE WHEN m.episode IS NULL THEN 'movie' ELSE 'tv' END,
  m.season,m.episode,coalesce(json_extract(m.info,'$.duration'),0),1,1,h.first,h.last
  FROM history h JOIN rooms r ON r.id=h.room JOIN media m ON m.id=h.media LEFT JOIN media_titles t ON t.media=h.media WHERE h.seconds-h.together>=1;
INSERT INTO seats SELECT 'own-'||user||'-'||media,user,seconds-together,0,position,completed AND together<1,first,last,0 FROM history WHERE seconds-together>=1;
"#,
    r#"
-- 0.6: who offers a file, and how it sounds, belong to one room's entry. Knowing a file's fingerprint opens nothing elsewhere.
CREATE TABLE holders(media TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, PRIMARY KEY(media,user));
INSERT INTO holders SELECT m.id,s.user FROM sources s JOIN media m ON m.hash=s.hash JOIN members b ON b.room=m.room AND b.user=s.user;
CREATE TABLE media_prints(media TEXT PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE, data BLOB NOT NULL, at INTEGER NOT NULL);
INSERT INTO media_prints SELECT m.id,p.data,p.at FROM prints p JOIN media m ON m.hash=p.hash;
DROP TABLE sources;
DROP TABLE prints;
"#,
    r#"
-- 0.6: sign-ins people can see and end, blocking, two-step sign-in, and a short history of what matters for safety.
ALTER TABLE sessions ADD COLUMN id TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN created INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN device TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN addr TEXT NOT NULL DEFAULT '';
-- Opened by the app on the host's own PC, and good only there.
ALTER TABLE sessions ADD COLUMN here INTEGER NOT NULL DEFAULT 0;
UPDATE sessions SET id=lower(hex(randomblob(9))), created=expires-5184000000, seen=unixepoch()*1000;
ALTER TABLE users ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN totp BLOB;
ALTER TABLE users ADD COLUMN totp_new BLOB;
ALTER TABLE users ADD COLUMN totp_step INTEGER NOT NULL DEFAULT 0;
CREATE TABLE recovery(user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, hash BLOB NOT NULL, PRIMARY KEY(user,hash));
CREATE TABLE security(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, kind TEXT NOT NULL, user TEXT, addr TEXT NOT NULL, detail TEXT NOT NULL);
"#,
    r#"
-- 0.6: someone who runs a room lets new people in. That holds for the rooms there are already; whoever is in them stays.
ALTER TABLE rooms ADD COLUMN ask INTEGER NOT NULL DEFAULT 1;
CREATE TABLE knocks(room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  state TEXT NOT NULL CHECK(state IN ('asked','denied')), at INTEGER NOT NULL, PRIMARY KEY(room,user));
CREATE TABLE bans(room TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE, user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  by_user TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(room,user));
-- Accounts made with an invitation that hasn't been used to join yet, so one for a single person makes a single account.
CREATE TABLE arrivals(user TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, code TEXT NOT NULL);
-- Invitations that never ended get an end.
UPDATE invites SET expires=unixepoch()*1000+2592000000 WHERE expires IS NULL;
"#,
    r#"
-- 0.6: tokens are exchanged now and then, and a sign-in lasts a month at most.
ALTER TABLE sessions ADD COLUMN next BLOB;
ALTER TABLE sessions ADD COLUMN prev BLOB;
ALTER TABLE sessions ADD COLUMN turned INTEGER NOT NULL DEFAULT 0;
CREATE INDEX session_next ON sessions(next);
CREATE INDEX session_prev ON sessions(prev);
CREATE UNIQUE INDEX session_id ON sessions(id);
UPDATE sessions SET expires=min(expires,unixepoch()*1000+2592000000);
"#,
    r#"
-- 0.6: every token that was ever exchanged, so a stolen one gives itself away however often it was exchanged since.
CREATE TABLE spent(hash BLOB PRIMARY KEY, session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE) WITHOUT ROWID;
CREATE INDEX spent_session ON spent(session);
-- What each person's messages take up can be added up without reading them.
CREATE INDEX messages_size ON messages(author, length(cast(image AS BLOB)), length(cast(text AS BLOB)));
"#,
];

pub fn open(path: Option<&Path>) -> Result<Connection> {
    let mut c = match path {
        Some(p) => Connection::open(p)?,
        None => Connection::open_in_memory()?,
    };
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=4000; PRAGMA temp_store=MEMORY;")?;
    migrate(&mut c, MIGRATIONS)?;
    Ok(c)
}

/// Before an update changes the data, a copy stays beside it, so the version before can be put back with its own data.
/// Without room for one, the update still goes ahead: every step is undone if it fails.
fn keep_a_copy(c: &Connection, have: usize) {
    let Some(p) = c.path().filter(|p| !p.is_empty()).map(std::path::PathBuf::from) else { return };
    let to = p.with_extension(format!("before-update-{have}.db"));
    let part = to.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let done = c.execute("VACUUM INTO ?", [part.to_string_lossy()]).is_ok() && std::fs::rename(&part, &to).is_ok();
    if !done {
        let _ = std::fs::remove_file(&part);
        tracing::warn!("no copy of the data was made before updating it");
    }
}

pub fn migrate(c: &mut Connection, steps: &[&str]) -> Result<()> {
    let have: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if have > steps.len() {
        bail!("This data was created by a newer version of Afterlight Cinema.");
    }
    if have > 0 && have < steps.len() {
        keep_a_copy(c, have);
    }
    for (i, sql) in steps.iter().enumerate().skip(have) {
        let tx = c.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A database from 0.1/0.2 with something in every kind of table keeps all of it.
    #[test]
    fn existing_data_survives_the_ratings_update() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        migrate(&mut c, &MIGRATIONS[..1]).unwrap();
        c.execute_batch(
            "INSERT INTO users VALUES('u','n','N',NULL,'','x',1); INSERT INTO rooms(id,name,perms,playback,created) VALUES('r','R','{}','{}',1);
             INSERT INTO members VALUES('r','u','owner',1,0); INSERT INTO media(id,room,hash,size,name,kind,title,info,uploader,created,manifest) VALUES('m','r','h',1,'f','video','T','{}','u',1,x'00');
             INSERT INTO ratings VALUES('m','u',4); INSERT INTO subs VALUES('s','m','ar','srt','imported','a.srt',0,1,'x',1); INSERT INTO history VALUES('u','r','m',60,0,60,1,1,2); INSERT INTO watchlist VALUES('w','r','T','movie','',NULL,NULL,'','u',0,1);",
        )
        .unwrap();
        migrate(&mut c, MIGRATIONS).unwrap();
        for (t, n) in [
            ("users", 1),
            ("rooms", 1),
            ("members", 1),
            ("media", 1),
            ("ratings", 1),
            ("subs", 1),
            ("history", 1),
            ("watchlist", 1),
            ("library", 0),
            ("plays", 1),
            ("seats", 1),
        ] {
            let have: i64 = c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).unwrap();
            assert_eq!(have, n, "{t}");
        }
    }
    #[test]
    fn the_version_before_can_have_its_data_back() {
        let d = tempfile::tempdir().unwrap();
        let (p, kept) = (d.path().join("server.db"), d.path().join("server.before-update-1.db"));
        let old = |p: &Path| {
            let mut c = Connection::open(p).unwrap();
            migrate(&mut c, &MIGRATIONS[..1]).map(|_| c)
        };
        let c = old(&p).unwrap();
        assert!(!kept.exists(), "new data needs no copy");
        c.execute("INSERT INTO users VALUES('u','n','N',NULL,'','x',1)", []).unwrap();
        drop(c);
        drop(open(Some(&p)).unwrap());
        assert!(old(&p).is_err(), "the old version refuses the new data");
        let n: i64 = old(&kept).unwrap().query_row("SELECT count(*) FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        std::fs::remove_file(&kept).unwrap();
        drop(open(Some(&p)).unwrap());
        assert!(!kept.exists(), "nothing changed, so nothing is copied");
    }
    #[test]
    fn failed_migration_rolls_back() {
        let mut c = Connection::open_in_memory().unwrap();
        assert!(migrate(&mut c, &["CREATE TABLE a(x);", "CREATE TABLE b(x); BROKEN;"]).is_err());
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 1);
        assert!(c.prepare("SELECT * FROM b").is_err());
        migrate(&mut c, &["", "CREATE TABLE b(x);"]).unwrap();
        assert!(migrate(&mut c, &[""]).is_err(), "refuses to open newer data");
    }
}
