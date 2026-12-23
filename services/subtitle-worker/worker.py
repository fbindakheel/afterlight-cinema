"""Isolated speech/translation worker for Afterlight Cinema.

Reads one JSON request from stdin, streams JSON lines to stdout, then exits. Exiting is what
guarantees GPU memory is released, and a crash here can't take the app down.
"""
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


def with_fallback(r, run):
    """Try the GPU, then fall back to the CPU if memory or libraries let us down."""
    dev, compute = pick_device(r.get("device", "auto"))
    try:
        return run(dev, compute)
    except RuntimeError as e:
        if dev == "cuda" and is_oom(e):
            emit("restart", text="The GPU ran out of memory or is missing a library. Continuing on the processor.")
            return run("cpu", "int8")
        raise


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


def transcribe(r):
    from faster_whisper import WhisperModel

    def run(dev, compute):
        emit("stage", stage="loading", device=dev, compute=compute)
        m = WhisperModel(r["model_dir"], device=dev, compute_type=compute, cpu_threads=r.get("threads", 0))
        audio = read_wav(r["audio"])
        total = len(audio) / 16000
        opts = dict(task=r.get("task", "transcribe"), beam_size=5, word_timestamps=True, condition_on_previous_text=False)
        segs, info = m.transcribe(audio, language=r.get("language") or None, vad_filter=True,
                                  vad_parameters={"min_silence_duration_ms": 500}, **opts)
        emit("info", language=info.language, probability=info.language_probability, duration=info.duration, device=dev)
        covered = []

        def send(s, offset=0.0):
            for cue in cues_from(s):
                if is_noise(cue):
                    continue  # left uncovered, so real speech underneath gets a second look
                covered.append((cue["start"] + offset, cue["end"] + offset))
                emit("segment", **{**cue, "start": cue["start"] + offset, "end": cue["end"] + offset})
        for s in segs:
            send(s)
            emit("progress", p=min(0.95, s.end / max(total, 0.1)))
        # Second look: any clear speech without a line over it is transcribed again on its own.
        for a, b in uncovered(speech_spans(audio), covered):
            lo = max(0.0, a - 0.3)
            clip = audio[int(lo * 16000):int((b + 0.3) * 16000)]
            again, _ = m.transcribe(clip, language=info.language, vad_filter=False, **opts)
            n = len(covered)
            for s in again:
                if s.no_speech_prob < 0.6:
                    send(s, lo)
            if len(covered) == n:
                emit("gap", start=a, end=b)
        emit("progress", p=1.0)
    with_fallback(r, run)


def translate(r):
    """MADLAD-400: each input carries a <2xx> target tag. Lines arrive already grouped by context."""
    import ctranslate2
    from sentencepiece import SentencePieceProcessor

    def run(dev, compute):
        emit("stage", stage="loading", device=dev, compute=compute)
        sp = SentencePieceProcessor()
        sp.load(os.path.join(r["model_dir"], next(f for f in ("spiece.model", "sentencepiece.model") if os.path.exists(os.path.join(r["model_dir"], f)))))
        t = ctranslate2.Translator(r["model_dir"], device=dev, compute_type=compute)
        lines, n = r["lines"], 24
        for i in range(0, len(lines), n):
            toks = [sp.encode(f"<2{r['target']}> {x}", out_type=str) for x in lines[i:i + n]]
            out = t.translate_batch(toks, batch_type="tokens", max_batch_size=1024, beam_size=4, repetition_penalty=1.1, no_repeat_ngram_size=4, max_decoding_length=256)
            for j, o in enumerate(out):
                emit("line", i=i + j, text=sp.decode(o.hypotheses[0]))
            emit("progress", p=min(1.0, (i + n) / len(lines)))
    with_fallback(r, run)


def vad(r):
    emit("speech", spans=speech_spans(read_wav(r["audio"])))


def download(r):
    import threading
    from huggingface_hub import HfApi, snapshot_download
    total = sum(f.size or 0 for f in HfApi().model_info(r["repo"], files_metadata=True).siblings) or 1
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
        snapshot_download(r["repo"], local_dir=r["dir"])
    finally:
        stop.set()
    # Verify sizes ourselves; the finished marker is only written once every file is right.
    for f in HfApi().model_info(r["repo"], files_metadata=True).siblings:
        if f.size is not None and os.path.getsize(os.path.join(r["dir"], f.rfilename)) != f.size:
            raise RuntimeError(f"{f.rfilename} is incomplete. Try again.")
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
