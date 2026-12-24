#!/usr/bin/env python3
# Stands in for the speech model: it "hears" one line every five seconds. LOG and PACE are filled in by the test.
import json, os, sys, time, wave
r = json.loads(sys.stdin.readline())
log = lambda x: open("LOG", "a").write(x + "\n")
say = lambda e, **k: print(json.dumps({"e": e, **k}), flush=True)
log(f"start {r['cmd']} {r.get('language')}")
say("stage", device="cpu")
say("ready", device="cpu")
for q in map(json.loads, sys.stdin):
    if "listen" in q:
        l = q["listen"]
        with wave.open(l["audio"]) as w:
            assert (w.getframerate(), w.getnchannels()) == (16000, 1)
            end = l["at"] + w.getnframes() / 16000
        lo, hi = [a if a == b else (a + b) / 2 + 3.25 for a, b in (l["from"], l["to"])]
        hi = min(hi, end)
        log(f"part {lo:.2f} {hi:.2f}")
        if not r.get("language"):
            say("language", language="ja", probability=0.9)
        p, t = [], lo
        while t < hi:
            p.append([t, min(t + 40, hi)])
            t += 40
        say("part", **{"from": lo, "to": hi, "pieces": p})
    else:
        a, b = q["piece"]
        log(f"piece {a:.2f}")
        time.sleep(PACE)
        n = int(a // 5) + (a % 5 > 0)
        while n * 5 < b - 0.5:
            say("segment", start=n * 5, end=n * 5 + 2.5, text=f"セリフの番号は{n}です", confidence=0.9)
            n += 1
    say("answered")
