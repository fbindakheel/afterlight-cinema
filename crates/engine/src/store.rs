//! Local state: settings, known hosts, the files this computer holds, and unfinished transfers.
use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE hosts(fp TEXT PRIMARY KEY, name TEXT NOT NULL, addrs TEXT NOT NULL, username TEXT NOT NULL, user TEXT NOT NULL, ticket_key TEXT NOT NULL, own INTEGER NOT NULL, used INTEGER NOT NULL);
CREATE TABLE files(hash TEXT NOT NULL, host TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
  origin TEXT NOT NULL, serve INTEGER NOT NULL, used INTEGER NOT NULL, PRIMARY KEY(hash,host));
CREATE TABLE transfers(hash TEXT PRIMARY KEY, host TEXT NOT NULL, media TEXT NOT NULL, kind TEXT NOT NULL, dest TEXT NOT NULL,
  have BLOB NOT NULL, manifest BLOB NOT NULL, status TEXT NOT NULL, error TEXT, priority INTEGER NOT NULL, created INTEGER NOT NULL);
"#,
    r#"
-- 0.4: a person's own copies used in a watch party, and what is needed to watch a download without its host.
CREATE TABLE links(hash TEXT PRIMARY KEY, path TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, shift REAL NOT NULL, exact INTEGER NOT NULL);
CREATE TABLE library(hash TEXT PRIMARY KEY, host TEXT NOT NULL, media TEXT NOT NULL, thumb BLOB, subs TEXT NOT NULL DEFAULT '[]', position REAL NOT NULL DEFAULT 0,
  pending REAL NOT NULL DEFAULT 0, completed INTEGER NOT NULL DEFAULT 0, last INTEGER NOT NULL DEFAULT 0, added INTEGER NOT NULL);
"#,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Host {
    pub fp: String,
    pub name: String,
    pub addrs: Vec<String>,
    pub username: String,
    pub user: String,
    pub ticket_key: String,
    pub own: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalFile {
    pub hash: String,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
    pub origin: String,
    pub serve: bool,
}
impl LocalFile {
    /// The verified file is still there and has not been modified since it was hashed.
    pub fn intact(&self) -> bool {
        stat(&self.path).is_some_and(|(s, m)| s == self.size && m == self.mtime)
    }
}
pub fn stat(p: &Path) -> Option<(u64, i64)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64))
}

/// A film this person keeps, with everything needed to play it without its host.
pub struct Shelved {
    pub hash: String,
    pub host: String,
    pub media: String,
    pub thumb: Option<Vec<u8>>,
    /// `[{meta, format, body}]`
    pub subs: String,
    pub position: f64,
    pub pending: f64,
    pub completed: bool,
    pub last: i64,
    pub added: i64,
}

