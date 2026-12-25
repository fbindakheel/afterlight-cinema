//! Inspection: FFprobe metadata, content hashing, thumbnails and file-name parsing.
use crate::Engine;
use crate::tools::{self, Trust};
use afterlight_protocol::*;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};

/// Looking at a file takes a moment, on a slow disk a few. One that takes longer was made to.
const SOON: std::time::Duration = std::time::Duration::from_secs(60);

/// A list that only points to other files can call itself a film. FFmpeg would open those files, so a shared "film"
/// could show, transcribe or pass on something else that lies in the same folder.
pub fn own_content(p: &Path) -> Result<()> {
    use std::io::Read;
    let mut b = Vec::with_capacity(4096);
    std::fs::File::open(p)?.take(4096).read_to_end(&mut b)?;
    let t = String::from_utf8_lossy(&b).to_lowercase();
    let t = t.trim_start_matches(['\u{feff}', ' ', '\r', '\n', '\t']);
    let list = ["ffconcat", "#extm3u", "# mpv edl", "[playlist]", "v=0"].iter().any(|x| t.starts_with(x));
    if list || (t.starts_with('<') && ["<mpd", "<smil", "<asx", "<compositionplaylist"].iter().any(|x| t.contains(x))) {
        bail!("This isn't a film. It only points to other files.");
    }
    Ok(())
}

/// Hashes the whole file and each chunk in one pass. Returns (file hash, concatenated chunk hashes).
pub fn hash_file(p: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<(String, Vec<u8>)> {
    let mut f =
        std::fs::File::open(p).with_context(|| format!("Can't open {}. Another program may be using it.", p.display()))?;
    let size = f.metadata()?.len();
    if size == 0 {
        bail!("That file is empty.");
    }
    let (mut whole, mut man, mut buf, mut done) = (blake3::Hasher::new(), vec![], vec![0u8; CHUNK as usize], 0u64);
    while done < size {
        if cancel.load(SeqCst) {
            bail!("Cancelled.");
        }
        let n = (size - done).min(CHUNK) as usize;
        f.read_exact(&mut buf[..n]).context("The file changed while it was being read.")?;
        let mut h = blake3::Hasher::new();
        h.update_rayon(&buf[..n]);
        man.extend_from_slice(h.finalize().as_bytes());
        whole.update_rayon(&buf[..n]);
        done += n as u64;
        progress(done as f64 / size as f64);
    }
    Ok((whole.finalize().to_hex().to_string(), man))
}

fn lang(s: &str) -> String {
    let s = s.to_lowercase();
    let two = match s.as_str() {
        "ara" | "arabic" => "ar",
        "eng" | "english" => "en",
        "jpn" | "jp" => "ja",
        "kor" => "ko",
        "chi" | "zho" | "cmn" => "zh",
        "fre" | "fra" => "fr",
        "spa" => "es",
        "ger" | "deu" => "de",
        "ita" => "it",
        "por" => "pt",
        "rus" => "ru",
        "tur" => "tr",
        "hin" => "hi",
        "und" | "" => "",
        x => x,
    };
    two.into()
}
pub fn normalize_lang(s: &str) -> String {
    lang(s.split(['-', '_']).next().unwrap_or(""))
}

pub async fn probe(ffprobe: &Path, p: &Path) -> Result<MediaInfo> {
    own_content(p)?;
    let mut c = tools::film(ffprobe, p)?;
    c.args(["-v", "error", "-of", "json", "-show_format", "-show_streams", "-show_chapters"]).input();
    let o = match c.run(Trust::Reader, SOON).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("FFprobe is missing from the installation."),
        r => r.context("This file couldn't be read as media.")?,
    };
    if !o.status.success() {
        bail!("This file couldn't be read as media.");
    }
    let v: Value = serde_json::from_slice(&o.stdout)?;
    let mut m = MediaInfo {
        duration: v["format"]["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0),
        chapters: v["chapters"].as_array().map_or(0, |c| c.len()) as u32,
        ..Default::default()
    };
    for s in v["streams"].as_array().into_iter().flatten() {
        let (g, d) = (|k: &str| s[k].as_str().unwrap_or("").to_string(), &s["disposition"]);
        let on = |k: &str| d[k].as_i64() == Some(1);
        let title = s["tags"]["title"].as_str().unwrap_or("").to_string();
        let low = title.to_lowercase();
        let t = TrackInfo {
            index: s["index"].as_u64().unwrap_or(0) as u32,
            lang: normalize_lang(s["tags"]["language"].as_str().unwrap_or("")),
            codec: g("codec_name"),
            default: on("default"),
            forced: on("forced") || low.contains("forced"),
            sdh: on("hearing_impaired") || low.contains("sdh") || low.contains("hearing"),
            signs: low.contains("sign") || low.contains("songs"),
            channels: s["channels"].as_u64().unwrap_or(0) as u32,
            title,
        };
        match s["codec_type"].as_str() {
            Some("video") if !on("attached_pic") && m.width == 0 => {
                m.width = s["width"].as_u64().unwrap_or(0) as u32;
                m.height = s["height"].as_u64().unwrap_or(0) as u32;
                m.vcodec = t.codec;
                let dovi = s["side_data_list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|x| x["side_data_type"].as_str().is_some_and(|x| x.contains("DOVI")));
                m.hdr = match s["color_transfer"].as_str() {
                    _ if dovi => Some("Dolby Vision".into()),
                    Some("smpte2084") => Some("HDR10".into()),
                    Some("arib-std-b67") => Some("HLG".into()),
                    _ => None,
                };
            }
            Some("audio") => {
                if m.acodec.is_empty() {
                    m.acodec = t.codec.clone();
                }
                m.audio.push(t)
            }
            Some("subtitle") => m.text.push(t),
            _ => {}
        }
    }
    Ok(m)
}

/// When a file's first moment is, which players and FFmpeg count as zero. Never below that.
pub async fn starts_at(ffprobe: &Path, p: &Path) -> f64 {
    let Ok(mut c) = tools::film(ffprobe, p) else { return 0.0 };
    c.args(["-v", "error", "-of", "csv=p=0", "-show_entries", "format=start_time"]).input();
    let o = c.run(Trust::Reader, SOON).await;
    o.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).map_or(0.0, |s: f64| s.max(0.0))
}

/// By its name, before anyone looks inside. For choosing what a whole folder stands for.
pub fn is_media(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    const ALL: &str = " mkv mk3d webm mp4 m4v mov qt avi divx ts m2ts mts mpg mpeg vob m2v wmv asf flv f4v ogv ogm rm rmvb 3gp 3g2 mxf nut dv wtv y4m \
        mp3 flac m4a m4b aac ac3 eac3 dts opus ogg oga wav wma aiff aif ape wv mka tta tak alac amr dsf mpc \
        jpg jpeg png gif webp bmp avif ";
    !e.is_empty() && ALL.contains(&format!(" {e} "))
}
/// Tells Windows that this file came from someone else, as a browser does, so it warns before one that is a program
/// is opened. Does nothing where the disk can't keep such a note.
pub fn from_elsewhere(p: &Path) {
    #[cfg(windows)]
    {
        let mut n = p.as_os_str().to_os_string();
        n.push(":Zone.Identifier");
        if let Err(e) = std::fs::write(n, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::warn!("couldn't note where a download came from: {}", e.kind());
        }
    }
    #[cfg(not(windows))]
    let _ = p;
}

pub fn kind(p: &Path, i: &Option<MediaInfo>) -> &'static str {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match e.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "avif" => "image",
        "srt" | "ass" | "ssa" | "vtt" | "sub" | "txt" | "pdf" | "zip" | "rar" | "7z" | "exe" | "msi" | "docx" | "bat" | "cmd"
        | "ps1" | "lnk" => "file",
        _ => match i {
            Some(i) if i.width > 0 && i.duration > 0.0 => "video",
            Some(i) if !i.audio.is_empty() => "audio",
            _ => "file",
        },
    }
}

