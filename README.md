# Afterlight Cinema

Private watch parties for a small group of friends: share a film into a room, watch it in sync, talk while it plays. No cloud, no subscription, no telemetry.

**License:** none chosen. The source is private until its owner decides otherwise.

## Install (each friend)
1. Run `Afterlight-Cinema-0.1.0-setup.exe`. It isn't code-signed, so Windows SmartScreen will warn: choose **More info → Run anyway**, after checking the file against `SHA256SUMS.txt`.
2. Open Afterlight.
   - **One person** picks *Host from this PC* and allows it through Windows Firewall on private networks.
   - **Everyone else** picks *Join a friend* and pastes the invitation link.

## A first movie night
1. Host: *Create room*, then *Invite*, and send the link.
2. Drag a video, or a season's folder, into the room. It stays on your PC; friends get it from you while you're online.
3. Hover a video and press play. Everyone in the room is brought to the player.
4. *Join voice* is at the top right. Subtitle, audio and volume choices are yours alone.

Friends who aren't on your home network: read `HOSTING_GUIDE.md` first.

## Build
Windows: Rust, Node 22 and Visual Studio C++ Build Tools. Put the runtime files in `apps/desktop/src-tauri/lib` (sources and checksums: `scripts/fetch-runtime.sh`), then:
```
cd apps/desktop && npm ci && npx tauri build
```
Linux can cross-build the same installer: see `docs/CROSS_BUILD.md`.

## Test
```
cargo test                                             # unit, server, and multi-computer tests (needs ffmpeg, libmpv2)
cd apps/desktop && npm test                            # interface
python3 tests/make_media.py /tmp/media                 # original test films
cargo build -p afterlight-devbridge && node tests/ui/party.mjs /tmp/media /tmp/shots
python3 tests/windows_smoke.py <release dir> <video>   # Windows binaries, natively or under Wine
```

Other documents: `PROGRESS.md` (state and what's next), `KNOWN_ISSUES.md`, `ARCHITECTURE.md`, `DECISIONS.md`, `NETWORKING.md`, `SECURITY.md`, `SUBTITLE_QUALITY.md`, `BENCHMARKS.md`, `DESIGN_SYSTEM.md`, `MASTER_PLAN.md`.
