//! Windows' own closed box, an AppContainer, for the programs that read what other people made. Inside it a program
//! has no network, not even to this PC, and sees none of this person's files, passwords or other programs. It gets
//! what it works on as an open file, so it never needs a path. Nothing here asks for administrator rights.
use super::tools::Trust;
use std::{
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{
        Authorization::*,
        Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName},
        *,
    },
    Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ},
    System::{Pipes::CreatePipe, Threading::*},
};

/// Windows knows each box by its name. The same ones every time, so what they may read is set only once. A film that
/// takes over the program reading it must not get at what another kind of program works on.
fn name(t: Trust) -> &'static str {
    match t {
        Trust::Reader => "app.afterlight.cinema.reader",
        Trust::Maker => "app.afterlight.cinema.maker",
        Trust::Helper => "app.afterlight.cinema.worker",
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn ok(r: BOOL) -> io::Result<()> {
    if r == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

struct Sid(PSID);
// SAFETY: it is never changed or freed after it was made.
unsafe impl Send for Sid {}
unsafe impl Sync for Sid {}
fn sid(t: Trust) -> io::Result<PSID> {
    static SIDS: [OnceLock<Result<Sid, i32>>; 3] = [const { OnceLock::new() }; 3];
    let r = SIDS[t as usize].get_or_init(|| unsafe {
        let (name, about, mut s) = (wide(name(t)), wide("Afterlight Cinema: reading films"), null_mut());
        // It exists from the second time on. Its name alone gives its identity then.
        let made = CreateAppContainerProfile(name.as_ptr(), about.as_ptr(), about.as_ptr(), null(), 0, &mut s);
        if made >= 0 && !s.is_null() {
            return Ok(Sid(s));
        }
        match DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut s) {
            r if r >= 0 && !s.is_null() => Ok(Sid(s)),
            r => Err(r),
        }
    });
    match r {
        Ok(s) => Ok(s.0),
        Err(e) => Err(io::Error::from_raw_os_error(*e)),
    }
}

/// Every box may read this already, as it is for Windows' own folders and for programs installed for everyone.
fn all_boxes() -> io::Result<Vec<u8>> {
    let (mut v, mut n) = (vec![0u8; SECURITY_MAX_SID_SIZE as usize], SECURITY_MAX_SID_SIZE);
    unsafe { ok(CreateWellKnownSid(WinBuiltinAnyPackageSid, null_mut(), v.as_mut_ptr().cast(), &mut n))? };
    Ok(v)
}
/// Lets the box read one of Afterlight's own folders, with everything in it. Never called for a person's folder.
/// Where that can't be set, such as on a drive without permissions, starting the program shows whether it is needed.
pub fn may_read(dir: &Path, t: Trust) -> io::Result<()> {
    unsafe {
        let (sid, all, path) = (sid(t)?, all_boxes()?, wide(dir));
        let (mut acl, mut sd): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let e = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        );
        if e != 0 {
            return Err(io::Error::from_raw_os_error(e as i32));
        }
        let _sd = Local(sd);
        const READ: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
        // Without a list everyone may read it. Writing one would shut everyone else out.
        if acl.is_null() {
            return Ok(());
        }
        {
            for i in 0..u32::from((*acl).AceCount) {
                let mut a: *mut c_void = null_mut();
                if GetAce(acl, i, &mut a) == 0 {
                    continue;
                }
                let a = &*(a as *const ACCESS_ALLOWED_ACE);
                let who = (&raw const a.SidStart) as PSID;
                // ACCESS_ALLOWED_ACE_TYPE is 0.
                if a.Header.AceType == 0
                    && a.Mask & READ == READ
                    && (EqualSid(who, sid) != 0 || EqualSid(who, all.as_ptr() as PSID) != 0)
                {
                    return Ok(());
                }
            }
        }
        let mut one: EXPLICIT_ACCESS_W = std::mem::zeroed();
        one.grfAccessPermissions = READ;
        one.grfAccessMode = GRANT_ACCESS;
        one.grfInheritance = SUB_CONTAINERS_AND_OBJECTS_INHERIT;
        one.Trustee.TrusteeForm = TRUSTEE_IS_SID;
        one.Trustee.TrusteeType = TRUSTEE_IS_WELL_KNOWN_GROUP;
        one.Trustee.ptstrName = sid as *mut u16;
        let mut new: *mut ACL = null_mut();
        let e = SetEntriesInAclW(1, &one, acl, &mut new);
        if e != 0 {
            return Err(io::Error::from_raw_os_error(e as i32));
        }
        let _new = Local(new.cast());
        let e =
            SetNamedSecurityInfoW(path.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), new, null());
        if e == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(e as i32)) }
    }
}
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

