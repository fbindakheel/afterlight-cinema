//! The video's own window, kept exactly behind the app window.
//!
//! While a film plays, the WebView is transparent and Windows shows whatever lies behind the app.
//! We make sure that is always this window: borderless, same place and size, directly below in
//! the stacking order. A child window inside the app does not work: tested on Windows 11, the
//! desktop showed through instead of the child.
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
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
static ACTIVE: AtomicBool = AtomicBool::new(false);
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

/// Shows the video window while something is loaded. Safe to call from any thread.
pub fn set_active(on: bool) {
    if ACTIVE.swap(on, SeqCst) != on {
        unsafe { PostMessageW(APP.load(SeqCst) as HWND, WM_SYNC, 0, 0) };
    }
}

fn sync() {
    let (app, video) = (APP.load(SeqCst) as HWND, VIDEO.load(SeqCst) as HWND);
    unsafe {
        let mut cloak = 0u32;
        DwmGetWindowAttribute(app, DWMWA_CLOAKED as u32, &mut cloak as *mut u32 as _, 4);
        if !ACTIVE.load(SeqCst) || cloak != 0 || IsIconic(app) != 0 || IsWindowVisible(app) == 0 {
            ShowWindow(video, SW_HIDE);
            return;
        }
        let (mut r, mut p): (RECT, POINT) = (std::mem::zeroed(), std::mem::zeroed());
        GetClientRect(app, &mut r);
        ClientToScreen(app, &mut p);
        SetWindowPos(video, app, p.x, p.y, r.right, r.bottom, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
    }
}

/// The video window's own rule: whatever tries to raise or activate it, it stays below the app.
unsafe extern "system" fn stay_behind(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l as *mut WINDOWPOS);
                p.hwndInsertAfter = APP.load(SeqCst) as HWND;
                p.flags = (p.flags & !SWP_NOZORDER) | SWP_NOACTIVATE;
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

unsafe extern "system" fn follow(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let r = unsafe { DefSubclassProc(h, m, w, l) };
    match m {
        // Every move, resize, raise, minimize and restore ends in one of these.
        WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_SYNC => sync(),
        WM_DESTROY => unsafe {
            DestroyWindow(VIDEO.load(SeqCst) as HWND);
        },
        _ => {}
    }
    r
}
unsafe extern "system" fn cloaked(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW && h as isize == APP.load(SeqCst) {
        sync();
    }
}
