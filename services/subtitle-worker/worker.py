"""Isolated speech/translation worker for Afterlight Cinema.

Reads one JSON request from stdin, streams JSON lines to stdout, then exits. Exiting is what
guarantees GPU memory is released, and a crash here can't take the app down.
"""
import hashlib
import json
import os
import sys

sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")


def emit(e, **kw):
    print(json.dumps({"e": e, **kw}, ensure_ascii=False), flush=True)


def pick_device(want):
    import ctranslate2
    if want != "cpu":
        try:
            if ctranslate2.get_cuda_device_count() > 0:
                return "cuda", "int8_float16"
        except Exception:
            pass
        if want == "cuda":
            emit("note", text="No usable CUDA GPU was found, so this is running on the processor.")
    return "cpu", "int8"


def add_cuda_dlls():
    """pip's NVIDIA wheels keep their DLLs in site-packages, where Windows does not look."""
    if os.name != "nt":
        return
    import site
    for base in site.getsitepackages():
        for sub in ("cublas", "cudnn"):
            p = os.path.join(base, "nvidia", sub, "bin")
            if os.path.isdir(p):
                os.add_dll_directory(p)
                os.environ["PATH"] = p + os.pathsep + os.environ["PATH"]


def read_wav(path):
    """The app always hands over 16 kHz mono PCM, so no extra decoding library is involved."""
    import wave
    import numpy as np
    with wave.open(path, "rb") as w:
        return np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype("float32") / 32768.0


def is_oom(e):
    s = str(e).lower()
    return "out of memory" in s or "cuda" in s or "cublas" in s or "cudnn" in s


def serve(r, load, answer):
    """Loads a model once, then answers one JSON line at a time until the app closes the pipe.

    When the GPU fails in the middle, the model moves to the processor and the same question is
    answered again; "restart" tells the app to forget what it heard of that answer so far.
    """
    dev, compute = pick_device(r.get("device", "auto"))

    def on_cpu(e):
        nonlocal dev, compute
        if dev != "cuda" or not is_oom(e):
            raise e
        dev, compute = "cpu", "int8"
        emit("restart", text="The GPU ran out of memory or is missing a library. Continuing on the processor.")
        emit("stage", stage="loading", device=dev, compute=compute)
        return load(dev, compute)

    emit("stage", stage="loading", device=dev, compute=compute)
    try:
        model = load(dev, compute)
    except RuntimeError as e:
        model = on_cpu(e)
    emit("ready", device=dev)
    for line in sys.stdin:
        q = json.loads(line)
        try:
            answer(model, q)
        except RuntimeError as e:
            model = on_cpu(e)
            emit("ready", device=dev)
            answer(model, q)
        emit("answered")


def speech_spans(audio):
    from faster_whisper.vad import VadOptions, get_speech_timestamps
    t = get_speech_timestamps(audio, VadOptions(min_silence_duration_ms=300, speech_pad_ms=30))
    return [(x["start"] / 16000, x["end"] / 16000) for x in t]


def uncovered(speech, cues, least=1.5):
    """Stretches of speech, at least `least` seconds long, that no cue overlaps."""
    out = []
    for a, b in speech:
        t = a
        for c, d in sorted(cues):
            if d <= t or c >= b:
                continue
            if c - t >= least:
                out.append((t, c))
            t = max(t, d)
        if b - t >= least:
            out.append((t, b))
    return out


def is_noise(cue):
    """Words the model itself does not believe, or more text than anyone could say in the time."""
    rushed = cue["end"] - cue["start"] < len(cue["text"]) / 60
    return cue["confidence"] < 0.1 or (rushed and cue["confidence"] < 0.5)


