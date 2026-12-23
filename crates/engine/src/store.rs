//! Local state: settings, known hosts, the files this computer holds, and unfinished transfers.
use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE hosts(fp TEXT PRIMARY KEY, name TEXT NOT NULL, addrs TEXT NOT NULL, username TEXT NOT NULL, user TEXT NOT NULL, ticket_key TEXT NOT NULL, own INTEGER NOT NULL, used INTEGER NOT NULL);
CREATE TABLE files(hash TEXT NOT NULL, host TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
  origin TEXT NOT NULL, serve INTEGER NOT NULL, used INTEGER NOT NULL, PRIMARY KEY(hash,host));
CREATE TABLE transfers(hash TEXT PRIMARY KEY, host TEXT NOT NULL, media TEXT NOT NULL, kind TEXT NOT NULL, dest TEXT NOT NULL,
  have BLOB NOT NULL, manifest BLOB NOT NULL, status TEXT NOT NULL, error TEXT, priority INTEGER NOT NULL, created INTEGER NOT NULL);
"#];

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
    pub parallel_downloads: u32,
    /// Off by default: serving copies you downloaded uses your upload bandwidth.
    pub serve_downloads: bool,
    pub cache_gb: u32,
    pub host_enabled: bool,
    pub host_port: u16,
    pub peer_port: u16,
    pub public_addr: String,
    pub auto_subtitles: bool,
    pub asr_model: String,
    pub translator: String,
    pub ollama_model: String,
    pub ai_device: String,
    pub low_resource: bool,
    pub detached_window: bool,
    /// Free-form interface preferences (appearance, subtitle style, shortcuts), owned by the UI.
    pub ui: serde_json::Value,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            download_dir: None,
            down_limit_kbps: 0,
            up_limit_kbps: 0,
            parallel_downloads: 2,
            serve_downloads: false,
            cache_gb: 30,
            host_enabled: false,
            host_port: 47800,
            peer_port: 47801,
            public_addr: String::new(),
            auto_subtitles: true,
            asr_model: "large-v3-turbo".into(),
            translator: "auto".into(),
            ollama_model: String::new(),
            ai_device: "auto".into(),
            low_resource: false,
            detached_window: false,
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