pub struct Row {
    pub host: String,
    pub media: String,
    pub kind: String,
    pub dest: PathBuf,
    pub have: Vec<u8>,
    pub manifest: Vec<u8>,
    pub status: String,
    pub error: Option<String>,
    pub priority: i64,
    pub created: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub download_dir: Option<PathBuf>,
    pub down_limit_kbps: u32,
    pub up_limit_kbps: u32,
    /// The most any one person may take from this PC's upload. 0 means no limit.
    pub person_up_kbps: u32,
    /// How this person usually watches: a `How` in lower case, or empty to be asked every time.
    pub watch_how: String,
    /// For streams: `auto`, `original`, or the largest height, such as `720`.
    pub quality: String,
    /// Lower-quality versions this PC makes for friends at the same time. 0 turns that off.
    pub max_encoders: u32,
    pub parallel_downloads: u32,
    /// Off by default: serving copies you downloaded uses your upload bandwidth.
    pub serve_downloads: bool,
    pub cache_gb: u32,
    pub host_enabled: bool,
    pub host_port: u16,
    pub peer_port: u16,
    pub public_addr: String,
    /// The host agreed to be reachable from the internet, so public addresses may go into invitations.
    pub public_hosting: bool,
    /// Friends come in through Tailscale, once Tailscale itself says that this PC is on it.
    pub tailscale_hosting: bool,
    /// Home and other private networks someone opened this PC to, one by one.
    pub networks: Vec<String>,
    /// After an emergency stop nothing opens again until the person asks for it.
    pub halted: bool,
    pub auto_subtitles: bool,
    pub asr_model: String,
    pub translator: String,
    pub ollama_model: String,
    pub ai_device: String,
    pub low_resource: bool,
    /// Listen to shared episodes for the opening and ending they have in common.
    pub find_intros: bool,
    pub detached_window: bool,
    /// Days between looking for a new version. 0 means never by itself.
    pub update_every: u32,
    /// `stable`, `beta`, or empty: whatever kind is running now.
    pub update_channel: String,
    pub update_last: i64,
    pub update_later: i64,
    pub update_skip: String,
    /// The version an installer was started for, to see on the next start whether it arrived.
    pub update_to: String,
    /// Where the small window was last, in screen pixels: left, top, width, height.
    pub pip: Option<[i32; 4]>,
    pub pip_top: bool,
    /// Free-form interface preferences (appearance, subtitle style, shortcuts), owned by the UI.
    pub ui: serde_json::Value,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            download_dir: None,
            down_limit_kbps: 0,
            up_limit_kbps: 0,
            person_up_kbps: 0,
            watch_how: String::new(),
            quality: "auto".into(),
            max_encoders: 2,
            parallel_downloads: 2,
            serve_downloads: false,
            cache_gb: 30,
            host_enabled: false,
            host_port: 47800,
            peer_port: 47801,
            public_addr: String::new(),
            public_hosting: false,
            tailscale_hosting: true,
            networks: vec![],
            halted: false,
            auto_subtitles: true,
            asr_model: "large-v3-turbo".into(),
            translator: "auto".into(),
            ollama_model: String::new(),
            ai_device: "auto".into(),
            low_resource: false,
            find_intros: true,
            detached_window: false,
            update_every: 1,
            update_channel: String::new(),
            update_last: 0,
            update_later: 0,
            update_skip: String::new(),
            update_to: String::new(),
            pip: None,
            pip_top: true,
            ui: serde_json::json!({}),
        }
    }
}