def cues_from(s):
    """Cuts one recognized segment at sentence ends and pauses, so cues follow speech."""
    out, cur = [], []

    def flush():
        if cur:
            out.append({"start": cur[0].start, "end": cur[-1].end, "text": "".join(w.word for w in cur).strip(),
                        "confidence": sum(w.probability for w in cur) / len(cur), "no_speech": s.no_speech_prob})
            cur.clear()
    for w in s.words or []:
        if cur and w.start - cur[-1].end > 0.7:
            flush()
        cur.append(w)
        n = sum(len(x.word) for x in cur)
        if w.word.strip().endswith((".", "!", "?", "。", "！", "？", "؟")) and n > 12:
            flush()
        elif n > 80:
            # Too long for one cue: break at a comma, else at the longest pause.
            k = max(range(max(1, len(cur) // 3), len(cur)), key=lambda i: (cur[i - 1].word.strip().endswith((",", ";", ":", "،", "、")), round(cur[i].start - cur[i - 1].end, 2), i), default=len(cur))
            rest = cur[k:]
            del cur[k:]
            flush()
            cur.extend(rest)
    flush()
    return out


RATE = 16000


def quietest(audio):
    """The middle of the quietest third of a second, in seconds."""
    import numpy as np
    hop = RATE // 50
    n = len(audio) // hop
    if n < 20:
        return len(audio) / RATE / 2
    power = (audio[:n * hop].reshape(n, hop) ** 2).mean(axis=1)
    calm = np.convolve(power, np.ones(16) / 16, mode="valid")
    return (int(calm.argmin()) + 8) * hop / RATE


def plan(speech, want=40.0, most=80.0):
    """Groups stretches of speech into pieces of about `want` seconds, cut in the pauses between them."""
    out = []
    for a, b in speech:
        # A sentence stays whole unless nobody stops talking for more than a minute.
        if out and b - out[-1][0] <= (most if a - out[-1][1] < 0.6 else want):
            out[-1][1] = b
        else:
            out.append([a, b])
    cut = []
    for a, b in out:
        while b - a > most:
            cut.append([a, a + want])
            a += want
        cut.append([a, b])
    # Reach half way into the pause on either side, at most: words often begin a little before they are detected.
    edge = [min(0.3, max(0.0, y[0] - x[1]) / 2) for x, y in zip(cut, cut[1:])]
    return [(a - (edge[i - 1] if i else 0.3), b + (edge[i] if i < len(edge) else 0.3)) for i, (a, b) in enumerate(cut)]


def transcribe(r):
    """Hears a film in parts and in any order, so what is being watched can come first.

    {"listen": {...}}: a part of the soundtrack, of which the pieces with speech are answered.
    {"piece": [from, to]}: the lines spoken in one of them. All times are the film's.
    """
    from faster_whisper import WhisperModel
    opts = dict(task=r.get("task", "transcribe"), beam_size=5, word_timestamps=True, condition_on_previous_text=False)
    part = {"audio": None, "at": 0.0, "language": r.get("language") or None}

    def load(dev, compute):
        return WhisperModel(r["model_dir"], device=dev, compute_type=compute, cpu_threads=r.get("threads", 0))

    def listen(m, q):
        audio, at = read_wav(q["audio"]), q["at"]
        end = at + len(audio) / RATE

        def cut(k):
            """Where this part meets its neighbour: a quiet moment, found once and then kept."""
            lo, hi = q[k]
            if lo == hi:
                return lo
            return lo + quietest(audio[max(0, int((lo - at) * RATE)):int((hi - at) * RATE)])
        lo, hi = cut("from"), min(cut("to"), end)
        part.update(audio=audio[int((lo - at) * RATE):int((hi - at) * RATE)], at=lo)
        speech = speech_spans(part["audio"])
        if speech and not part["language"]:
            import numpy as np
            said = np.concatenate([part["audio"][int(a * RATE):int(b * RATE)] for a, b in speech])
            lang, sure, _ = m.detect_language(said, language_detection_segments=3)
            part["language"] = lang
            emit("language", language=lang, probability=sure)
        emit("part", **{"from": lo, "to": hi, "pieces": [[max(lo, a + lo), min(hi, b + lo)] for a, b in plan(speech)]})

    def piece(m, q):
        lo, hi = q["piece"]
        # A little air on both sides, but only words that belong to this piece.
        a = max(0.0, lo - part["at"] - 0.3)
        clip = part["audio"][int(a * RATE):int((hi - part["at"] + 0.3) * RATE)]
        at, covered = part["at"] + a, []

        def send(s, offset):
            s.words = [w for w in s.words or [] if lo <= offset + (w.start + w.end) / 2 < hi]
            for cue in cues_from(s):
                if is_noise(cue):
                    continue  # left uncovered, so real speech underneath gets a second look
                start, stop = max(lo, cue["start"] + offset), min(hi, cue["end"] + offset)
                covered.append((start, stop))
                emit("segment", **{**cue, "start": start, "end": stop})
        segs, _ = m.transcribe(clip, language=part["language"], vad_filter=True, vad_parameters={"min_silence_duration_ms": 500}, **opts)
        for s in segs:
            send(s, at)
        # Second look: any clear speech without a line over it is transcribed again on its own.
        for x, y in uncovered([(x + at, y + at) for x, y in speech_spans(clip)], covered):
            x, y = max(x, lo), min(y, hi)
            if y - x < 1.5:
                continue
            first = max(0.0, x - at - 0.3)
            again, _ = m.transcribe(clip[int(first * RATE):int((y - at + 0.3) * RATE)], language=part["language"], vad_filter=False, **opts)
            n = len(covered)
            for s in again:
                if s.no_speech_prob < 0.6:
                    send(s, at + first)
            if len(covered) == n:
                emit("gap", start=x, end=y)

    serve(r, load, lambda m, q: listen(m, q["listen"]) if "listen" in q else piece(m, q))


def translate(r):
    """MADLAD-400: each input carries a <2xx> target tag. {"target": "ar", "lines": [...]}"""
    import ctranslate2
    from sentencepiece import SentencePieceProcessor

    def load(dev, compute):
        sp = SentencePieceProcessor()
        sp.load(os.path.join(r["model_dir"], next(f for f in ("spiece.model", "sentencepiece.model") if os.path.exists(os.path.join(r["model_dir"], f)))))
        return sp, ctranslate2.Translator(r["model_dir"], device=dev, compute_type=compute, intra_threads=r.get("threads", 0))

    def answer(model, q):
        sp, t = model
        toks = [sp.encode(f"<2{q['target']}> {x}", out_type=str) for x in q["lines"]]
        out = t.translate_batch(toks, batch_type="tokens", max_batch_size=1024, beam_size=4, repetition_penalty=1.1, no_repeat_ngram_size=4, max_decoding_length=256)
        for i, o in enumerate(out):
            emit("line", i=i, text=sp.decode(o.hypotheses[0]))
    serve(r, load, answer)


def vad(r):
    emit("speech", spans=speech_spans(read_wav(r["audio"])))


def download(r):
    import threading
    from huggingface_hub import HfApi, snapshot_download
    # One exact version. A repository that is changed later changes nothing here.
    files = HfApi().model_info(r["repo"], revision=r["revision"], files_metadata=True).siblings
    total = sum(f.size or 0 for f in files) or 1
    stop = threading.Event()

    def watch():
        # Measured on disk, so it does not depend on the hub library's progress hooks.
        while not stop.wait(1.0):
            n = 0
            for base, _, files in os.walk(r["dir"]):
                for f in files:
                    try:
                        n += os.path.getsize(os.path.join(base, f))
                    except OSError:
                        pass
            emit("progress", p=min(0.99, n / total))
    threading.Thread(target=watch, daemon=True).start()
    try:
        snapshot_download(r["repo"], revision=r["revision"], local_dir=r["dir"])
    finally:
        stop.set()
    # Verify the files ourselves; the finished marker is only written once every one is right.
    for f in files:
        path = os.path.join(r["dir"], f.rfilename)
        if f.size is not None and os.path.getsize(path) != f.size:
            raise RuntimeError(f"{f.rfilename} is incomplete. Try again.")
        if f.lfs:
            with open(path, "rb") as x:
                if hashlib.file_digest(x, "sha256").hexdigest() != f.lfs.sha256:
                    raise RuntimeError(f"{f.rfilename} arrived damaged. Try again.")
    with open(os.path.join(r["dir"], ".complete"), "w") as f:
        f.write(str(total))


def check(_):
    import ctranslate2
    import faster_whisper
    add = 0
    try:
        add = ctranslate2.get_cuda_device_count()
    except Exception:
        pass
    emit("info", faster_whisper=faster_whisper.__version__, ctranslate2=ctranslate2.__version__, cuda=add)


if __name__ == "__main__":
    try:
        add_cuda_dlls()
        req = json.loads(sys.stdin.readline())
        {"transcribe": transcribe, "translate": translate, "vad": vad, "download": download, "check": check}[req["cmd"]](req)
        emit("done")
    except Exception as ex:  # reported, not raised: the app shows it and offers a retry
        emit("error", text=f"{type(ex).__name__}: {ex}")
        sys.exit(1)
