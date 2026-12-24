//! How busy this PC is, for the hosting page. Measured between two looks, and only while someone looks.
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// When, the processor's counters of busy and all time, and what was answered.
type Look = (Instant, (u64, u64), Value);
#[derive(Default)]
pub struct Usage {
    last: Mutex<Option<Look>>,
    #[cfg(windows)]
    gpu: Mutex<Option<gpu::Counter>>,
}
impl Usage {
    /// Percent of the processor and of the busiest part of the graphics card. Null where it can't be known.
    pub fn now(&self) -> Value {
        let mut l = self.last.lock();
        if let Some((t, _, v)) = &*l
            && t.elapsed() < Duration::from_millis(900)
        {
            return v.clone();
        }
        let ticks = cpu().unwrap_or_default();
        let part = l.as_ref().filter(|x| x.0.elapsed() < Duration::from_secs(30)).and_then(|(_, was, _)| {
            let (busy, all) = (ticks.0.saturating_sub(was.0), ticks.1.saturating_sub(was.1));
            (all > 0).then(|| (busy as f64 / all as f64 * 100.0).clamp(0.0, 100.0))
        });
        #[cfg(windows)]
        let gpu = {
            let mut g = self.gpu.lock();
            if g.is_none() {
                *g = gpu::Counter::open();
            }
            g.as_ref().and_then(gpu::Counter::read)
        };
        #[cfg(not(windows))]
        let gpu: Option<f64> = None;
        let v = json!({"cpu": part, "gpu": gpu});
        *l = Some((Instant::now(), ticks, v.clone()));
        v
    }
    /// Lets go of the system's counters once nobody looks.
    pub fn rest(&self) {
        let old = self.last.lock().as_ref().is_some_and(|x| x.0.elapsed() > Duration::from_secs(30));
        if old {
            *self.last.lock() = None;
            #[cfg(windows)]
            {
                *self.gpu.lock() = None;
            }
        }
    }
}
/// Busy and total time of all processors since the PC started.
#[cfg(target_os = "linux")]
fn cpu() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/stat").ok()?;
    let v: Vec<u64> = s.lines().next()?.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    let all: u64 = v.iter().take(8).sum();
    Some((all - v.get(3)? - v.get(4)?, all))
}
#[cfg(windows)]
fn cpu() -> Option<(u64, u64)> {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (z, z, z);
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
    let n = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // Kernel time includes idle time.
    let all = n(kernel) + n(user);
    ok.then(|| (all - n(idle), all))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn cpu() -> Option<(u64, u64)> {
    None
}

/// The same figures Task Manager shows: per kind of work (3D, video encoding and so on), of which the highest counts.
#[cfg(windows)]
mod gpu {
    use std::collections::HashMap;
    use windows_sys::Win32::System::Performance::*;
    pub struct Counter(isize, isize);
    unsafe impl Send for Counter {}
    impl Drop for Counter {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.0 as _) };
        }
    }
    impl Counter {
        pub fn open() -> Option<Counter> {
            let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage\0".encode_utf16().collect();
            let (mut q, mut c) = (Default::default(), Default::default());
            unsafe {
                if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                    return None;
                }
                let me = Counter(q as isize, 0);
                if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) != 0 || PdhCollectQueryData(q) != 0 {
                    return None;
                }
                std::mem::forget(me);
            }
            Some(Counter(q as isize, c as isize))
        }
        pub fn read(&self) -> Option<f64> {
            unsafe {
                if PdhCollectQueryData(self.0 as _) != 0 {
                    return None;
                }
                let (mut size, mut n) = (0u32, 0u32);
                PdhGetFormattedCounterArrayW(self.1 as _, PDH_FMT_DOUBLE, &mut size, &mut n, std::ptr::null_mut());
                if size == 0 || size > 8 << 20 {
                    return None;
                }
                // Aligned for the structures at its start; the names they point to follow them.
                let mut buf = vec![0u64; (size as usize).div_ceil(8)];
                let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(self.1 as _, PDH_FMT_DOUBLE, &mut size, &mut n, items) != 0 {
                    return None;
                }
                let mut sum = HashMap::<String, f64>::new();
                for i in std::slice::from_raw_parts(items, n as usize) {
                    if i.FmtValue.CStatus != PDH_CSTATUS_VALID_DATA && i.FmtValue.CStatus != PDH_CSTATUS_NEW_DATA {
                        continue;
                    }
                    let len = (0..512).take_while(|k| *i.szName.add(*k) != 0).count();
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len));
                    // pid_1234_luid_…_phys_0_eng_3_engtype_VideoEncode: the same unit across all programs.
                    let unit = name.split_once("_luid_").map_or(name.clone(), |x| x.1.to_string());
                    *sum.entry(unit).or_default() += i.FmtValue.Anonymous.doubleValue;
                }
                sum.into_values().reduce(f64::max).map(|x| x.clamp(0.0, 100.0))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn measures_between_two_looks() {
        let u = super::Usage::default();
        assert!(u.now()["cpu"].is_null(), "nothing to compare with yet");
        std::thread::sleep(std::time::Duration::from_millis(950));
        assert!((0.0..=100.0).contains(&u.now()["cpu"].as_f64().unwrap()));
    }
}
