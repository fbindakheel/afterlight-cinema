"""Checks the parts of the worker that need no model. The model itself is replaced by one that "hears"
a word every half second wherever there is sound, so timing, cutting and joining can be checked exactly.

Run with the worker's own Python packages: python tests/subtitle_worker.py
"""
import io
import json
import os
import sys
import tempfile
import wave
from types import SimpleNamespace

import numpy as np

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../services/subtitle-worker"))
import worker  # noqa: E402

RATE = worker.RATE


class Fake:
    """Words sit on whole half seconds of the film, which the sound itself encodes as its loudness."""
    fail_at = None
    calls = 0

    def __init__(self, *_, device="cpu", **__):
        self.device = device

    def detect_language(self, audio, **_):
        return "en", 0.98, []

    def transcribe(self, clip, **_):
        Fake.calls += 1
        if Fake.fail_at == Fake.calls:
            raise RuntimeError("CUDA failed with error out of memory")
        # Every word starts with a click of its own height: its number.
        words = [SimpleNamespace(start=i / RATE, end=i / RATE + 0.4, word=f" w{round((float(clip[i]) - 0.5) * 2000)}.", probability=0.9)
                 for i in np.flatnonzero(clip > 0.5)]
        return ([SimpleNamespace(words=words, no_speech_prob=0.1, end=len(clip) / RATE)] if words else []), None


def film(path, numbers, seconds):
    a = np.zeros(int(seconds * RATE), dtype="float32")
    for n in numbers:
        a[n * RATE // 2] = 0.5 + n / 2000 + 0.0001
    with wave.open(path, "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
        w.writeframes((a * 32767).astype("<i2").tobytes())


def run(request, questions):
    out, sys.stdin = io.StringIO(), io.StringIO("".join(json.dumps(q) + "\n" for q in questions))
    real, sys.stdout = sys.stdout, out
    try:
        worker.transcribe(request)
    finally:
        sys.stdout, sys.stdin = real, sys.__stdin__
    return [json.loads(x) for x in out.getvalue().splitlines()]


def spans(audio):
    """Stands in for the speech detector: clicks closer than 0.8 s belong together."""
    at, out = np.flatnonzero(audio > 0.5) / RATE, []
    for t in at:
        if out and t - out[-1][1] < 0.8:
            out[-1][1] = t + 0.4
        else:
            out.append([t, t + 0.4])
    return [(a, min(b, len(audio) / RATE)) for a, b in out]


def main():
    sys.modules["faster_whisper"] = SimpleNamespace(WhisperModel=Fake)
    worker.speech_spans, worker.pick_device = spans, lambda want: ("cuda", "int8") if want != "cpu" else ("cpu", "int8")

    p = worker.plan([(0, 10), (11, 30), (33, 60), (60.4, 75), (80, 300)])
    assert all(y[0] >= x[1] - 1e-9 for x, y in zip(p, p[1:])), p
    assert p[0][1] > 30 and max(b - a for a, b in p) <= 81 and p[-1][1] >= 300, p

    # Talking without a pause across the place where two parts meet, and a pause close to it.
    with tempfile.TemporaryDirectory() as d:
        numbers = [n for n in range(228) if n % 23 not in (0, 1, 2)]
        first, second = os.path.join(d, "a.wav"), os.path.join(d, "b.wav")
        film(first, numbers, 115)
        whole = worker.read_wav(first)
        film(second, [n - 170 for n in numbers if n >= 170], 115)
        # The second part's words carry their own numbers, so give them back their place in the film.
        ask = [{"listen": {"audio": first, "at": 0, "from": [0, 0], "to": [85, 115]}}]
        out = run({"model_dir": "x"}, ask)
        part = next(x for x in out if x["e"] == "part")
        assert 85 <= part["to"] <= 115 and next(x for x in out if x["e"] == "language")["language"] == "en"
        pieces = part["pieces"]
        out = run({"model_dir": "x", "language": "en"}, ask + [{"piece": p} for p in reversed(pieces)])
        heard = sorted((x["start"], x["text"]) for x in out if x["e"] == "segment")
        words = [int(w.strip("w.")) for _, t in heard for w in t.split()]
        want = [n for n in numbers if n / 2 + 0.2 < part["to"]]
        assert words == want, (len(words), len(want), sorted(set(want) ^ set(words)))
        assert all(abs(s - int(t.split()[0].strip("w.")) / 2) < 0.02 for s, t in heard), "times are the film's"

        # The neighbour is told where the first one ended, and starts exactly there.
        out = run({"model_dir": "x", "language": "en"}, [{"listen": {"audio": second, "at": 85, "from": [part["to"]] * 2, "to": [200, 200]}}])
        assert abs(next(x for x in out if x["e"] == "part")["from"] - part["to"]) < 1e-6

        # The graphics card fails in the middle of a piece: that piece is heard again, nothing twice.
        Fake.calls, Fake.fail_at = 0, 2
        out = run({"model_dir": "x", "language": "en"}, ask + [{"piece": p} for p in pieces[:2]])
        kinds = [x["e"] for x in out]
        assert kinds.count("restart") == 1 and kinds.count("answered") == 3, kinds
        Fake.fail_at = None
        assert len(whole) == 115 * RATE
    print("worker: ok")


if __name__ == "__main__":
    main()
