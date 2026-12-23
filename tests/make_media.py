"""Draws original scenes and encodes short synthetic films for tests and screenshots."""
import math, os, random, subprocess, sys
from PIL import Image, ImageDraw, ImageFilter
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
def scene(seed, sky, hill, sun, W=1280, H=720):
    r = random.Random(seed); im = Image.new("RGB", (W, H)); d = ImageDraw.Draw(im)
    for y in range(H):
        t = min(1, y / (H * .72)); d.line([(0, y), (W, y)], fill=tuple(int(a + (b - a) * t ** 1.4) for a, b in zip(*sky)))
    for _ in range(170): x, y = r.random() * W, r.random() ** 1.7 * H * .5; c = r.randint(90, 230); d.ellipse([x, y, x + 1.6, y + 1.6], fill=(c, c, c))
    x, y, s = sun[0] * W, sun[1] * H, sun[2]; g = Image.new("RGB", (W, H)); ImageDraw.Draw(g).ellipse([x - s, y - s, x + s, y + s], fill=sun[3])
    from PIL import ImageChops
    im = ImageChops.screen(im, g.filter(ImageFilter.GaussianBlur(70))); im = ImageChops.screen(im, g.filter(ImageFilter.GaussianBlur(3))); d = ImageDraw.Draw(im)
    for k in range(5):
        base, amp, ph = H * (.55 + k * .09), 74 - k * 9, [r.random() * 7 for _ in range(4)]; t = k / 4
        pts = [(px, base + amp * sum(math.sin(px / W * (2.2 + 2.7 * j) * (1 + k * .3) + ph[j]) / (j + 1.3) for j in range(4)) * .6) for px in range(0, W + 8, 8)]
        d.polygon(pts + [(W, H), (0, H)], fill=tuple(int(a + (b - a) * t) for a, b in zip(*hill)))
    return im.filter(ImageFilter.GaussianBlur(.6))
S = {
 "The.Salt.Road.2021.1080p.mkv": (3, ((14, 12, 44), (232, 128, 92)), ((112, 62, 88), (12, 8, 20)), (.68, .47, 46, (255, 214, 160)), 420),
 "[Kitsune] Paper Lanterns - 01 [1080p].mkv": (8, ((6, 14, 34), (58, 92, 138)), ((36, 60, 92), (4, 8, 18)), (.24, .26, 34, (222, 232, 255)), 300),
 "[Kitsune] Paper Lanterns - 02 [1080p].mkv": (21, ((22, 8, 40), (168, 74, 120)), ((86, 38, 82), (10, 4, 16)), (.5, .5, 60, (255, 170, 190)), 300),
 "[Kitsune] Paper Lanterns - 03 [1080p].mkv": (34, ((4, 26, 34), (92, 164, 150)), ((34, 88, 90), (3, 14, 18)), (.8, .3, 28, (230, 255, 240)), 300),
 "Low.Tide.2019.720p.mp4": (55, ((30, 32, 48), (196, 176, 160)), ((96, 96, 110), (14, 14, 20)), (.4, .4, 70, (255, 240, 220)), 360),
}
EN = ["We leave before the sun does.", "You said that yesterday, and we are still here.", "Because it is beautiful, that is why.", "John, what do you think this road is made of?", "Salt, and people who did not turn back.", "Then keep walking. I will be right behind you."]
AR = ["سنرحل قبل أن ترحل الشمس.", "قلتَ هذا أمس، وما زلنا هنا.", "لأنه جميل، لهذا السبب.", "John، من أي شيء صُنع هذا الطريق برأيك؟", "من الملح، ومن أناس لم يعودوا أدراجهم.", "إذن واصل السير، سأكون خلفك تمامًا."]
def srt(lines, dur, p):
    f = lambda t: f"00:{t // 60:02}:{t % 60:02}"
    open(p, "w", encoding="utf-8").write("".join(f"{i + 1}\n{f(1 + i * 4)},000 --> {f(1 + i * 4)[:-2]}{(1 + i * 4) % 60 + 3 if (1 + i * 4) % 60 < 57 else 59:02},400\n{lines[i % len(lines)]}\n\n" for i in range((dur - 5) // 4)))
for n, (seed, sky, hill, sun, dur) in S.items():
    scene(seed, sky, hill, sun).save(f"{out}/s.png"); srt(EN, dur, f"{out}/en.srt"); srt(AR, dur, f"{out}/ar.srt")
    full = "Salt" in n; subs = n.endswith("mkv")
    a = ["ffmpeg", "-v", "error", "-y", "-loop", "1", "-r", "24", "-i", f"{out}/s.png", "-f", "lavfi", "-i", "sine=f=110,volume=0.2", "-f", "lavfi", "-i", "sine=f=165,volume=0.2"]
    if subs: a += ["-i", f"{out}/en.srt"]
    if full: a += ["-i", f"{out}/ar.srt"]
    a += ["-map", "0:v", "-map", "1:a", "-map", "2:a"] + (["-map", "3:s"] if subs else []) + (["-map", "4:s"] if full else [])
    a += ["-t", str(dur), "-c:v", "libx264", "-preset", "ultrafast", "-tune", "stillimage", "-g", "48", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-metadata:s:a:0", "language=jpn", "-metadata:s:a:1", "language=eng"]
    if subs: a += ["-c:s", "srt", "-metadata:s:s:0", "language=eng"]
    if full: a += ["-metadata:s:s:1", "language=ara"]
    subprocess.run(a + [f"{out}/{n}"], check=True)
for f in ("s.png", "en.srt", "ar.srt"): os.remove(f"{out}/{f}")
