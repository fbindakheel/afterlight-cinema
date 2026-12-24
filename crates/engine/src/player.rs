//! Minimal libmpv binding, loaded at run time. libmpv renders into its own native child window
//! (`wid`), so decoding, HDR output and libass never pass through the web layer.
use anyhow::{Result, anyhow, bail};
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    sync::Arc,
};

type H = *mut c_void;
struct Api {
    create: unsafe extern "C" fn() -> H,
    init: unsafe extern "C" fn(H) -> c_int,
    destroy: unsafe extern "C" fn(H),
    set_opt: unsafe extern "C" fn(H, *const c_char, *const c_char) -> c_int,
    set: unsafe extern "C" fn(H, *const c_char, *const c_char) -> c_int,
    get: unsafe extern "C" fn(H, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    command: unsafe extern "C" fn(H, *const *const c_char) -> c_int,
    err: unsafe extern "C" fn(c_int) -> *const c_char,
    wait: unsafe extern "C" fn(H, f64) -> *mut RawEvent,
}
#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}
#[repr(C)]
struct RawEnd {
    reason: c_int,
    error: c_int,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Loaded,
    Ended,
    Failed(String),
    Restarted,
    Shutdown,
}

/// Loaded once and never unloaded: the library's own threads may still be finishing after a player has closed,
/// and taking their code away crashes the app.
static API: std::sync::OnceLock<Api> = std::sync::OnceLock::new();

pub struct Player {
    api: &'static Api,
    h: H,
}
// SAFETY: libmpv's client API is documented as thread-safe for a shared handle; only `wait` must
// stay on one thread, which `spawn_events` guarantees.
unsafe impl Send for Player {}
unsafe impl Sync for Player {}

impl Player {
    fn api(resources: &Path) -> Result<&'static Api> {
        if let Some(a) = API.get() {
            return Ok(a);
        }
        let names: Vec<std::path::PathBuf> = if cfg!(windows) {
            vec![resources.join("libmpv-2.dll"), "libmpv-2.dll".into()]
        } else {
            vec!["libmpv.so.2".into(), "libmpv.so".into()]
        };
        let lib = names
            .iter()
            .find_map(|n| unsafe { Library::new(n).ok() })
            .ok_or_else(|| anyhow!("The playback engine (libmpv) is missing. Reinstall Afterlight Cinema."))?;
        macro_rules! f {
            ($n:literal) => {
                *unsafe { lib.get(concat!($n, "\0").as_bytes()) }?
            };
        }
        let api = Api {
            create: f!("mpv_create"),
            init: f!("mpv_initialize"),
            destroy: f!("mpv_terminate_destroy"),
            set_opt: f!("mpv_set_option_string"),
            set: f!("mpv_set_property_string"),
            get: f!("mpv_get_property_string"),
            free: f!("mpv_free"),
            command: f!("mpv_command"),
            err: f!("mpv_error_string"),
            wait: f!("mpv_wait_event"),
        };
        std::mem::forget(lib);
        Ok(API.get_or_init(|| api))
    }
    pub fn new(resources: &Path, wid: Option<i64>, opts: &[(&str, &str)]) -> Result<Arc<Player>> {
        #[cfg(unix)]
        unsafe {
            libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
        }
        let api = Self::api(resources)?;
        let h = unsafe { (api.create)() };
        if h.is_null() {
            bail!("The playback engine couldn't start.");
        }
        let p = Player { api, h };
        let wid = wid.map(|w| w.to_string());
        // Shared files are untrusted: no user config, no scripts, no yt-dlp, no nested references.
        let base = [
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("access-references", "no"),
            ("osc", "no"),
            // Extras of the stand-alone player. Each would be a script engine with a thread of its own.
            ("load-console", "no"),
            ("load-osd-console", "no"),
            ("load-stats-overlay", "no"),
            ("load-auto-profiles", "no"),
            ("load-select", "no"),
            ("load-positioning", "no"),
            ("load-commands", "no"),
            ("load-context-menu", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("cursor-autohide", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("force-window", "no"),
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "50MiB"),
            ("cache-pause-wait", "2"),
            ("audio-pitch-correction", "yes"),
            ("hr-seek", "yes"),
            ("hwdec", "auto-safe"),
            ("target-colorspace-hint", "yes"),
            ("sub-ass-override", "no"),
            ("sub-font-provider", "auto"),
            ("save-position-on-quit", "no"),
            ("terminal", "no"),
            ("ao-volume", "100"),
        ];
        for (k, v) in base.iter().filter(|b| b.0 != "ao-volume").chain(opts) {
            if let Err(e) = p.opt(k, v) {
                // Which extras exist depends on the version.
                if !k.starts_with("load-") {
                    tracing::warn!("mpv option {k}: {e}");
                }
            }
        }
        if let Some(w) = &wid {
            p.opt("wid", w)?;
        }
        p.check(unsafe { (p.api.init)(p.h) })?;
        Ok(Arc::new(p))
    }
    fn check(&self, r: c_int) -> Result<()> {
        if r >= 0 { Ok(()) } else { bail!("{}", unsafe { CStr::from_ptr((self.api.err)(r)) }.to_string_lossy()) }
    }
    fn opt(&self, k: &str, v: &str) -> Result<()> {
        let (k, v) = (CString::new(k)?, CString::new(v)?);
        self.check(unsafe { (self.api.set_opt)(self.h, k.as_ptr(), v.as_ptr()) })
    }
    pub fn set(&self, k: &str, v: impl ToString) -> Result<()> {
        let (k, v) = (CString::new(k)?, CString::new(v.to_string())?);
        self.check(unsafe { (self.api.set)(self.h, k.as_ptr(), v.as_ptr()) })
    }
    pub fn get(&self, k: &str) -> Option<String> {
        let k = CString::new(k).ok()?;
        let p = unsafe { (self.api.get)(self.h, k.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.api.free)(p as *mut c_void) };
        Some(s)
    }
    pub fn num(&self, k: &str) -> Option<f64> {
        self.get(k)?.parse().ok()
    }
    pub fn flag(&self, k: &str) -> bool {
        self.get(k).as_deref() == Some("yes")
    }
    pub fn cmd(&self, args: &[&str]) -> Result<()> {
        let c: Vec<CString> = args.iter().map(|a| CString::new(*a)).collect::<Result<_, _>>()?;
        let mut p: Vec<*const c_char> = c.iter().map(|x| x.as_ptr()).collect();
        p.push(std::ptr::null());
        self.check(unsafe { (self.api.command)(self.h, p.as_ptr()) })
    }
    /// Dedicated thread, blocked in libmpv while nothing happens: no polling when idle.
    pub fn spawn_events(self: &Arc<Self>, f: impl Fn(Event) + Send + 'static) {
        let p = self.clone();
        std::thread::Builder::new()
            .name("mpv-events".into())
            .spawn(move || {
                loop {
                    let e = unsafe { &*(p.api.wait)(p.h, -1.0) };
                    match e.id {
                        1 => {
                            f(Event::Shutdown);
                            break;
                        }
                        8 => f(Event::Loaded),
                        21 => f(Event::Restarted),
                        7 if !e.data.is_null() => {
                            let d = unsafe { &*(e.data as *const RawEnd) };
                            match d.reason {
                                0 => f(Event::Ended),
                                4 => f(Event::Failed(unsafe { CStr::from_ptr((p.api.err)(d.error)) }.to_string_lossy().into())),
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            })
            .expect("thread");
    }
    pub fn quit(&self) {
        let _ = self.cmd(&["quit"]);
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(self.h) }
    }
}
