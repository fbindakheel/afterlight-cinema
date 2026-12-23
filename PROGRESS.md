# Progress — 23 December 2026, version 0.1.0

## Acceptance scenario (brief §30)
**Verified** = exercised by an automated test with real components. **Not yet** = not proven, treat as incomplete.

| # | Step | State |
|---|---|---|
| 1 | Install and open | Installer verified under Wine (install, shortcuts, uninstall). **Not yet** opened on real Windows |
| 2 | Create a permanent private room | Verified |
| 3 | Invite friends | Verified |
| 4 | Friends join from separate Windows computers | Verified between isolated instances on one machine, incl. added delay. **Not yet** on separate PCs |
| 5 | Drag a video in | Sharing files and folders verified. **Not yet**: the native drag gesture |
| 6 | Identify media properties | Verified |
| 7 | Find, extract or generate Arabic and English | Extraction verified. Generation verified end to end with Whisper *Tiny* and a mock translator. **Not yet**: Large V3 Turbo, a real Ollama/MADLAD model, CUDA, the in-app model download |
| 8 | Download the original | Verified, byte-identical |
| 9 | Stream | Verified, direct and relayed |
| 10 | Ready check | Verified |
| 11 | Synchronized playback | Verified, 3 libmpv players |
| 12 | Independent subtitles and audio | Verified |
| 13 | Voice and text | Text verified. Voice verified between 3 browser engines with a synthetic microphone. **Not yet** with real microphones or across networks |
| 14 | Pause and seek synchronize | Verified |
| 15 | Reconnect and recover | Verified |
| 16 | Add another episode later | Verified |
| 17 | Responsive and stable | Verified for hours-equivalent drift in simulation only. **Not yet** a real long session |
| 18 | No paid infrastructure | Verified |

## Next, in order
1. On a real Windows 11 PC: open the app, play a file, confirm the picture shows behind the controls, resizes and goes full screen. If not, *Settings → Transfers and performance → Open video in its own window* is the fallback; the code is `src-tauri/src/surface.rs`.
2. Two real PCs on Tailscale: join, stream, voice.
3. Install Whisper Large V3 Turbo from Settings; judge Arabic quality on a real episode.
4. Measure startup and whole-process-tree memory with WebView2 (`BENCHMARKS.md`).
5. Then the feature gaps in `KNOWN_ISSUES.md`.
