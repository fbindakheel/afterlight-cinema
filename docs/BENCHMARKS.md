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

## On Windows (GitHub's Windows Server machine, 4 cores, no GPU, 0.3.0-beta)
| | |
|---|---|
| Page changes while a film plays, 120 in a row, Ratings included | median 13 ms, 95 % under 80 ms, worst 104 ms |
| The same in 0.2.0, without Ratings | median 12 ms, 95 % under 20 ms, worst 26 ms |
| Filmed frames with the interface missing | 0 of 844. Before the fix: 8 of 282 |
| First start | 9 s, on this slow machine |
| Memory, idle, all 7 processes | 128 MB private, 396 MB working set, 0.4 % of one core |
| Memory, playing | 255 MB private, 551 MB working set |

Most of the memory is WebView2. The working set counts pages that the processes share more than once.

**Two people, one machine, film streamed between them:** players 42 ms apart (median, one frame), 125 ms at worst.

## Page switching (Linux, Chrome, 820 changes)
Median 10 ms, worst 39 ms, no long tasks, memory level at about 7 MB. Before the fix the whole interface disappeared during the first visit to a page.

## Subtitle matching
Real recorded sentences placed at known times in films of 45 and 100 minutes. Eighteen damaged files (5, 10 and 61 s early or late, 25 against 23.976 fps, slow drift, a 20 s recap, an 8 s cut): in each, 95 % of lines came within 20 ms, or 50 ms with a second, synthetic voice. Sixteen files for other films: all refused. Listening took 8 and 16 s, matching under half a second, on 2 cores.

## Not measured
| Target | Why |
|---|---|
| Startup and GPU use on an ordinary PC | The test machine has no GPU |
| Playback resources, hardware decoding | Needs a GPU |
| Voice latency | Needs real devices and networks |
| Interface frame rate | Needs the real display |
Reproduce: `python3 tests/bench.py`, `node tests/ui/navigation.mjs`, `cargo test --release -p afterlight-engine --test sync_accuracy`.
