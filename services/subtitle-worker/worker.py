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


def transcribe(r):
    from faster_whisper import WhisperModel

    def run(dev, compute):
        emit("stage", stage="loading", device=dev, compute=compute)
        m = WhisperModel(r["model_dir"], device=dev, compute_type=compute, cpu_threads=r.get("threads", 0))
        segs, info = m.transcribe(
            r["audio"], language=r.get("language") or None, task=r.get("task", "transcribe"), beam_size=5,
            vad_filter=True, vad_parameters={"min_silence_duration_ms": 500}, word_timestamps=True,
            condition_on_previous_text=False, hallucination_silence_threshold=2.0)
        emit("info", language=info.language, probability=info.language_probability, duration=info.duration, device=dev)
        for s in segs:
            # Cut at sentence ends and pauses, so cues follow speech instead of 30-second windows.
            cur = []
            def flush():
                if cur:
                    emit("segment", start=cur[0].start, end=cur[-1].end, text="".join(w.word for w in cur).strip(),
                         confidence=sum(w.probability for w in cur) / len(cur), no_speech=s.no_speech_prob)
                    cur.clear()
            for w in s.words or []:
                if cur and w.start - cur[-1].end > 0.7:
                    flush()
                cur.append(w)
                n = sum(len(x.word) for x in cur)
                if (w.word.strip().endswith((".", "!", "?", "。", "！", "？", "؟")) and n > 12) or n > 80:
                    flush()
            flush()
            emit("progress", p=min(1.0, s.end / max(info.duration, 0.1)))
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
    from faster_whisper.audio import decode_audio
    from faster_whisper.vad import VadOptions, get_speech_timestamps
    a = decode_audio(r["audio"], sampling_rate=16000)
    t = get_speech_timestamps(a, VadOptions(min_silence_duration_ms=300, speech_pad_ms=30))
    emit("speech", spans=[[x["start"] / 16000, x["end"] / 16000] for x in t])


def download(r):
    from huggingface_hub import HfApi, snapshot_download
    from tqdm.auto import tqdm
    total = sum(f.size or 0 for f in HfApi().model_info(r["repo"], files_metadata=True).siblings) or 1
    seen = {"n": 0}

    class Bar(tqdm):
        def __init__(self, *a, **k):
            k["file"] = open(os.devnull, "w")
            self._bytes = k.get("unit") == "B"
            super().__init__(*a, **k)

        def update(self, n=1):
            super().update(n)
            if self._bytes and n:
                seen["n"] += n
                emit("progress", p=min(1.0, seen["n"] / total))
    snapshot_download(r["repo"], local_dir=r["dir"], tqdm_class=Bar)
    # The hub client checks sizes; the finished marker is only written after every file is in place.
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
