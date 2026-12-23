use anyhow::{Result, bail};
use rusqlite::Connection;
use std::path::Path;

/// Ordered, append-only. Each entry runs once, inside a transaction.
const MIGRATIONS: &[&str] = &[r#"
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
"#];

pub fn open(path: Option<&Path>) -> Result<Connection> {
    let mut c = match path {
        Some(p) => Connection::open(p)?,
        None => Connection::open_in_memory()?,
    };
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=4000;")?;
    migrate(&mut c, MIGRATIONS)?;
    Ok(c)
}

pub fn migrate(c: &mut Connection, steps: &[&str]) -> Result<()> {
    let have: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if have > steps.len() {
        bail!("This data was created by a newer version of Afterlight Cinema.");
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
