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
**0.4.0-beta against 0.5.0-beta** on another machine (4 virtual cores, 25 December 2026), the same script one after the other:

| | 0.4.0-beta | 0.5.0-beta |
|---|---|---|
| Start, first run | 6 ms | 5 ms |
| Memory: idle, hosting two people | 11 MB, 36 MB | 11 MB, 37 MB |
| Processor, idle and hosting | 0 %, 0.05 % of one core | the same |
| A question to the host, median | 0.6 ms | 0.7 ms |
| Download of 1 GB, checked twice | 502 MB/s | 501 MB/s |

**Leaks:** 30 films in a row opened, played, sought and closed by two people. Host and guest ended at 112 and 88 MB, where they stood after the first film (113 and 79 MB), with no more open files or threads than at the start.

## Rooms of 2, 4, 8 and 16 (0.5.0-beta, optimized build, 25 December 2026)
One Linux machine, a separate network with a limited line for each person, a film of 10 Mbit/s.

| People | Host line | Apart, median and p95 | Stops in 45 s | Host's engine playing |
|---|---|---|---|---|
| 2 | 100 Mbit/s | 0, 0 ms | 0 | 118 MB, 3 % of one core |
| 4 | 100 Mbit/s | 0, 42 ms | 0 | 130 MB, 4 % |
| 8 | 100 Mbit/s | 0, 42 ms | 0 | 138 MB, 5 % |
| 16 | 150 Mbit/s | 0, 42 ms | 0 | 162 MB, 9 % |

42 ms is one frame. Real packet loss couldn't be simulated on this machine. Other tests add delay, jitter, cut connections and pauses of a quarter second like those that lost packets cause.

## Synchronization (3 real libmpv players, one behind 60–83 ms one-way delay and relayed; debug build)
Spread between players: median 0–41 ms, worst 45 ms over four runs. The film runs at 24 fps, so 42 ms is one frame. Reconnect and resync after a cut connection: 1.3–1.4 s. Simulated 3-hour session with a 0.05 % clock error: under 60 ms, no seeks.

## Twenty people, each in a network of their own (0.4.0-beta, optimized build, 24 December 2026)
One Linux machine with 2 cores. Kernel network namespaces give every person a separate network: 5 at home with the host, 4 over the internet at 50 Mbit/s, 6 with Tailscale addresses at 65, 4 with Tailscale addresses at 8. The host's line to all of them but the home is limited too. **Tailscale itself was not running.** The picture is small so that 20 players fit on 2 cores; the data rate is that of a real film.

| | Host line 100 Mbit/s | Host line 50 Mbit/s | 5 people, 50 Mbit/s film, line 200 |
|---|---|---|---|
| Film | 10 Mbit/s | 10 Mbit/s | 50 Mbit/s, like a 4K original |
| Streaming over the line, with downloads beside them | 7, and 5 downloads | 3, and 9 downloads | 2, and 1 download |
| Join, with an account | 0.2 s | 0.2 s | 0.1 s |
| All who watch are ready | under 6 s | 4.3 s | 30 s |
| Apart | same frame (median), one frame at p95 | the same | the same |
| Stops to buffer in 45 s | 0 | 0 | 0 |
| Host's engine: memory with everyone in the room, then playing | 25 MB, 153 MB | 43 MB, 164 MB | 22 MB, 126 MB |
| Host's engine: processor, waiting and playing | 0.2 %, 9 % of one core | 0.2 %, 11 % | 0.1 %, 8 % |

Measured speeds came out at 48 of 50, 62 of 65 and 7 to 8 of 8 Mbit/s, and the suggestion was *stream* for the first two and *download* for the last. The host's memory doesn't grow with the size of the film.

**This is about Afterlight, not about your line.** Nobody streams a 10 Mbit/s film to 19 friends over 100 Mbit/s. The rest have to download first or bring their own copy, as they did here.

**Changing paths:** joining with five addresses, two of them dead: 0.3 s. From a cut connection to another path: 1.1 s, with room, position and download kept.

**Beside a download that takes everything (20 Mbit/s line, 8 Mbit/s film):** the stream starts after 9.6 s including a 3 s countdown, and doesn't stop. Before the urgency rules: 15.7 s.

**Streaming a 604 MB film with no cache allowed:** at most 285 MB on disk.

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

**0.4.0-beta against 0.5.0-beta**, same kind of machine, one run each, all 7 processes. Runs differ by several MB.

| | 0.4.0-beta | 0.5.0-beta |
|---|---|---|
| First start | 7.2 s | 7.9 s |
| Memory, idle: private, working set | 130, 400 MB | 138, 409 MB |
| Processor, idle | 0.7 % of one core | 0.9 % |
| Memory, playing: private | 260 MB | 262 MB |

Telling WebView2 to use little memory while Afterlight is minimized was tried and taken out: private memory stayed at 138 MB, and in one of six runs the interface froze for 3.4 s soon after. Whether it was the cause isn't proven.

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
Reproduce: `sudo python3 tests/stress.py 20 10 100`, `python3 tests/bench.py`, `node tests/ui/navigation.mjs`, `cargo test --release -p afterlight-engine --test sync_accuracy`.

## Translating whole films with Gemma 4 12B
One Windows 11 PC, RTX 4080 16 GB, Ollama 0.40.25, all Windows Firewall profiles on, 24 December 2026. Measured with `tests/translate_film.mjs`.

| Subtitles | Time | Longest wait without progress | Endless answers stopped |
|---|---|---|---|
| 900 invented lines, engine killed at 40% and reopened | 124 s | 3.5 s | 0 |
| 1,353 lines that had stalled the version before | 192 s | 4.6 s | 4, after 1.4 to 2.8 s each |
| 500 invented lines, Ollama quit partway | 96 s | 25.3 s | 0 |

In the second run 6 lines were marked untranslated and 1,348 lines came out; the quality wasn't judged. Before, one endless answer took 42 to 80 s. Ollama's process grew to about 10 GB of memory and gave it back at the end.