/// One argument, written so that the program on the other side reads back exactly this.
fn quote(a: &OsStr, out: &mut Vec<u16>) {
    let (q, b) = (u16::from(b'"'), u16::from(b'\\'));
    // Quotes only where they are needed: cmd doesn't take "/C" for /C.
    if !a.is_empty() && !a.encode_wide().any(|c| c == q || c == u16::from(b' ') || c == u16::from(b'\t')) {
        return out.extend(a.encode_wide());
    }
    out.push(q);
    let mut slashes = 0;
    for c in a.encode_wide() {
        if c == b {
            slashes += 1;
        } else {
            // Before a quote every backslash counts double, and the quote needs one of its own.
            if c == q {
                out.extend(std::iter::repeat_n(b, slashes + 1));
            }
            slashes = 0;
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n(b, slashes));
    out.push(q);
}

/// Only what Windows itself needs. Everything else in our environment is nobody's business in there.
fn environment(more: &[(OsString, OsString)]) -> Vec<u16> {
    let keep = [
        "SystemRoot",
        "windir",
        "SystemDrive",
        "ProgramData",
        "ProgramFiles",
        // Without it Windows starts nothing in a box (error 203). In there it names the box's own empty folder.
        "LOCALAPPDATA",
        "NUMBER_OF_PROCESSORS",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "PROCESSOR_IDENTIFIER",
        "PROCESSOR_LEVEL",
        "PROCESSOR_REVISION",
    ];
    let mut l: Vec<(OsString, OsString)> = keep.iter().filter_map(|k| Some((OsString::from(k), std::env::var_os(k)?))).collect();
    if let Some(r) = std::env::var_os("SystemRoot") {
        l.push(("PATH".into(), Path::new(&r).join("System32").into()));
    }
    l.extend(more.iter().cloned());
    // Windows wants them in order, whatever their case.
    l.sort_by_key(|x| x.0.to_ascii_uppercase());
    let mut out = vec![];
    for (k, v) in l {
        out.extend(k.encode_wide().chain([u16::from(b'=')]).chain(v.encode_wide()).chain([0]));
    }
    out.push(0);
    out
}

pub struct Start<'a> {
    pub tool: &'a Path,
    pub args: &'a [OsString],
    pub env: &'a [(OsString, OsString)],
    pub input: Input<'a>,
    /// Where its answer goes. Without a file, a pipe.
    pub output: Option<&'a File>,
    pub trust: Trust,
}
pub enum Input<'a> {
    File(&'a File),
    Pipe,
}
pub struct Started {
    process: OwnedHandle,
    _job: super::tools::win::Job,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

fn pipe() -> io::Result<(File, File)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    unsafe {
        ok(CreatePipe(&mut r, &mut w, null(), 1 << 16))?;
        Ok((File::from_raw_handle(r), File::from_raw_handle(w)))
    }
}
/// A copy that the new program receives.
fn handed(f: &File) -> io::Result<OwnedHandle> {
    unsafe {
        let (me, mut h) = (GetCurrentProcess(), null_mut());
        ok(DuplicateHandle(me, f.as_raw_handle(), me, &mut h, 0, 1, DUPLICATE_SAME_ACCESS))?;
        Ok(OwnedHandle::from_raw_handle(h))
    }
}

