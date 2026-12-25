//! Starting other programs. Films come from other people, and what reads them is large and complicated, so each of
//! these programs gets only what its task needs: only film formats, no network, no children, a limit on memory, a low
//! place in Windows' order of trust where it writes no files, and an end when Afterlight ends or it takes too long.
//! None of this makes a broken decoder harmless. It can still read what this person can read.
use std::{
    io,
    ops::{Deref, DerefMut},
    path::Path,
    process::{Output, Stdio},
    time::Duration,
};
use tokio::process::{Child, Command};

/// Formats a film, a soundtrack, a subtitle file or a picture comes in. Not among them is everything that points to
/// other files or addresses (HLS, DASH, playlists, SDP) or holds a script (AviSynth).
pub const FORMATS: &str = "matroska,mov,avi,mpegts,mpeg,mpegvideo,m4v,h264,hevc,av1,obu,ivf,vc1,flv,live_flv,asf,asf_o,ogg,rm,nut,mxf,dv,wtv,h261,h263,yuv4mpegpipe,\
wav,w64,mp3,flac,aac,ac3,eac3,ac4,dts,dtshd,truehd,mlp,ape,tta,tak,wv,aiff,caf,amr,au,dsf,mpc,mpc8,\
srt,ass,webvtt,microdvd,subviewer,subviewer1,sami,mpl2,sup,vobsub,stl,realtext,lrc,\
image2,jpeg_pipe,png_pipe,webp_pipe,bmp_pipe,gif,gif_pipe,apng,tiff_pipe,jpegxl_pipe,jpegxl_anim";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trust {
    /// Reads a stranger's file and answers through a pipe.
    Reader,
    /// Reads a stranger's file, may use the graphics card and write files.
    Maker,
    /// Our own worker and installer, which start programs of their own.
    Helper,
}

