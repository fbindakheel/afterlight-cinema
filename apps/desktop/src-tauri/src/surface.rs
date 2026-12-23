//! A native child window that sits below the WebView and hosts libmpv's output. The WebView is
//! transparent while a film plays, so controls composite over the video without copying frames.
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use windows_sys::Win32::{Foundation::{HWND, RECT}, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};

static SURFACE: AtomicIsize = AtomicIsize::new(0);
const SS_BLACKRECT: u32 = 4;

pub fn create(parent: HWND) -> isize {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(parent, &mut r);
        let h = CreateWindowExW(WS_EX_NOPARENTNOTIFY, class.as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | SS_BLACKRECT, 0, 0, r.right, r.bottom, parent, std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null());
        SURFACE.store(h as isize, SeqCst);
        SetWindowPos(h, HWND_BOTTOM, 0, 0, r.right, r.bottom, SWP_NOACTIVATE);
        h as isize
    }
}
/// libmpv follows its parent's size by itself; this keeps the parent filling the window, at the bottom.
pub fn resize(w: i32, h: i32) {
    let s = SURFACE.load(SeqCst);
    if s != 0 { unsafe { SetWindowPos(s as HWND, HWND_BOTTOM, 0, 0, w, h, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); } }
}
