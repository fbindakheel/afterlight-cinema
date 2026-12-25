//! The small window. It exists only while it is used, shares the app's browser process, and borrows the film's
//! window from the player, so nothing is decoded a second time.
use crate::Eng;
use serde_json::json;
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

static LAST: Mutex<Option<[i32; 4]>> = Mutex::new(None);
type R<T = ()> = Result<T, String>;
fn say(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn main(app: &AppHandle) -> R<WebviewWindow> {
    app.get_webview_window("main").ok_or("The app's window is closed.".into())
}
/// A remembered place counts only if enough of it is on a screen that is still there.
fn on_a_screen(r: [i32; 4], screens: &[[i32; 4]]) -> bool {
    screens.iter().any(|s| {
        let w = (r[0] + r[2]).min(s[0] + s[2]) - r[0].max(s[0]);
        let h = (r[1] + r[3]).min(s[1] + s[3]) - r[1].max(s[1]);
        w >= 120 && h >= 60
    })
}
/// Bottom right, clear of the taskbar.
fn corner(size: [i32; 2], area: [i32; 4], gap: i32) -> [i32; 4] {
    [area[0] + area[2] - size[0] - gap, area[1] + area[3] - size[1] - gap, size[0], size[1]]
}

/// Makes the window without showing it. Async, because Windows can't make a WebView from inside a command that blocks.
#[tauri::command]
pub async fn pip_open(app: AppHandle, engine: tauri::State<'_, Eng>) -> R {
    if app.get_webview_window("pip").is_some() {
        return Ok(());
    }
    let mut c = app.config().app.windows.first().ok_or("no window")?.clone();
    // The same browser settings as the app's window, which Windows insists on for a shared process.
    c.label = "pip".into();
    c.title = "Afterlight, small window".into();
    (c.decorations, c.shadow, c.skip_taskbar, c.maximizable, c.center) = (false, false, true, false, false);
    (c.min_width, c.min_height) = (Some(256.0), Some(144.0));
    let s = engine.store.settings();
    c.always_on_top = s.pip_top;
    let w = WebviewWindowBuilder::from_config(&app, &c).map_err(say)?.build().map_err(say)?;
    let screens: Vec<[i32; 4]> = w
        .available_monitors()
        .map_err(say)?
        .iter()
        .map(|m| [m.position().x, m.position().y, m.size().width as i32, m.size().height as i32])
        .collect();
    let at = match s.pip.filter(|r| on_a_screen(*r, &screens)) {
        Some(r) => r,
        None => {
            let m = main(&app)?.current_monitor().map_err(say)?.ok_or("no screen")?;
            let (a, size) = (m.work_area(), LogicalSize::new(480.0, 270.0).to_physical::<i32>(m.scale_factor()));
            let area = [a.position.x, a.position.y, a.size.width as i32, a.size.height as i32];
            corner([size.width, size.height], area, (24.0 * m.scale_factor()) as i32)
        }
    };
    // Twice: crossing to a screen with another scaling changes the size on the way.
    for _ in 0..2 {
        w.set_position(PhysicalPosition::new(at[0], at[1])).map_err(say)?;
        w.set_size(PhysicalSize::new(at[2] as u32, at[3] as u32)).map_err(say)?;
    }
    Ok(())
}
#[tauri::command]
pub async fn pip_show(app: AppHandle) -> R {
    let w = app.get_webview_window("pip").ok_or("The small window is closed.")?;
    w.show().map_err(say)?;
    borrow_film(&app, Some(&w))?;
    w.set_focus().map_err(say)
}
/// Ends it. `back` also brings the app to the front, where the player opens again.
#[tauri::command]
pub async fn pip_close(app: AppHandle, back: bool) -> R {
    borrow_film(&app, None)?;
    if let Some(w) = app.get_webview_window("pip") {
        w.destroy().map_err(say)?;
    }
    if back {
        let m = main(&app)?;
        let _ = m.unminimize();
        let _ = m.set_focus();
    }
    Ok(())
}
#[tauri::command]
pub async fn pip_top(app: AppHandle, engine: tauri::State<'_, Eng>, on: Option<bool>) -> R<bool> {
    let mut s = engine.store.settings();
    if let Some(on) = on {
        s.pip_top = on;
        engine.store.save_settings(&s).map_err(say)?;
        if let Some(w) = app.get_webview_window("pip") {
            w.set_always_on_top(on).map_err(say)?;
        }
    }
    Ok(s.pip_top)
}
/// The film's proportions. The window takes them on, keeping its width.
#[tauri::command]
pub async fn pip_shape(app: AppHandle, aspect: f64) -> R {
    if !(0.4..=3.0).contains(&aspect) {
        return Ok(());
    }
    #[cfg(windows)]
    crate::surface::set_shape(aspect);
    let Some(w) = app.get_webview_window("pip") else { return Ok(()) };
    if w.is_fullscreen().unwrap_or(false) {
        return Ok(());
    }
    let s = w.inner_size().map_err(say)?;
    let h = (s.width as f64 / aspect).round() as u32;
    if h.abs_diff(s.height) > 2 {
        w.set_size(PhysicalSize::new(s.width, h)).map_err(say)?;
    }
    Ok(())
}
/// On the interface thread, and only returned from when it is done.
fn borrow_film(app: &AppHandle, w: Option<&WebviewWindow>) -> R {
    #[cfg(windows)]
    {
        let h = w.map(|w| w.hwnd().map(|h| h.0 as isize)).transpose().map_err(say)?;
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            crate::surface::set_pip(h.map(|h| h as _));
            let _ = tx.send(());
        })
        .map_err(say)?;
        rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(say)?;
    }
    let _ = (app, w);
    Ok(())
}
pub fn on_event(w: &tauri::Window, e: &WindowEvent) {
    match e {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            if !w.is_visible().unwrap_or(false) || w.is_fullscreen().unwrap_or(true) || w.is_minimized().unwrap_or(true) {
                return;
            }
            if let (Ok(p), Ok(s)) = (w.outer_position(), w.inner_size()) {
                *LAST.lock().unwrap() = Some([p.x, p.y, s.width as i32, s.height as i32]);
            }
        }
        WindowEvent::Destroyed => {
            remember(w.app_handle());
            let _ = w.app_handle().emit("ev", json!({"t": "pip", "open": false}));
        }
        _ => {}
    }
}
pub fn remember(app: &AppHandle) {
    if let (Some(r), Some(e)) = (LAST.lock().unwrap().take(), app.try_state::<Eng>()) {
        let mut s = e.store.settings();
        s.pip = Some(r);
        let _ = e.store.save_settings(&s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_never_opens_where_nobody_can_see_it() {
        let two = [[0, 0, 1920, 1080], [1920, -200, 2560, 1440]];
        assert!(on_a_screen([1500, 700, 480, 270], &two));
        assert!(on_a_screen([4000, 1100, 480, 270], &two), "half over an edge is fine");
        assert!(!on_a_screen([2200, 100, 480, 270], &two[..1]), "that screen was unplugged");
        assert!(!on_a_screen([1900, 1060, 480, 270], &two[..1]));
        assert_eq!(corner([480, 270], [0, 0, 1920, 1040], 24), [1416, 746, 480, 270]);
    }
}
