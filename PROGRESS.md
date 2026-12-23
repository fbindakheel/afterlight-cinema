# Progress — 24 December 2026, version 0.3.0-beta

## Acceptance scenario (brief §30)
**Verified** = exercised by an automated test with real components. **Not yet** = not proven, treat as incomplete.

| # | Step | State |
|---|---|---|
| 1 | Install and open | Verified on a real Windows screen, and opened by the owner on Windows 11 |
| 2 | Create a permanent private room | Verified |
| 3 | Invite friends | Verified |
| 4 | Friends join from separate Windows computers | Verified between isolated instances on one machine, incl. added delay. **Not yet** on separate PCs |
| 5 | Drag a video in | Sharing files and folders verified. **Not yet**: the native drag gesture |
| 6 | Identify media properties | Verified |
| 7 | Find, extract or generate Arabic and English | Extraction, import, matching and sharing verified. Generation verified with Whisper *Tiny*; Hy-MT2 with sample lines; Gemma 4 by the owner on their PC. **Not yet**: Large V3 Turbo, CUDA |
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
1. The owner confirms on their PC that the film no longer shows behind the app.
2. Two PCs in different homes: join, stream, voice, shared subtitles.
3. The host adds a TMDB key and checks a few titles.
4. A film with a badly timed subtitle file, and an Arabic reader's opinion of a translated episode.
5. The gaps in `KNOWN_ISSUES.md`.