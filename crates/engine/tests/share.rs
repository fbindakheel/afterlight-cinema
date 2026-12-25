//! What goes out when someone shares a folder, and what never does.
mod common;
use common::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_folder_stands_for_its_films_only() {
    let d = tempfile::tempdir().unwrap();
    let a = person(d.path(), "a").await;
    let room = host(&a).await;
    let dir = d.path().join("Films");
    std::fs::create_dir_all(dir.join("Season 1")).unwrap();
    std::fs::rename(film(d.path(), "One.mkv", 5, 1, 1), dir.join("Season 1/One.mkv")).unwrap();
    let outside = film(d.path(), "Private.mkv", 6, 1, 1);
    for n in ["passwords.kdbx", "tax.pdf", "id_rsa", "notes.txt", "setup.exe", ".hidden.mkv"] {
        std::fs::write(dir.join(n), "private").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("link.mkv")).unwrap();
    let _ = &outside;
    assert_eq!(go(&a, "share.add", json!({"room": room, "paths": [dir]})).await["count"], 1);
    assert_eq!(shared(&a, &room).await.name, "One.mkv");
    // Where the sign-ins are, by any way that leads there.
    for p in [d.path().join("a/data"), d.path().join("a/data/local.db"), d.path().join("a"), dir.join("../a/data/local.db")] {
        let e = a.dispatch("share.add", json!({"room": room, "paths": [p]})).await.unwrap_err().to_string();
        assert!(e.contains("own folder"), "{e}");
    }
    assert!(a.dispatch("share.add", json!({"room": room, "paths": ["Films"]})).await.is_err());
    // Something chosen by itself is that person's decision, whatever it is.
    assert_eq!(go(&a, "share.add", json!({"room": room, "paths": [dir.join("notes.txt")]})).await["count"], 1);
    // Explorer is asked to show only what Afterlight knows.
    assert!(a.may_show(&dir.join("Season 1/One.mkv")) && a.may_show(&d.path().join("a/downloads")));
    assert!(!a.may_show(&outside) && !a.may_show(Path::new(r"\\\\elsewhere\\share\\x")) && !a.may_show(Path::new("/etc")));
    a.shutdown().await;
}
