//! Measures automatic subtitle timing on long audio made of real recorded sentences, with music and
//! noise under them, through the same FFmpeg and voice detector the app uses.
//! Needs AFTERLIGHT_TEST_SPEECH=<wav, 16 kHz mono, a minute or more of speech>. Skipped without it.
use afterlight_engine::{
    subs::{Cue, retime},
    timing::{self, SURE},
};
use std::{
    io::Write,
    process::{Command, Stdio},
    time::Instant,
};

struct Rng(u64);
impl Rng {
    fn f(&mut self, a: f64, b: f64) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        a + (self.0 >> 33) as f64 / (1u64 << 31) as f64 * (b - a)
    }
}
/// Sentences cut from the recording at its pauses.
fn sentences(pcm: &[i16]) -> Vec<Vec<i16>> {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    let on = timing::listen(&bytes[..], |_| true).unwrap().unwrap();
    let (mut out, mut s, mut quiet) = (vec![], None, 0);
    for (i, x) in on.iter().enumerate() {
        if *x == 1 {
            s.get_or_insert(i);
            quiet = 0;
        } else {
            quiet += 1;
            if let Some(a) = s
                && quiet > 18
            {
                let e = i - 18;
                if e - a > 50 {
                    for c in (a..e).step_by(420) {
                        let z = (c + 420).min(e);
                        if z - c > 50 {
                            out.push(pcm[c * 160..z * 160].to_vec());
                        }
                    }
                }
                s = None;
            }
        }
    }
    out
}
fn film(voice: &[Vec<i16>], seed: u64, minutes: f64, noise: f64) -> (Vec<i16>, Vec<Cue>) {
    let mut r = Rng(seed);
    let len = (minutes * 60.0 * 16000.0) as usize;
    let (mut a, mut cues, mut t) = (vec![0f64; len], vec![], 20.0);
    while t < minutes * 60.0 - 12.0 {
        // Scenes: runs of talk, then stretches without any.
        for _ in 0..r.f(4.0, 25.0) as usize {
            let v = &voice[r.f(0.0, voice.len() as f64 - 0.01) as usize];
            let d = v.len() as f64 / 16000.0;
            if t + d > minutes * 60.0 - 10.0 {
                break;
            }
            let (i, g) = ((t * 16000.0) as usize, r.f(0.5, 1.0));
            for (k, s) in v.iter().enumerate() {
                a[i + k] += f64::from(*s) * g;
            }
            // People who write subtitles aren't exact: a line starts a little early and stays a little long.
            cues.push(Cue::new(t - r.f(0.0, 0.12), t + d + r.f(0.0, 0.5), "x"));
            t += d + r.f(0.25, 3.0);
        }
        t += r.f(4.0, 40.0);
    }
    let (mut lp, mut f) = (0.0, 220.0);
    for (i, s) in a.iter_mut().enumerate() {
        if i % 8000 == 0 {
            f = [196.0, 220.0, 262.0, 294.0, 330.0][r.f(0.0, 4.99) as usize];
        }
        let x = i as f64 / 16000.0;
        lp += (r.f(-1.0, 1.0) - lp) * 0.2;
        let music = if (x / 45.0) as usize % 3 == 1 {
            (x * f * std::f64::consts::TAU).sin() + 0.5 * (x * f * 1.5 * std::f64::consts::TAU).sin()
        } else {
            0.0
        };
        *s += noise * (lp * 2500.0 + music * 1300.0);
    }
    (a.into_iter().map(|s| s.clamp(-32000.0, 32000.0) as i16).collect(), cues)
}
/// Error of each line's start after matching: median, 95th percentile.
fn errors(truth: &[Cue], given: &[Cue], p: &[timing::Piece]) -> (f64, f64) {
    let mut e: Vec<f64> = truth.iter().zip(given).map(|(t, g)| (timing::place(p, g.start) - t.start).abs()).collect();
    e.sort_by(f64::total_cmp);
    (e[e.len() / 2], e[e.len() * 95 / 100])
}

