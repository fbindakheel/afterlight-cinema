//! What a program that reads films can do in its box on Windows, if a film takes it over: see the film, and nothing else.
//! The programs that play the attacker here are Windows' own.
#![cfg(windows)]
use afterlight_engine::{
    container::{Input, Start, start},
    tools::{self, Trust},
};
use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    net::TcpListener,
    path::{Path, PathBuf},
    time::Duration,
};

/// Starts it in the box and waits for its end.
async fn inside(tool: &Path, args: &[&str], from: Input<'_>) -> (bool, String, String) {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut k = start(Start { tool, args: &args, env: &[], input: from, output: None, trust: Trust::Reader }).expect("the box");
    drop(k.stdin.take());
    let (mut o, mut e) = (k.stdout.take().unwrap(), k.stderr.take().unwrap());
    let read = |mut f: File| {
        std::thread::spawn(move || {
            let mut v = vec![];
            let _ = f.read_to_end(&mut v);
            String::from_utf8_lossy(&v).to_string()
        })
    };
    let (o, e) = (
        read(std::mem::replace(&mut o, File::open("NUL").unwrap())),
        read(std::mem::replace(&mut e, File::open("NUL").unwrap())),
    );
    let s = tokio::time::timeout(Duration::from_secs(30), k.wait()).await.expect("it ended").unwrap();
    (s.success(), o.join().unwrap(), e.join().unwrap())
}
fn windows(name: &str) -> PathBuf {
    tools::system32(name).unwrap_or_else(|| panic!("{name}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_in_the_box_sees_the_film_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let (secret, out) = (d.path().join("diary.txt"), d.path().join("out.txt"));
    std::fs::write(&secret, "a secret of mine").unwrap();
    let (cmd, curl, more) = (windows("cmd.exe"), windows("curl.exe"), windows("more.com"));

    // It works at all, and gets the one file it was handed.
    let (ok, said, _) = inside(&cmd, &["/C", "echo hello"], Input::Pipe).await;
    assert!(ok && said.starts_with("hello"), "{said}");
    let f = File::open(&secret).unwrap();
    let (_, said, why) = inside(&more, &[], Input::File(&f)).await;
    assert!(said.contains("a secret of mine"), "{said} {why}");

    // By its path the same file doesn't exist for it, nor does this person's folder.
    let url = format!("file:///{}", secret.display().to_string().replace('\\', "/"));
    let (ok, said, _) = inside(&curl, &["-s", &url], Input::Pipe).await;
    assert!(!ok && !said.contains("secret"), "read a file: {said}");
    let home = std::env::var("USERPROFILE").unwrap();
    let (_, said, _) = inside(&cmd, &["/C", &format!("dir /b {home}")], Input::Pipe).await;
    assert!(said.trim().is_empty(), "listed a folder: {said}");
    // It writes nothing.
    inside(&cmd, &["/C", &format!("echo x>{}", out.display())], Input::Pipe).await;
    assert!(!out.exists(), "wrote a file");
    // It starts nothing.
    let (_, said, _) = inside(&cmd, &["/C", "whoami.exe"], Input::Pipe).await;
    assert!(said.trim().is_empty(), "started another program: {said}");

    // It reaches nobody: not this PC's own services, such as Ollama, and no other computer.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let here = format!("http://{}/", l.local_addr().unwrap());
    let (ok, ..) = inside(&curl, &["-s", "-m", "4", &here], Input::Pipe).await;
    assert!(!ok && l.accept().is_err(), "reached a service on this PC");
    let (ok, _, why) = inside(&curl, &["-sS", "-m", "4", "http://1.1.1.1/"], Input::Pipe).await;
    assert!(!ok, "reached the internet: {why}");
    // Outside the box the same questions are answered, so the tests above mean something.
    let o = std::process::Command::new(&curl).args(["-s", &url]).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("a secret of mine"));
}

/// What the graphics card does from inside. Says so instead of failing where there is none, as on build machines.
#[tokio::test(flavor = "multi_thread")]
async fn the_graphics_card_from_inside() {
    let tool = Path::new(&std::env::var("AFTERLIGHT_FFMPEG").unwrap_or_default()).to_path_buf();
    if !tool.is_file() {
        println!("BENCH set AFTERLIGHT_FFMPEG to the full path of ffmpeg.exe to try this");
        return;
    }
    for k in ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf", "libopenh264"] {
        let mut c = tools::no_film(&tool).unwrap();
        c.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60:d=5", "-pix_fmt", "yuv420p"]);
        c.args(["-c:v", k, "-b:v", "6M", "-f", "null", "-"]);
        let t = std::time::Instant::now();
        let o = c.run(Trust::Maker, Duration::from_secs(60)).await.unwrap();
        let why = String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("").to_string();
        println!(
            "BENCH {k} in the box: {} in {:.2} s {why}",
            if o.status.success() { "works" } else { "no" },
            t.elapsed().as_secs_f64()
        );
        let t = std::time::Instant::now();
        let o = std::process::Command::new(&tool)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60:d=5", "-pix_fmt", "yuv420p"])
            .args(["-c:v", k, "-b:v", "6M", "-f", "null", "-"])
            .output()
            .unwrap();
        println!("BENCH {k} outside: {} in {:.2} s", if o.status.success() { "works" } else { "no" }, t.elapsed().as_secs_f64());
    }
}
