#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Thin native shell: one window, one request command, one event stream.
mod links;
mod pip;
#[cfg(windows)]
mod surface;
use afterlight_engine::{Dirs, Engine, update::Kind};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use tauri::{Emitter, Manager, State, WindowEvent};

type Eng = Arc<Engine>;

#[tauri::command]
async fn rpc(engine: State<'_, Eng>, method: String, params: Value) -> Result<Value, String> {
    engine.dispatch(&method, params).await.map_err(|e| e.to_string())
}
/// Opens one of the few pages the app links to, in the default browser. Anything else is refused.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    const OK: [&str; 9] = [
        "https://github.com/Alhariri-1",
        "https://www.themoviedb.org/",
        "https://kitsu.app/",
        "https://www.opensubtitles.com/",
        "https://subdl.com/",
        "https://ollama.com/",
        "https://github.com/fbindakheel/afterlight-cinema",
        "https://tailscale.com/",
        "https://console.tailscale.com/admin/machines",
    ];
    let clean = url.len() < 300 && url.bytes().all(|b| b.is_ascii_alphanumeric() || b":/.-_".contains(&b));
    if !clean || !OK.iter().any(|p| url.starts_with(p)) {
        return Err("Afterlight doesn't open that address.".into());
    }
    #[cfg(windows)]
    unsafe {
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, url) = (w("open"), w(&url));
        let none = std::ptr::null();
        windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), none, none, 1);
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open").arg(&url).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
/// The page calls this before it turns transparent for the film, and after it is solid again.
#[tauri::command]
async fn player_view(on: bool) {
    #[cfg(windows)]
    surface::set_in_view(on);
    let _ = on;
}
/// Which copy opens `afterlight://` links, after changing it if asked to.
#[tauri::command]
fn invitation_links(engine: State<'_, Eng>, on: Option<bool>) -> links::Owner {
    let Some(on) = on else { return links::owner() };
    if let Some(p) = engine.dirs.data.parent().map(|d| d.join("no-links")) {
        let _ = if on { std::fs::remove_file(p) } else { std::fs::write(p, "") };
    }
    links::set(on)
}
/// Opens Explorer with the file selected. Files are never launched from here.
#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.is_absolute() || !p.exists() {
        return Err("That file has been moved or deleted.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("explorer.exe");
        if p.is_dir() {
            c.arg(&p);
        } else {
            c.raw_arg(format!("/select,\"{}\"", p.display()));
        }
        c.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let d = if p.is_dir() { p.as_path() } else { p.parent().unwrap() };
        std::process::Command::new("xdg-open").arg(d).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    let started = std::time::Instant::now();
    tauri::Builder::default()
        // A second copy would fight over the same database and ports, so focus the first one.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if let Some(e) = app.try_state::<Eng>() {
                e.clicked(&args);
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            rpc,
            reveal,
            open_link,
            player_view,
            invitation_links,
            pip::pip_open,
            pip::pip_show,
            pip::pip_close,
            pip::pip_top,
            pip::pip_shape
        ])
        .setup(move |app| {
            let p = app.path();
            let data = std::env::var("AFTERLIGHT_PROFILE").map(PathBuf::from).unwrap_or(p.app_local_data_dir()?);
            let logs = data.join("logs");
            std::fs::create_dir_all(&logs)?;
            let file = tracing_appender::rolling::Builder::new()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .max_log_files(7)
                .filename_prefix("afterlight")
                .filename_suffix("log")
                .build(&logs)?;
            tracing_subscriber::fmt()
                .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,mdns=off".into()))
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .init();
            let dirs = Dirs {
                data: data.join("data"),
                cache: data.join("cache"),
                downloads: p.download_dir().unwrap_or_else(|_| data.clone()).join("Afterlight"),
                pictures: p.picture_dir().unwrap_or_else(|_| data.clone()).join("Afterlight"),
                resources: p.resource_dir()?,
            };
            let engine = tauri::async_runtime::block_on(Engine::start(dirs, mpv_options()))?;
            let window = app.get_webview_window("main").ok_or("no window")?;
            #[cfg(windows)]
            {
                let s = surface::create(window.hwnd()?.0 as _);
                *engine.play.wid.lock() = Some(s as i64);
            }
            let kind = installed_as();
            // A portable copy has no installer to do this. Never taken from a copy that is still there, nor after being turned off.
            if kind == Kind::Portable && links::owner() == links::Owner::Nobody && !data.join("no-links").exists() {
                links::set(true);
            }
            engine.clicked(std::env::args().skip(1));
            engine.updates_begin(kind, Box::new(run_installer));
            app.manage(engine.clone());
            #[cfg(windows)]
            app.manage(Small::default());
            let (handle, shown) = (app.handle().clone(), window.clone());
            tauri::async_runtime::spawn(async move {
                let mut rx = engine.subscribe();
                loop {
                    match rx.recv().await {
                        // An update is next. Closing the window saves everything first.
                        Ok(v) if v["t"] == "quit" => {
                            let _ = shown.close();
                        }
                        Ok(v) => {
                            #[cfg(windows)]
                            match v["t"].as_str() {
                                Some("player.media") => surface::set_active(true),
                                Some("player") if v["media"].is_null() => surface::set_active(false),
                                _ => {}
                            }
                            let _ = handle.emit("ev", v);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            let _ = handle.emit("ev", json!({"t":"changed","part":"all"}));
                        }
                        Err(_) => break,
                    }
                }
            });
            window.show()?;
            tracing::info!("window shown after {} ms", started.elapsed().as_millis());
            Ok(())
        })
        .on_window_event(|w, e| {
            if w.label() == "pip" {
                return pip::on_event(w, e);
            }
            // The small window goes with the app.
            if let WindowEvent::CloseRequested { .. } = e
                && let Some(p) = w.app_handle().get_webview_window("pip")
            {
                let _ = p.destroy();
            }
            // Out of sight, the browser gives back what it only keeps to be quick. Voice and events go on.
            #[cfg(windows)]
            if let (WindowEvent::Resized(_), Some(last)) = (e, w.try_state::<Small>()) {
                let small = w.is_minimized().unwrap_or(false);
                if last.0.swap(small, std::sync::atomic::Ordering::Relaxed) != small
                    && let Some(v) = w.app_handle().get_webview_window("main")
                {
                    let _ = v.with_webview(move |v| spare_memory(&v.controller(), small));
                }
            }
            // Saves transfer maps and tells the host we left, instead of just vanishing.
            if let (WindowEvent::Destroyed, Some(e)) = (e, w.try_state::<Eng>()) {
                let e = e.inner().clone();
                tauri::async_runtime::block_on(async {
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), e.shutdown()).await;
                });
                if e.update_on_close() {
                    w.app_handle().restart();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Afterlight Cinema couldn't start");
}
/// Whether the window is minimized, as far as the browser was told.
#[cfg(windows)]
#[derive(Default)]
struct Small(std::sync::atomic::AtomicBool);
#[cfg(windows)]
fn spare_memory(c: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller, on: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    let level = if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    // Browsers from before 2023 don't know this, and simply carry on.
    let _ =
        unsafe { c.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()).and_then(|v| v.SetMemoryUsageTargetLevel(level)) };
}
/// The setup program leaves its uninstaller beside the app, the MSI marks the app itself, and the zip does neither.
fn installed_as() -> Kind {
    let beside = |n: &str| std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(n).exists())) == Some(true);
    if cfg!(debug_assertions) {
        Kind::None
    } else if beside("uninstall.exe") {
        Kind::Setup
    } else if matches!(tauri::utils::platform::bundle_type(), Some(tauri::utils::config::BundleType::Msi)) {
        Kind::Msi
    } else {
        Kind::Portable
    }
}
/// The MSI can put Afterlight where everyone on the PC finds it. Replacing that copy takes an administrator, whom Windows asks.
#[cfg(windows)]
fn for_everyone() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    std::env::var_os("ProgramFiles").is_some_and(|p| exe.starts_with(p))
}
/// The engine has just checked this file's signature and still holds on to it.
#[cfg(windows)]
fn run_installer(p: &std::path::Path, kind: Kind, again: bool) -> anyhow::Result<()> {
    let w = |s: &std::ffi::OsStr| std::os::windows::ffi::OsStrExt::encode_wide(s).chain([0]).collect::<Vec<u16>>();
    let (file, args) = if kind == Kind::Msi {
        let root = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
        let how = if again { "/passive AUTOLAUNCHAPP=True" } else { "/quiet" };
        let all = if for_everyone() { " ALLUSERS=1" } else { "" };
        (PathBuf::from(root).join("System32\\msiexec.exe"), format!("/i \"{}\" {how}{all} /norestart", p.display()))
    } else {
        (p.to_path_buf(), if again { "/P /UPDATE /R" } else { "/S /UPDATE" }.to_string())
    };
    let (verb, file, args) =
        (w(if kind == Kind::Msi && for_everyone() { "runas" } else { "open" }.as_ref()), w(file.as_os_str()), w(args.as_ref()));
    let r = unsafe {
        let none = std::ptr::null();
        windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), none, 1)
    };
    anyhow::ensure!(r as isize > 32, "code {}", r as isize);
    Ok(())
}
#[cfg(not(windows))]
fn run_installer(_: &std::path::Path, _: Kind, _: bool) -> anyhow::Result<()> {
    anyhow::bail!("only on Windows")
}
fn mpv_options() -> Vec<(String, String)> {
    let o = if cfg!(windows) { "vo=gpu-next,gpu-api=d3d11,ao=wasapi" } else { "vo=null,ao=null" };
    std::env::var("AFTERLIGHT_MPV")
        .unwrap_or(o.into())
        .split(',')
        .filter_map(|x| x.split_once('='))
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}