/// Picks a representative, non-black frame about a fifth of the way in.
pub async fn thumbnail(ffmpeg: &Path, p: &Path, dur: f64, image: bool, width: u32) -> Option<Vec<u8>> {
    own_content(p).ok()?;
    let scale = format!("scale='min({width},iw)':-2");
    let mut c = tools::film(ffmpeg, p).ok()?;
    c.args(["-v", "error", "-nostdin"]);
    if !image {
        c.args(["-ss", &format!("{:.2}", (dur * 0.2).min(600.0))]);
    }
    c.input().args([
        "-vf",
        &if image { scale } else { format!("thumbnail=24,{scale}") },
        "-frames:v",
        "1",
        "-an",
        "-q:v",
        "4",
        "-f",
        "mjpeg",
        "pipe:1",
    ]);
    let o = c.run(Trust::Reader, std::time::Duration::from_secs(40)).await.ok()?;
    (o.status.success() && o.stdout.len() > 500).then_some(o.stdout)
}

#[derive(Debug, PartialEq, Default)]
pub struct Parsed {
    pub title: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub year: Option<u32>,
}

/// Reads release-style names: `Show.Name.S02E05.1080p`, `[Group] Title - 07 [1080p]`, `Film (2019)`.
pub fn parse_name(file: &str) -> Parsed {
    let stem = file.rsplit_once('.').map_or(file, |x| x.0);
    let (mut s, mut depth) = (String::new(), 0);
    for c in stem.chars() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            '.' | '_' if depth == 0 => s.push(' '),
            c if depth <= 0 => s.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut p = Parsed::default();
    let mut end = words.len();
    let num = |x: &str| x.parse::<u32>().ok();
    for (i, w) in words.iter().enumerate() {
        let l = w.trim_matches(['(', ')', '-']).to_lowercase();
        if let Some((a, b)) = l.strip_prefix('s').and_then(|r| r.split_once('e'))
            && let (Some(a), Some(b)) = (num(a), num(b.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("")))
        {
            p.season = Some(a);
            p.episode = Some(b);
            end = end.min(i);
            break;
        }
        if let Some((a, b)) = l.split_once('x')
            && a.len() <= 2
            && b.len() <= 3
            && let (Some(a), Some(b)) = (num(a), num(b))
        {
            p.season = Some(a);
            p.episode = Some(b);
            end = end.min(i);
            break;
        }
        if i > 0 && l.len() == 4 && num(&l).is_some_and(|y| (1900..2100).contains(&y)) {
            p.year = num(&l);
            end = end.min(i);
            continue;
        }
        if i > 0 && words[i - 1] == "-" {
            let d = l.split_once('v').map_or(l.as_str(), |x| x.0);
            if let Some(n) = num(d).or_else(|| num(&l)).filter(|n| *n < 2000) {
                p.episode = Some(n);
                end = end.min(i - 1);
                break;
            }
        }
        if [
            "2160p", "1080p", "720p", "480p", "1440p", "4k", "bluray", "web-dl", "webrip", "web", "hdtv", "x264", "x265", "hevc",
            "remux", "bdrip", "hdr",
        ]
        .contains(&l.as_str())
        {
            end = end.min(i);
        }
    }
    p.title = words[..end].join(" ").trim_matches([' ', '-', '(']).to_string();
    if p.title.is_empty() {
        p.title = stem.to_string();
    }
    p
}

