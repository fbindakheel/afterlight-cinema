# Benchmarks — 23 December 2026
**Test machine:** 2 virtual CPU cores, 8 GB, Linux, no GPU. Optimized build unless noted. Not your i7-14700K / RTX 4080.

## Engine process (everything except WebView2 and video)
```
engine start, first run: 9 ms
engine idle, not signed in: 9 MB, 0.00% of one core
hosting, 2 people in a room, nothing playing: 33 MB, 0.05% of one core; guest 13 MB, 0.00%
room.get round trip through TLS: median 1.3 ms, p95 1.7 ms
hash and publish 1 GB: 0.9 s
download 1 GB over TLS on loopback, verified twice: 324 MB/s; guest memory afterwards 57 MB
engine restart: ready 7 ms, hosting and signed in 112 ms
```
## Synchronization (3 real libmpv players, one behind 60–83 ms one-way delay and relayed; debug build)
Spread between players: median 0–41 ms, worst 45 ms over four runs. The film runs at 24 fps, so 42 ms is one frame. Reconnect and resync after a cut connection: 1.3–1.4 s. Simulated 3-hour session with a 0.05 % clock error: under 60 ms, no seeks.

## Other
Message to 19 other people: 2–4 ms on one machine. Five simultaneous 40 MB downloads: 120–171 MB/s total (debug build). Subtitles for 66 s of speech with Whisper Tiny on 2 CPU cores: 21–48 s, including model loading.
Shell on Linux, debug build: window shown 320 ms after launch.

## Not measured
| Target | Why |
|---|---|
| Cold/warm startup, idle RAM/CPU/GPU of the whole app | Needs WebView2 on Windows. Expect WebView2 to dominate: the engine is 9–33 MB of the 150 MB goal |
| Playback resources, hardware decoding | Needs a GPU |
| Voice latency | Needs real devices and networks |
| Interface frame rate | Needs the real display |
Reproduce: `python3 tests/bench.py`.
