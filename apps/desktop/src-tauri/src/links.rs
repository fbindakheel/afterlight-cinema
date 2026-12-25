//! `afterlight://` links in Windows, for this user only.
//!
//! The installers register themselves. A portable copy does it here, and only while no other copy that still
//! exists has the links, so two copies never fight over them.
#[derive(serde::Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    Nobody,
    Here,
    Another,
}
/// The program a registered command starts: `"C:\...\afterlight-cinema.exe" "%1"`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn program(command: &str) -> Option<&str> {
    command.trim().strip_prefix('"')?.split_once('"').map(|x| x.0).filter(|p| !p.is_empty())
}

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::System::Registry::*;
    const KEY: &str = "Software\\Classes\\afterlight";
    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    pub fn command() -> Option<String> {
        let (k, mut b, mut n) = (w("afterlight\\shell\\open\\command"), vec![0u16; 2048], 4096u32);
        // This view joins what is registered for this user and for everyone.
        let r = unsafe {
            RegGetValueW(
                HKEY_CLASSES_ROOT,
                k.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                b.as_mut_ptr().cast(),
                &mut n,
            )
        };
        (r == 0).then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }
    pub fn put(exe: &str) -> bool {
        let set = |sub: &str, name: &str, v: &str| {
            let (k, name, v) = (w(&format!("{KEY}{sub}")), w(name), w(v));
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2) == 0
            }
        };
        set("", "", "URL:Afterlight Cinema invitation")
            && set("", "URL Protocol", "")
            && set("\\DefaultIcon", "", &format!("\"{exe}\",0"))
            && set("\\shell\\open\\command", "", &format!("\"{exe}\" \"%1\""))
    }
    pub fn remove() {
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w(KEY).as_ptr()) };
    }
}
#[cfg(windows)]
fn me() -> Option<String> {
    std::env::current_exe().ok()?.to_str().map(|s| s.trim_start_matches("\\\\?\\").to_string())
}
#[cfg(windows)]
pub fn owner() -> Owner {
    let Some(c) = registry::command() else { return Owner::Nobody };
    match program(&c) {
        Some(p) if me().is_some_and(|m| m.eq_ignore_ascii_case(p)) => Owner::Here,
        Some(p) if std::path::Path::new(p).exists() => Owner::Another,
        // That copy was moved or deleted.
        _ => Owner::Nobody,
    }
}
/// Takes the links, or gives them back if they are ours.
#[cfg(windows)]
pub fn set(on: bool) -> Owner {
    if on {
        if let Some(m) = me() {
            registry::put(&m);
        }
    } else if owner() == Owner::Here {
        registry::remove();
    }
    owner()
}
#[cfg(not(windows))]
pub fn owner() -> Owner {
    Owner::Nobody
}
#[cfg(not(windows))]
pub fn set(_: bool) -> Owner {
    Owner::Nobody
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_registered_program() {
        assert_eq!(super::program(r#""C:\My Apps\afterlight-cinema.exe" "%1""#), Some(r"C:\My Apps\afterlight-cinema.exe"));
        for s in ["", "\"\"", "notepad.exe %1", "\"unclosed"] {
            assert_eq!(super::program(s), None);
        }
    }
}
