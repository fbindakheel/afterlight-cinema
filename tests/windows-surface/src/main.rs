//! Windows-only check that the video window stays exactly behind the app window.
#[cfg(windows)]
#[path = "../../../apps/desktop/src-tauri/src/surface.rs"]
mod surface;
#[cfg(windows)]
fn main() {
    use windows_sys::Win32::{Foundation::*, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::*};
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let new = |x| {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                x,
                50,
                640,
                400,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        let (other, app) = (new(80), new(50));
        assert!(!app.is_null() && !other.is_null(), "no desktop to test on");
        let video = surface::create(app) as HWND;
        assert!(!video.is_null(), "video window was not created");
        let pump = || {
            for _ in 0..30 {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let check = |what: &str| {
            pump();
            let (mut c, mut v, mut p): (RECT, RECT, POINT) = (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
            GetClientRect(app, &mut c);
            ClientToScreen(app, &mut p);
            GetWindowRect(video, &mut v);
            assert_eq!((v.left, v.top, v.right - v.left, v.bottom - v.top), (p.x, p.y, c.right, c.bottom), "{what}: same place");
            let mut next = GetWindow(app, GW_HWNDNEXT);
            while !next.is_null() && next != video && IsWindowVisible(next) == 0 {
                next = GetWindow(next, GW_HWNDNEXT);
            }
            if next != video {
                let mut h = GetTopWindow(std::ptr::null_mut());
                while !h.is_null() {
                    let mut b = [0u16; 64];
                    GetClassNameW(h, b.as_mut_ptr(), 64);
                    if IsWindowVisible(h) != 0 {
                        println!(
                            "  {h:?} {} app={} video={} other={}",
                            String::from_utf16_lossy(&b).trim_end_matches('\0'),
                            h == app,
                            h == video,
                            h == other
                        );
                    }
                    h = GetWindow(h, GW_HWNDNEXT);
                }
            }
            assert_eq!(next, video, "{what}: directly behind");
            assert!(IsWindowVisible(video) != 0, "{what}: visible");
            println!("ok  {what}");
        };
        pump();
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  hidden while nothing plays");
        surface::set_active(true);
        pump();
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  hidden while playing on behind another page");
        surface::set_in_view(true);
        assert!(IsWindowVisible(video) != 0, "already there when the call returns");
        check("playing");
        SetWindowPos(app, std::ptr::null_mut(), 200, 120, 900, 560, SWP_NOZORDER);
        check("moved and resized");
        SetWindowPos(other, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        check("another window in front");
        SetWindowPos(app, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        check("brought back to front");
        ShowWindow(app, SW_MAXIMIZE);
        check("maximized");
        ShowWindow(app, SW_MINIMIZE);
        pump();
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  hidden when minimized");
        ShowWindow(app, SW_RESTORE);
        check("restored");
        surface::set_in_view(false);
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  hidden the moment the player closes");
        ShowWindow(app, SW_MINIMIZE);
        pump();
        ShowWindow(app, SW_RESTORE);
        pump();
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  stays hidden through minimize and restore");
        surface::set_in_view(true);
        check("player opened again");
        surface::set_active(false);
        pump();
        assert_eq!(IsWindowVisible(video), 0);
        println!("ok  hidden when stopped\nPASS");
    }
}
#[cfg(not(windows))]
fn main() {}
