"""Builds a film whose dialogue is real or synthetic speech placed at known times, and subtitle files
for it that are right, late, early, drifting, in Arabic with an old encoding, or for another film.
Usage: make_speech_film.py <speech.wav> <out dir> [minutes]"""
import array, math, os, random, subprocess, sys
src, out, minutes = sys.argv[1], sys.argv[2], float(sys.argv[3]) if len(sys.argv) > 3 else 8
os.makedirs(out, exist_ok=True); R = 16000
pcm = array.array("h", subprocess.run(["ffmpeg", "-v", "error", "-i", src, "-ac", "1", "-ar", str(R), "-f", "s16le", "-"], capture_output=True, check=True).stdout)
# Cut the recording where it falls quiet.
win = R // 50; level = [sum(abs(x) for x in pcm[i:i + win]) / win for i in range(0, len(pcm) - win, win)]; quiet = sorted(level)[int(len(level) * 0.35)] * 1.4
bits, a, still = [], None, 0
for i, v in enumerate(level):
    if v > quiet: a = i if a is None else a; still = 0
    else:
        still += 1
        if a is not None and still > 8:
            if i - 8 - a > 25: bits += [(s * win, min(s + 200, i - 8) * win) for s in range(a, i - 8, 200) if min(s + 200, i - 8) - s > 25]
            a = None
assert len(bits) > 6, "not enough sentences"
def lay(seed):
    r = random.Random(seed); t, l = 6.0, []
    while t < minutes * 60 - 12:
        for _ in range(r.randint(4, 14)):
            s, e = r.choice(bits); d = (e - s) / R
            if t + d > minutes * 60 - 6: break
            l.append((t, t + d, s, e)); t += d + r.uniform(0.25, 2.2)
        t += r.uniform(3, 14)
    return l
true = lay(5); mix = array.array("h", bytes(int(minutes * 60 * R) * 2)); r = random.Random(1)
for t, _, s, e in true:
    o = int(t * R)
    for k in range(e - s): mix[o + k] = pcm[s + k]
for i in range(len(mix)):
    m = 500 * math.sin(i / R * 2 * math.pi * 220) if (i // (R * 40)) % 3 == 1 else 0; mix[i] = max(-32000, min(32000, int(mix[i] * 0.8 + m + r.uniform(-90, 90))))
f = os.path.join(out, "Harbor.Light.2019.720p.mkv"); f2 = os.path.join(out, "Other.Shore.2018.720p.mkv")
subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", str(R), "-ac", "1", "-i", "-", "-f", "lavfi", "-i", "color=c=0x3a2a4a:s=1280x720:r=24,drawbox=x=0:y=500:w=1280:h=220:color=0x1c1428:t=fill", "-shortest", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "32", "-c:a", "aac", "-b:a", "96k", "-ar", "48000", f], input=mix.tobytes(), check=True)
st = lambda t: "%02d:%02d:%02d,%03d" % (t // 3600, t // 60 % 60, t % 60, round(t % 1 * 1000) % 1000)
en = ["Where were you last night?", "<i>I waited</i> at the harbor.", "The lamp went out.\nNobody lit it again.", "Then we leave at dawn.", "You always say that.", "This time I mean it."]; ar = ["أين كنت الليلة الماضية؟", "انتظرتك في الميناء.", "انطفأ المصباح.\nولم يشعله أحد.", "إذن نرحل عند الفجر.", "أنت تقول هذا دائمًا.", "هذه المرة أعنيها."]
def srt(name, lines, words, off=0.0, scale=1.0, enc="utf-8", after=None):
    b, n = "", 0
    for i, (s, e, *_ ) in enumerate(lines):
        k = off + (after[1] if after and s > after[0] else 0); s2, e2 = s * scale + k, (e + 0.3) * scale + k
        if e2 <= 0: continue
        n += 1; b += f"{n}\r\n{st(max(0, s2))} --> {st(e2)}\r\n{words[i % 6].replace(chr(10), chr(13) + chr(10))} {'' if i % 7 else i}\r\n\r\n"
    open(os.path.join(out, name), "wb").write(b.encode(enc))
srt("right.en.srt", true, en); srt("late5.ar.srt", true, ar, 5, enc="cp1256"); srt("early10.en.srt", true, en, -10); srt("drift.en.srt", true, en, 1, 1.02); srt("pal.en.srt", true, en, 0, 23.976 / 25); srt("recap.en.srt", true, en, -9, after=(minutes * 30, 16)); srt("another-film.en.srt", lay(99), en)
srt("french.srt", true, ["Où étais-tu hier soir ?", "Je t'ai attendu au port.", "La lampe s'est éteinte.", "Alors nous partons à l'aube.", "Tu dis toujours ça, et tu ne pars pas.", "Cette fois, je suis sérieux."], enc="cp1252")
open(os.path.join(out, "broken.srt"), "w").write("this is not a subtitle file\n"); open(os.path.join(out, "hostile.srt"), "w").write("1\n00:00:01,000 --> 00:00:09,000\n<script>alert(1)</script><img src=x onerror=alert(2)>{\\pos(0,0)}Hello\n\n")
open(os.path.join(out, "truth.txt"), "w").write("\n".join(f"{s:.3f}" for s, *_ in true)); print(len(true), "lines")