pub fn command(p: &Path) -> Command {
    let mut c = Command::new(p);
    c.stdin(Stdio::null()).kill_on_drop(true);
    c
}
/// FFmpeg or FFprobe, held to reading one file. What follows is about that file.
pub fn film(p: &Path) -> Command {
    let mut c = command(p);
    c.args(["-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS]);
    c
}
/// One of Windows' own tools, by its full path, so a program with the same name elsewhere is never started instead.
#[cfg(windows)]
pub fn system32(name: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(&std::env::var_os("SystemRoot")?).join("System32").join(name);
    p.is_file().then_some(p)
}

/// A program that runs, with its limits. They end with it.
pub struct Kid {
    child: Child,
    #[cfg(windows)]
    _job: win::Job,
}
impl Deref for Kid {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}
impl DerefMut for Kid {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

/// Starts it with its limits already in place. If they can't be set, it doesn't run.
pub fn spawn(c: &mut Command, t: Trust) -> io::Result<Kid> {
    #[cfg(windows)]
    {
        // No console flash, below-normal priority so games and playback win, and asleep until the limits hold.
        c.creation_flags(0x0800_0000 | 0x0000_4000 | 0x0000_0004);
        let child = c.spawn()?;
        // An error here drops the child, which ends it.
        let _job = win::hold(&child, t)?;
        Ok(Kid { child, _job })
    }
    #[cfg(not(windows))]
    {
        let _ = t;
        Ok(Kid { child: c.spawn()? })
    }
}
/// Runs it to its end and hands back what it said, or fails once the time is up.
pub async fn run(c: &mut Command, t: Trust, most: Duration) -> io::Result<Output> {
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut k = spawn(c, t)?;
    let (mut out, mut err) = (k.stdout.take().unwrap(), k.stderr.take().unwrap());
    let all = async {
        use tokio::io::AsyncReadExt;
        let (mut a, mut b) = (vec![], vec![]);
        // Whatever it says beyond this isn't an answer any more.
        let (mut o, mut e) = ((&mut out).take(256 << 20), (&mut err).take(1 << 20));
        let said = async {
            o.read_to_end(&mut a).await?;
            if a.len() == 256 << 20 {
                return Err(io::Error::other("it said too much"));
            }
            Ok(())
        };
        let why = async {
            e.read_to_end(&mut b).await?;
            tokio::io::copy(e.get_mut(), &mut tokio::io::sink()).await.map(|_| ())
        };
        tokio::try_join!(said, why)?;
        Ok(Output { status: k.wait().await?, stdout: a, stderr: b })
    };
    tokio::time::timeout(most, all).await.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "it took too long"))?
}

#[cfg(windows)]
mod win {
    use super::Trust;
    use std::{ffi::c_void, io, mem::size_of, ptr::null};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            AllocateAndInitializeSid, FreeSid, SECURITY_MANDATORY_LABEL_AUTHORITY, SID_AND_ATTRIBUTES, SetTokenInformation,
            TOKEN_ADJUST_DEFAULT, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
        },
        System::{JobObjects::*, Threading::OpenProcessToken},
    };
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(p: HANDLE) -> i32;
    }
    pub struct Job(HANDLE);
    // SAFETY: a job handle may be used and closed from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
    fn ok(r: i32) -> io::Result<()> {
        if r == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
    pub fn hold(child: &tokio::process::Child, t: Trust) -> io::Result<Job> {
        let p = child.raw_handle().ok_or_else(|| io::Error::other("it ended at once"))? as HANDLE;
        unsafe {
            let j = CreateJobObjectW(null(), null());
            if j.is_null() {
                return Err(io::Error::last_os_error());
            }
            let j = Job(j);
            let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            // The last handle to the job is ours, so it all ends with Afterlight, even after a crash.
            let mut f = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            if t != Trust::Helper {
                f |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                l.BasicLimitInformation.ActiveProcessLimit = 1;
                l.ProcessMemoryLimit = if t == Trust::Reader { 2 << 30 } else { 8 << 30 };
            }
            l.BasicLimitInformation.LimitFlags = f;
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            ok(SetInformationJobObject(j.0, JobObjectExtendedLimitInformation, (&raw const l).cast(), size))?;
            if t != Trust::Helper {
                // No clipboard, no other program's windows, no signing out or shutting down.
                let u = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                    UIRestrictionsClass: JOB_OBJECT_UILIMIT_HANDLES
                        | JOB_OBJECT_UILIMIT_READCLIPBOARD
                        | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                        | JOB_OBJECT_UILIMIT_GLOBALATOMS
                        | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                        | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                        | JOB_OBJECT_UILIMIT_DESKTOP
                        | JOB_OBJECT_UILIMIT_EXITWINDOWS,
                };
                let size = size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32;
                ok(SetInformationJobObject(j.0, JobObjectBasicUIRestrictions, (&raw const u).cast(), size))?;
            }
            ok(AssignProcessToJobObject(j.0, p))?;
            if t == Trust::Reader {
                low(p)?;
            }
            if NtResumeProcess(p) < 0 {
                return Err(io::Error::other("it couldn't start"));
            }
            Ok(j)
        }
    }
    /// Low integrity: Windows lets it change nothing of this person's, neither files nor settings nor other programs.
    unsafe fn low(p: HANDLE) -> io::Result<()> {
        unsafe {
            let (mut t, mut sid): (HANDLE, *mut c_void) = (std::ptr::null_mut(), std::ptr::null_mut());
            ok(OpenProcessToken(p, TOKEN_ADJUST_DEFAULT | TOKEN_QUERY, &mut t))?;
            let t = Job(t);
            const LOW: u32 = 0x1000;
            // SE_GROUP_INTEGRITY, which windows-sys keeps elsewhere.
            const GROUP_INTEGRITY: u32 = 0x20;
            ok(AllocateAndInitializeSid(&SECURITY_MANDATORY_LABEL_AUTHORITY, 1, LOW, 0, 0, 0, 0, 0, 0, 0, &mut sid))?;
            let l = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: GROUP_INTEGRITY } };
            let r = ok(SetTokenInformation(
                t.0,
                TokenIntegrityLevel,
                (&raw const l).cast(),
                size_of::<TOKEN_MANDATORY_LABEL>() as u32 + 12,
            ));
            FreeSid(sid);
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sh(s: &str) -> Command {
        let mut c = if cfg!(windows) { command(Path::new("cmd")) } else { command(Path::new("sh")) };
        c.args([if cfg!(windows) { "/C" } else { "-c" }, s]);
        c
    }
    #[tokio::test]
    async fn an_end_comes_for_everything() {
        let o = run(&mut sh("echo hello"), Trust::Reader, Duration::from_secs(20)).await.unwrap();
        assert!(o.status.success() && o.stdout.starts_with(b"hello"), "{o:?}");
        let t = std::time::Instant::now();
        let long = if cfg!(windows) { "for /L %i in (0,0,1) do @rem" } else { "sleep 30" };
        let r = run(&mut sh(long), Trust::Maker, Duration::from_millis(600)).await;
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(10));
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn a_reader_starts_nothing_and_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x.txt");
        let write = format!("echo x> \"{}\"", f.display());
        // The quotes have to reach cmd as they are.
        let mut c = command(Path::new("cmd"));
        c.raw_arg("/C").raw_arg(&write);
        let _ = run(&mut c, Trust::Reader, Duration::from_secs(20)).await;
        assert!(!f.exists(), "wrote a file");
        let mut c = command(Path::new("cmd"));
        c.raw_arg("/C").raw_arg(&write);
        run(&mut c, Trust::Maker, Duration::from_secs(20)).await.unwrap();
        assert!(f.exists(), "a maker may");
        for (t, may) in [(Trust::Reader, false), (Trust::Maker, false), (Trust::Helper, true)] {
            let o = run(&mut sh("whoami"), t, Duration::from_secs(20)).await.unwrap();
            assert_eq!(!o.stdout.is_empty(), may, "{t:?} started another program");
        }
    }
    /// Files that name other files or addresses, whatever they call themselves.
    #[tokio::test]
    async fn a_film_can_only_be_a_film() {
        let d = tempfile::tempdir().unwrap();
        let tool = Path::new("ffprobe");
        std::fs::write(d.path().join("secret.srt"), "1\n00:00:01,000 --> 00:00:02,000\nsecret\n").unwrap();
        let list = "#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\nsecret.srt\n#EXT-X-ENDLIST\n";
        for (name, body) in [
            ("a.mkv", list),
            ("a.m3u8", list),
            ("b.mkv", "ffconcat version 1.0\nfile secret.srt\n"),
            ("c.avs", "DirectShowSource(\"secret.srt\")"),
            ("d.mp4", "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\"></MPD>"),
            ("e.sdp", "v=0\r\nc=IN IP4 127.0.0.1\r\nm=video 9 RTP/AVP 96\r\n"),
        ] {
            let p = d.path().join(name);
            std::fs::write(&p, body).unwrap();
            let mut c = film(tool);
            let o = run(c.args(["-v", "error", "-show_format"]).arg(&p), Trust::Reader, Duration::from_secs(20)).await.unwrap();
            assert!(!o.status.success(), "{name}: {}", String::from_utf8_lossy(&o.stdout));
        }
        let mut c = film(tool);
        let c = c.args(["-v", "error", "-show_format"]).arg(d.path().join("secret.srt"));
        assert!(run(c, Trust::Reader, Duration::from_secs(20)).await.unwrap().status.success());
    }
}
