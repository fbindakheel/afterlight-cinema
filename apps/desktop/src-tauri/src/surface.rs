//! The video's own window, kept exactly behind the app window.
//!
//! While a film plays, the WebView is transparent and Windows shows whatever lies behind the app.
//! We make sure that is always this window: borderless, same place and size, directly below in
//! the stacking order. It exists on screen only while the player itself is open: Windows animates the
//! app when it is minimized or restored, and a full-size film behind a shrinking window would show
//! around its edges. Those animations are switched off for the moments when the film is on screen.
//! Below the film lies a plain black window. When the film leaves, the page has said that it is solid again, but
//! Windows may still show its older, transparent picture for a moment. Then that is black, and not the desktop.
//!  A child window inside the app does not work: tested on Windows 11, the
//! desktop showed through instead of the child.
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DWMWA_TRANSITIONS_FORCEDISABLED, DwmGetWindowAttribute, DwmSetWindowAttribute},
        Gdi::{BLACK_BRUSH, ClientToScreen, GetStockObject},
    },
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentProcessId},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

static APP: AtomicIsize = AtomicIsize::new(0);
static VIDEO: AtomicIsize = AtomicIsize::new(0);
static BACKDROP: AtomicIsize = AtomicIsize::new(0);
/// The film is behind the app itself.
static BEHIND_APP: AtomicBool = AtomicBool::new(false);
/// So is the black window, below the film, and `LINGER` longer than the film.
static BACKED: AtomicBool = AtomicBool::new(false);
/// How long, in milliseconds, a page can take from being solid to being seen as solid. Far more than was ever measured.
const LINGER: u32 = 1000;
const LEFT: usize = 0x3A2;
/// Something is loaded.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The player is open in the interface, rather than playing on behind another page.
static IN_VIEW: AtomicBool = AtomicBool::new(false);
/// The small window, while it is the one that shows the film.
static PIP: AtomicIsize = AtomicIsize::new(0);
/// Width over height, in thousandths, that the small window keeps while it is resized. 0 leaves it free.
static SHAPE: AtomicIsize = AtomicIsize::new(0);
/// Only while the video window itself joins or leaves the windows that stay on top.
static RAISING: AtomicBool = AtomicBool::new(false);
const WM_SYNC: u32 = WM_APP + 0x3A1;

/// Must run on the interface thread. Returns the window libmpv should draw into.
pub fn create(app: HWND) -> isize {
    let class: Vec<u16> = "AfterlightVideo\0".encode_utf16().collect();
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(stay_behind);
        wc.hInstance = module;
        wc.hbrBackground = GetStockObject(BLACK_BRUSH) as _;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // A tool window stays out of the taskbar and Alt+Tab; it never takes focus.
        let video = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            1280,
            720,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        let plain: Vec<u16> = "AfterlightBackdrop\0".encode_utf16().collect();
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.lpszClassName = plain.as_ptr();
        RegisterClassW(&wc);
        let backdrop = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            plain.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            1280,
            720,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        BACKDROP.store(backdrop as isize, SeqCst);
        APP.store(app as isize, SeqCst);
        VIDEO.store(video as isize, SeqCst);
        SetWindowSubclass(app, Some(follow), 1, 0);
        // Switching virtual desktops hides ("cloaks") the app without telling it to move or close.
        SetWinEventHook(
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            std::ptr::null_mut(),
            Some(cloaked),
            GetCurrentProcessId(),
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        video as isize
    }
}

/// Tells whether something is loaded. Safe to call from any thread.
pub fn set_active(on: bool) {
    if ACTIVE.swap(on, SeqCst) != on {
        unsafe { PostMessageW(APP.load(SeqCst) as HWND, WM_SYNC, 0, 0) };
    }
}

/// Tells whether the player is what the person is looking at. Waits until the window has followed, so the
/// page can turn transparent (or solid) knowing what is behind it.
pub fn set_in_view(on: bool) {
    if on {
        // Coming back from the small window, the app's page can be faster than that window is closed. The film would
        // still be behind it then, and the desktop behind the app.
        PIP.store(0, SeqCst);
    }
    IN_VIEW.store(on, SeqCst);
    unsafe { SendMessageW(APP.load(SeqCst) as HWND, WM_SYNC, 0, 0) };
}