pub struct Store {
    db: Mutex<Connection>,
    dir: PathBuf,
}
impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        std::fs::create_dir_all(dir)?;
        let mut c = Connection::open(dir.join("local.db"))?;
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        afterlight_server::db::migrate(&mut c, MIGRATIONS)?;
        Ok(Store { db: Mutex::new(c), dir: dir.into() })
    }
    pub fn settings(&self) -> Settings {
        self.kv("settings").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.put_kv("settings", &serde_json::to_string(s)?)
    }
    pub fn kv(&self, k: &str) -> Option<String> {
        self.db.lock().query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn put_kv(&self, k: &str, v: &str) -> Result<()> {
        self.db.lock().execute("INSERT OR REPLACE INTO kv VALUES(?,?)", [k, v])?;
        Ok(())
    }

    pub fn hosts(&self) -> Vec<Host> {
        let c = self.db.lock();
        let mut q = c.prepare("SELECT fp,name,addrs,username,user,ticket_key,own FROM hosts ORDER BY used DESC").unwrap();
        q.query_map([], |r| {
            Ok(Host {
                fp: r.get(0)?,
                name: r.get(1)?,
                addrs: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
                username: r.get(3)?,
                user: r.get(4)?,
                ticket_key: r.get(5)?,
                own: r.get(6)?,
            })
        })
        .map(|r| r.flatten().collect())
        .unwrap_or_default()
    }
    pub fn save_host(&self, h: &Host) -> Result<()> {
        self.db.lock().execute(
            "INSERT OR REPLACE INTO hosts VALUES(?,?,?,?,?,?,?,?)",
            params![
                h.fp,
                h.name,
                serde_json::to_string(&h.addrs)?,
                h.username,
                h.user,
                h.ticket_key,
                h.own,
                afterlight_protocol::now_ms()
            ],
        )?;
        Ok(())
    }
    pub fn forget_host(&self, fp: &str) -> Result<()> {
        self.db.lock().execute("DELETE FROM hosts WHERE fp=?", [fp])?;
        self.set_secret(fp, None)
    }

    /// Everyone's normal profile keeps the plain name. Any other data folder gets its own, so two profiles in
    /// one Windows account can't overwrite each other's sign-in.
    #[cfg(any(windows, test))]
    fn vault(dir: &Path) -> String {
        if dir.parent().and_then(Path::file_name).is_some_and(|n| n == "app.afterlight.cinema") {
            return "Afterlight Cinema".into();
        }
        format!("Afterlight Cinema {}", &blake3::hash(dir.to_string_lossy().as_bytes()).to_hex()[..12])
    }
    /// Session tokens live in Windows Credential Manager; elsewhere (development) in a 0600 file.
    #[cfg(windows)]
    pub fn secret(&self, k: &str) -> Option<String> {
        keyring::Entry::new(&Self::vault(&self.dir), k).ok()?.get_password().ok()
    }
    #[cfg(windows)]
    pub fn set_secret(&self, k: &str, v: Option<&str>) -> Result<()> {
        let e = keyring::Entry::new(&Self::vault(&self.dir), k)?;
        match v {
            Some(v) => e.set_password(v)?,
            None => {
                let _ = e.delete_credential();
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    pub fn secret(&self, k: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(format!("secret-{}", &k[..k.len().min(24)]))).ok()
    }
    #[cfg(not(windows))]
    pub fn set_secret(&self, k: &str, v: Option<&str>) -> Result<()> {
        let p = self.dir.join(format!("secret-{}", &k[..k.len().min(24)]));
        match v {
            Some(v) => afterlight_server::write_private(&p, v.as_bytes())?,
            None => {
                let _ = std::fs::remove_file(p);
            }
        }
        Ok(())
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn file(&self, hash: &str) -> Option<LocalFile> {
        self.files().into_iter().find(|f| f.hash == hash && f.intact())
    }
    pub fn files(&self) -> Vec<LocalFile> {
        let c = self.db.lock();
        let mut q = c.prepare_cached("SELECT hash,path,size,mtime,origin,serve FROM files ORDER BY used DESC").unwrap();
        q.query_map([], |r| {
            Ok(LocalFile {
                hash: r.get(0)?,
                path: r.get::<_, String>(1)?.into(),
                size: r.get::<_, i64>(2)? as u64,
                mtime: r.get(3)?,
                origin: r.get(4)?,
                serve: r.get(5)?,
            })
        })
        .map(|r| r.flatten().collect())
        .unwrap_or_default()
    }
    /// A file may be served only if it was explicitly shared, or downloaded with consent, for that host.
    pub fn servable(&self, hash: &str, host: &str) -> Option<LocalFile> {
        self.db
            .lock()
            .query_row(
                "SELECT hash,path,size,mtime,origin,serve FROM files WHERE hash=? AND host=? AND serve=1",
                [hash, host],
                |r| {
                    Ok(LocalFile {
                        hash: r.get(0)?,
                        path: r.get::<_, String>(1)?.into(),
                        size: r.get::<_, i64>(2)? as u64,
                        mtime: r.get(3)?,
                        origin: r.get(4)?,
                        serve: r.get(5)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
            .filter(|f| f.intact())
    }
    /// Whether there is anything here that this host's people may fetch.
    pub fn serves(&self, host: &str) -> bool {
        let q = "SELECT count(*)>0 FROM files WHERE host=? AND serve=1";
        self.db.lock().query_row(q, [host], |r| r.get(0)).unwrap_or(false)
    }
    pub fn add_file(&self, hash: &str, host: &str, path: &Path, origin: &str, serve: bool) -> Result<()> {
        let (size, mtime) = stat(path).ok_or_else(|| anyhow::anyhow!("{} is no longer there", path.display()))?;
        self.db.lock().execute("INSERT INTO files VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(hash,host) DO UPDATE SET path=?3,size=?4,mtime=?5,origin=?6,serve=max(serve,?7),used=?8",
            params![hash, host, path.to_string_lossy(), size as i64, mtime, origin, serve, afterlight_protocol::now_ms()])?;
        Ok(())
    }
    pub fn stop_serving(&self, hash: &str, host: &str) -> Result<()> {
        self.db.lock().execute("UPDATE files SET serve=0 WHERE hash=? AND host=?", [hash, host])?;
        Ok(())
    }
    pub fn drop_file(&self, hash: &str) -> Result<()> {
        self.db.lock().execute("DELETE FROM files WHERE hash=?", [hash])?;
        Ok(())
    }

    pub fn save_transfer(&self, hash: &str, r: &Row) -> Result<()> {
        self.db.lock().execute(
            "INSERT OR REPLACE INTO transfers VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            params![
                hash,
                r.host,
                r.media,
                r.kind,
                r.dest.to_string_lossy(),
                r.have,
                r.manifest,
                r.status,
                r.error,
                r.priority,
                r.created
            ],
        )?;
        Ok(())
    }
    pub fn transfers(&self) -> Vec<(String, Row)> {
        let c = self.db.lock();
        let mut q = c
            .prepare(
                "SELECT hash,host,media,kind,dest,have,manifest,status,error,priority,created FROM transfers ORDER BY created",
            )
            .unwrap();
        q.query_map([], |r| {
            Ok((
                r.get(0)?,
                Row {
                    host: r.get(1)?,
                    media: r.get(2)?,
                    kind: r.get(3)?,
                    dest: r.get::<_, String>(4)?.into(),
                    have: r.get(5)?,
                    manifest: r.get(6)?,
                    status: r.get(7)?,
                    error: r.get(8)?,
                    priority: r.get(9)?,
                    created: r.get(10)?,
                },
            ))
        })
        .map(|r| r.flatten().collect())
        .unwrap_or_default()
    }
    /// A person's own copy that was checked against this film, with how far its time is shifted.
    pub fn linked(&self, hash: &str) -> Option<(PathBuf, f64, bool)> {
        let (p, size, mtime, shift, exact): (String, i64, i64, f64, bool) = self
            .db
            .lock()
            .query_row("SELECT path,size,mtime,shift,exact FROM links WHERE hash=?", [hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .ok()?;
        (stat(Path::new(&p)) == Some((size as u64, mtime))).then(|| (p.into(), shift, exact))
    }
    pub fn link_file(&self, hash: &str, p: &Path, shift: f64, exact: bool) -> Result<()> {
        let (size, mtime) = stat(p).ok_or_else(|| anyhow::anyhow!("{} is no longer there", p.display()))?;
        self.db.lock().execute(
            "INSERT OR REPLACE INTO links VALUES(?,?,?,?,?,?)",
            params![hash, p.to_string_lossy(), size as i64, mtime, shift, exact],
        )?;
        Ok(())
    }
    pub fn unlink_file(&self, hash: &str) -> Result<()> {
        self.db.lock().execute("DELETE FROM links WHERE hash=?", [hash])?;
        Ok(())
    }

    pub fn shelve(&self, hash: &str, host: &str, media: &str, thumb: Option<&[u8]>, subs: &str) -> Result<()> {
        self.db.lock().execute(
            "INSERT INTO library(hash,host,media,thumb,subs,added) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(hash) DO UPDATE SET host=?2,media=?3,thumb=coalesce(?4,thumb),subs=?5",
            params![hash, host, media, thumb, subs, afterlight_protocol::now_ms()],
        )?;
        Ok(())
    }
    pub fn shelf(&self) -> Vec<Shelved> {
        let c = self.db.lock();
        let mut q = c
            .prepare_cached(
                "SELECT hash,host,media,thumb,subs,position,pending,completed,last,added FROM library ORDER BY added DESC",
            )
            .unwrap();
        q.query_map([], |r| {
            Ok(Shelved {
                hash: r.get(0)?,
                host: r.get(1)?,
                media: r.get(2)?,
                thumb: r.get(3)?,
                subs: r.get(4)?,
                position: r.get(5)?,
                pending: r.get(6)?,
                completed: r.get(7)?,
                last: r.get(8)?,
                added: r.get(9)?,
            })
        })
        .map(|r| r.flatten().collect())
        .unwrap_or_default()
    }
    /// Adds watching done away from the host. It waits here until the host can hear about it.
    pub fn shelf_watched(&self, hash: &str, position: f64, seconds: f64, completed: bool) -> Result<()> {
        self.db.lock().execute(
            "UPDATE library SET position=?,pending=pending+?,completed=max(completed,?),last=? WHERE hash=?",
            params![position, seconds, completed, afterlight_protocol::now_ms(), hash],
        )?;
        Ok(())
    }
    pub fn shelf_told(&self, hash: &str, seconds: f64) -> Result<()> {
        self.db.lock().execute("UPDATE library SET pending=max(0,pending-?) WHERE hash=?", params![seconds, hash])?;
        Ok(())
    }
    pub fn unshelve(&self, hash: &str) -> Result<()> {
        self.db.lock().execute("DELETE FROM library WHERE hash=?", [hash])?;
        Ok(())
    }

    pub fn drop_transfer(&self, hash: &str) -> Result<()> {
        self.db.lock().execute("DELETE FROM transfers WHERE hash=?", [hash])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_keep_separate_sign_ins() {
        let normal = Path::new("home").join("app.afterlight.cinema").join("data");
        assert_eq!(Store::vault(&normal), "Afterlight Cinema", "existing sign-ins keep working");
        let (a, b) = (Store::vault(Path::new("one/data")), Store::vault(Path::new("two/data")));
        assert!(a != b && a != Store::vault(&normal));
    }
}