impl Engine {
    pub fn tool(&self, name: &str) -> std::path::PathBuf {
        let f = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        let p = self.dirs.resources.join(&f);
        if p.exists() { p } else { f.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn downloads_are_marked() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("film.mkv");
        std::fs::write(&p, "x").unwrap();
        from_elsewhere(&p);
        let mark = std::fs::read_to_string(d.path().join("film.mkv:Zone.Identifier")).unwrap();
        assert!(mark.contains("ZoneId=3"));
        assert_eq!(std::fs::read(&p).unwrap(), b"x");
    }
    #[test]
    fn a_list_is_not_a_film() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("film.mkv");
        for list in [
            "ffconcat version 1.0\nfile secret.mp4\n",
            "\u{feff}\n#EXTM3U\nhttp://x/",
            "# mpv EDL v0\nsecret.mp4",
            "<?xml version=\"1.0\"?><MPD>",
            "v=0\no=-",
        ] {
            std::fs::write(&p, list).unwrap();
            assert!(own_content(&p).is_err(), "{list}");
        }
        for film in [&b"\x1a\x45\xdf\xa3matroska"[..], b"\0\0\0\x20ftypisom", b"RIFF1234AVI LIST", b"<html>notes</html>"] {
            std::fs::write(&p, film).unwrap();
            assert!(own_content(&p).is_ok());
        }
    }
    #[test]
    fn names() {
        let t = |s: &str| {
            let p = parse_name(s);
            (p.title, p.season, p.episode, p.year)
        };
        assert_eq!(t("Show.Name.S02E05.1080p.WEB-DL.x264.mkv"), ("Show Name".into(), Some(2), Some(5), None));
        assert_eq!(t("[Group] Some Title - 07 [1080p][ABCD1234].mkv"), ("Some Title".into(), None, Some(7), None));
        assert_eq!(t("[Group] Some Title - 07v2 [1080p].mkv"), ("Some Title".into(), None, Some(7), None));
        assert_eq!(t("A Film (2019) 2160p HDR.mkv"), ("A Film".into(), None, None, Some(2019)));
        assert_eq!(t("Series 3x11.avi"), ("Series".into(), Some(3), Some(11), None));
        assert_eq!(t("holiday.mp4"), ("holiday".into(), None, None, None));
        assert_eq!(t("فيلم العيد.mp4"), ("فيلم العيد".into(), None, None, None));
        assert_eq!(t("2012 (2009).mkv"), ("2012".into(), None, None, Some(2009)));
    }
    #[test]
    fn hashing_matches_blake3() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        let data: Vec<u8> = (0..(CHUNK as usize * 2 + 12345)).map(|i| (i * 31 % 251) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        let (h, m) = hash_file(&p, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(h, blake3::hash(&data).to_hex().to_string());
        assert_eq!(m.len(), 96);
        assert_eq!(&m[64..], blake3::hash(&data[CHUNK as usize * 2..]).as_bytes());
        assert!(hash_file(&p, &AtomicBool::new(true), |_| {}).is_err());
    }
}