/// Moves the film behind the small window, or back behind the app. The same window goes along, so the player
/// notices nothing but a new size. Must run on the interface thread.
pub fn set_pip(h: Option<HWND>) {
    if let Some(h) = h {
        unsafe { SetWindowSubclass(h, Some(follow), 1, 0) };
    }
    PIP.store(h.map_or(0, |h| h as isize), SeqCst);
    sync();
}
pub fn set_shape(aspect: f64) {
    SHAPE.store((aspect * 1000.0) as isize, SeqCst);
}
/// The window the film belongs behind right now.
fn front() -> HWND {
    match PIP.load(SeqCst) {
        0 => APP.load(SeqCst) as HWND,
        p => p as HWND,
    }
}

fn sync() {
    let at = |a: &AtomicIsize| a.load(SeqCst) as HWND;
    let (app, video, small) = (at(&APP), at(&VIDEO), PIP.load(SeqCst) != 0);
    let behind_app = ACTIVE.load(SeqCst) && IN_VIEW.load(SeqCst) && !small;
    let was = BEHIND_APP.swap(behind_app, SeqCst);
    unsafe {
        if behind_app {
            KillTimer(app, LEFT);
            BACKED.store(true, SeqCst);
        } else if was {
            SetTimer(app, LEFT, LINGER, None);
        }
        // The film first: when it goes, the black window is already below it.
        place(video, front(), front(), behind_app || ACTIVE.load(SeqCst) && small);
        place(at(&BACKDROP), app, if behind_app { video } else { app }, BACKED.load(SeqCst));
    }
}
/// Puts one of our windows exactly behind `front`, below `above` in the stacking order, or hides it.
unsafe fn place(window: HWND, front: HWND, above: HWND, shown: bool) {
    unsafe {
        let still = i32::from(shown);
        DwmSetWindowAttribute(front, DWMWA_TRANSITIONS_FORCEDISABLED as u32, &still as *const i32 as _, 4);
        let mut cloak = 0u32;
        DwmGetWindowAttribute(front, DWMWA_CLOAKED as u32, &mut cloak as *mut u32 as _, 4);
        if !shown || cloak != 0 || IsIconic(front) != 0 || IsWindowVisible(front) == 0 {
            ShowWindow(window, SW_HIDE);
            return;
        }
        let (mut r, mut p): (RECT, POINT) = (std::mem::zeroed(), std::mem::zeroed());
        GetClientRect(front, &mut r);
        ClientToScreen(front, &mut p);
        let on_top = |h| GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        if on_top(front) != on_top(window) {
            RAISING.store(true, SeqCst);
            let to = if on_top(front) { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(window, to, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE);
            RAISING.store(false, SeqCst);
        }
        SetWindowPos(window, above, p.x, p.y, r.right, r.bottom, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
    }
}

/// The video window's own rule: whatever tries to raise or activate it, it stays below the app.
unsafe extern "system" fn stay_behind(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_WINDOWPOSCHANGING if !RAISING.load(SeqCst) => {
                let p = &mut *(l as *mut WINDOWPOS);
                p.hwndInsertAfter = front();
                p.flags = (p.flags & !SWP_NOZORDER) | SWP_NOACTIVATE;
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// The picture fills the small window whichever edge is pulled.
fn keep_shape(edge: u32, r: &mut RECT) {
    let shape = SHAPE.load(SeqCst) as i64;
    if shape < 300 {
        return;
    }
    let (w, h) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
    if matches!(edge, WMSZ_TOP | WMSZ_BOTTOM) {
        r.right = r.left + (h * shape / 1000) as i32;
    } else if matches!(edge, WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        r.top = r.bottom - (w * 1000 / shape) as i32;
    } else {
        r.bottom = r.top + (w * 1000 / shape) as i32;
    }
}
unsafe extern "system" fn follow(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let pip = h as isize != APP.load(SeqCst);
    if m == WM_SIZING && pip {
        keep_shape(w as u32, unsafe { &mut *(l as *mut RECT) });
    }
    if m == WM_TIMER && w == LEFT && !pip {
        unsafe { KillTimer(h, LEFT) };
        // A film that came back in the meantime keeps it.
        BACKED.store(BEHIND_APP.load(SeqCst), SeqCst);
        sync();
        return 0;
    }
    let r = unsafe { DefSubclassProc(h, m, w, l) };
    match m {
        // Every move, resize, raise, minimize and restore ends in one of these.
        WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_SYNC => sync(),
        WM_DESTROY if pip => {
            if PIP.load(SeqCst) == h as isize {
                PIP.store(0, SeqCst);
                sync();
            }
        }
        WM_DESTROY => unsafe {
            DestroyWindow(VIDEO.load(SeqCst) as HWND);
            DestroyWindow(BACKDROP.load(SeqCst) as HWND);
        },
        _ => {}
    }
    r
}
unsafe extern "system" fn cloaked(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW && h == front() {
        sync();
    }
}