#[test]
fn lines_up_with_recorded_speech() {
    let Ok(wav) = std::env::var("AFTERLIGHT_TEST_SPEECH") else {
        eprintln!("skipped: no recording");
        return;
    };
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-i", &wav, "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let pcm: Vec<i16> = o.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    let voice = sentences(&pcm);
    assert!(voice.len() >= 8, "{} sentences", voice.len());
    let d = tempfile::tempdir().unwrap();
    let mut worst = 0.0f64;
    let mut wrong: Vec<u32> = vec![];
    let mut bad: Vec<String> = vec![];
    for (name, seed, minutes, noise) in [("quiet drama, 45 min", 11, 45.0, 0.4), ("music and noise, 100 min", 23, 100.0, 1.0)] {
        let (a, truth) = film(&voice, seed, minutes, noise);
        let f = d.path().join("film.mkv");
        let mut c = Command::new("ffmpeg")
            .args([
                "-v", "error", "-y", "-f", "s16le", "-ar", "16000", "-ac", "1", "-i", "-", "-c:a", "aac", "-b:a", "96k", "-ar",
                "48000",
            ])
            .arg(&f)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(&a.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        assert!(c.wait().unwrap().success());
        let t = Instant::now();
        let mut c = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&f)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let on = timing::listen(c.stdout.take().unwrap(), |_| true).unwrap().unwrap();
        c.wait().unwrap();
        println!(
            "SYNC {name}: {} lines, listened in {:.1} s, speech {:.0}%",
            truth.len(),
            t.elapsed().as_secs_f64(),
            on.iter().map(|x| f64::from(*x)).sum::<f64>() / on.len() as f64 * 100.0
        );
        let moved = |o: f64, s: f64| {
            let mut c = truth.clone();
            retime(&mut c, o, s);
            c
        };
        let jump = |at: f64, by: f64| {
            truth
                .iter()
                .map(|c| {
                    let k = if c.start > at { by } else { 0.0 };
                    Cue::new(c.start + k, c.end + k, "x")
                })
                .collect::<Vec<_>>()
        };
        let mid = minutes * 30.0;
        for (what, given) in [
            ("already right", truth.clone()),
            ("5 s late", moved(5.0, 1.0)),
            ("10 s early", moved(-10.0, 1.0)),
            ("61.3 s late", moved(61.3, 1.0)),
            ("25 fps file on a 23.976 film", moved(0.0, 24000.0 / 1001.0 / 25.0)),
            ("23.976 fps file on a 25 fps film, 3 s off", moved(3.0, 25.0 * 1001.0 / 24000.0)),
            ("drifts 4 s over the film", moved(0.0, 1.0 + 4.0 / (minutes * 60.0))),
            ("20 s recap missing at the start", jump(120.0, -20.0)),
            ("8 s longer from the middle, 2 s late", {
                let mut c = jump(mid, 8.0);
                retime(&mut c, 2.0, 1.0);
                c
            }),
        ] {
            let t = Instant::now();
            let m = timing::find(&given, &on).unwrap();
            let (med, p95) = errors(&truth, &given, &m.pieces);
            println!(
                "SYNC   {what}: median {:.0} ms, 95% within {:.0} ms, confidence {}, {} piece(s), {:.2} s",
                med * 1000.0,
                p95 * 1000.0,
                m.confidence,
                m.pieces.len(),
                t.elapsed().as_secs_f64()
            );
            if m.confidence < SURE || med >= 0.15 || p95 >= 0.35 {
                bad.push(format!("{name}: {what}: confidence {}, {med:.3} {p95:.3}", m.confidence));
            }
            worst = worst.max(p95);
        }
        // Subtitles of a different film must not be passed off as a match.
        for s in 100..108 {
            let (_, other) = film(&voice, s, minutes, 0.0);
            wrong.push(timing::find(&other, &on).map_or(0, |m| m.confidence));
        }
    }
    println!("SYNC wrong films score {wrong:?}; a match needs {SURE}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(wrong.iter().all(|c| *c < SURE), "{wrong:?}");
    println!("SYNC worst 95th percentile {:.0} ms", worst * 1000.0);
}