struct Attributes(Vec<usize>);
impl Attributes {
    fn new(n: u32) -> io::Result<Self> {
        unsafe {
            let mut size = 0;
            InitializeProcThreadAttributeList(null_mut(), n, 0, &mut size);
            let mut v = vec![0usize; size.div_ceil(size_of::<usize>())];
            ok(InitializeProcThreadAttributeList(v.as_mut_ptr().cast(), n, 0, &mut size))?;
            Ok(Self(v))
        }
    }
    /// `v` has to outlive the start.
    unsafe fn set<T>(&mut self, what: u32, v: &[T]) -> io::Result<()> {
        unsafe {
            ok(UpdateProcThreadAttribute(
                self.0.as_mut_ptr().cast(),
                0,
                what as usize,
                v.as_ptr().cast(),
                size_of_val(v),
                null_mut(),
                null(),
            ))
        }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

// Protections Windows can switch on for one program. Its headers name them; windows-sys doesn't.
const DEP: u64 = 0x01;
const SEHOP: u64 = 0x04;
const RANDOM_PLACES: u64 = 1 << 16 | 1 << 20; // bottom-up, high entropy
const DAMAGED_MEMORY_ENDS_IT: u64 = 1 << 12;
const STRICT_HANDLES: u64 = 1 << 24;
const NO_EXTENSIONS: u64 = 1 << 32;
const NO_ODD_FONTS: u64 = 1 << 48;
const NO_LIBRARIES_FROM_THE_NETWORK: u64 = 1 << 52;
const NO_LOW_LIBRARIES: u64 = 1 << 56;
const NO_CHILDREN: u32 = 1;

/// Starts it inside the box, with its limits in place before its first instruction. There is no way around the box:
/// if Windows can't set it up, the program doesn't run.
pub fn start(s: Start) -> io::Result<Started> {
    // Held from the first handle that can be inherited until the last one is closed again: these are declared later, so
    // they go first. No other program starts meanwhile, or it could receive them.
    let _one = super::tools::STARTING.lock();
    let (from, keep_in) = match s.input {
        Input::File(f) => (handed(f)?, None),
        Input::Pipe => pipe().and_then(|(r, w)| Ok((handed(&r)?, Some(w))))?,
    };
    let (to, keep_out) = match s.output {
        Some(f) => (handed(f)?, None),
        None => pipe().and_then(|(r, w)| Ok((handed(&w)?, Some(r))))?,
    };
    let (keep_err, err) = pipe().and_then(|(r, w)| Ok((r, handed(&w)?)))?;
    let mut line = vec![];
    quote(s.tool.as_os_str(), &mut line);
    for a in s.args {
        line.push(u16::from(b' '));
        quote(a, &mut line);
    }
    line.push(0);
    let (app, env) = (wide(s.tool), environment(s.env));
    // A folder it can read. Ours it couldn't, and it has no business knowing where that is.
    let home = wide(Path::new(&std::env::var_os("SystemRoot").unwrap_or_default()).join("System32"));
    unsafe {
        // No capabilities at all: no network, no libraries, no devices.
        let caps =
            [SECURITY_CAPABILITIES { AppContainerSid: sid(s.trust)?, Capabilities: null_mut(), CapabilityCount: 0, Reserved: 0 }];
        let handles = [from.as_raw_handle(), to.as_raw_handle(), err.as_raw_handle()];
        let rules = [DEP
            | SEHOP
            | RANDOM_PLACES
            | DAMAGED_MEMORY_ENDS_IT
            | STRICT_HANDLES
            | NO_EXTENSIONS
            | NO_ODD_FONTS
            | NO_LIBRARIES_FROM_THE_NETWORK
            | NO_LOW_LIBRARIES];
        let alone = [NO_CHILDREN];
        let mut l = Attributes::new(4)?;
        l.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &caps)?;
        l.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
        l.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &rules)?;
        if s.trust != Trust::Helper {
            l.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &alone)?;
        }
        let mut i: STARTUPINFOEXW = std::mem::zeroed();
        i.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        i.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        (i.StartupInfo.hStdInput, i.StartupInfo.hStdOutput, i.StartupInfo.hStdError) = (handles[0], handles[1], handles[2]);
        i.lpAttributeList = l.0.as_mut_ptr().cast();
        let mut p: PROCESS_INFORMATION = std::mem::zeroed();
        // Without a console at all, so no window flashes and no other program has to serve one.
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_UNICODE_ENVIRONMENT
            | CREATE_SUSPENDED
            | DETACHED_PROCESS
            | BELOW_NORMAL_PRIORITY_CLASS;
        ok(CreateProcessW(
            app.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            env.as_ptr().cast(),
            home.as_ptr(),
            (&raw const i).cast(),
            &mut p,
        ))?;
        let (process, _thread) = (OwnedHandle::from_raw_handle(p.hProcess), OwnedHandle::from_raw_handle(p.hThread));
        // It hasn't run yet. Without its limits it never does.
        match super::tools::win::hold(p.hProcess, s.trust, false) {
            Ok(_job) => Ok(Started { process, _job, stdin: keep_in, stdout: keep_out, stderr: Some(keep_err) }),
            Err(e) => {
                TerminateProcess(p.hProcess, 1);
                Err(e)
            }
        }
    }
}
impl Started {
    pub fn kill(&self) {
        unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
    }
    pub async fn wait(&self) -> io::Result<std::process::ExitStatus> {
        let h = self.process.try_clone()?;
        let code = tokio::task::spawn_blocking(move || unsafe {
            if WaitForSingleObject(h.as_raw_handle(), INFINITE) != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            let mut c = 0;
            ok(GetExitCodeProcess(h.as_raw_handle(), &mut c))?;
            Ok(c)
        })
        .await
        .map_err(io::Error::other)??;
        Ok(std::os::windows::process::ExitStatusExt::from_raw(code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arguments_arrive_as_they_are() {
        for (a, want) in [
            ("plain", "plain"),
            (r"C:\a\", r"C:\a\"),
            ("", r#""""#),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"\""#, r#""\\\"""#),
        ] {
            let mut o = vec![];
            quote(OsStr::new(a), &mut o);
            assert_eq!(String::from_utf16(&o).unwrap(), want);
        }
    }
}
