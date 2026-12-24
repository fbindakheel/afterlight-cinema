# 0.4.0-beta: where the work stands (delete before release)

Branch `watch-choice`. Nothing here is released; `main` and v0.3.0-beta are untouched.

Done
- Host: room rules, download approval, lobby that waits for everyone, readiness details (tests pass).

Written, not yet proven
- Engine: four ways to watch, checking a person's own copy, upload order, streaming with little disk space,
  library that plays without the host. Tests are in `crates/engine/tests/watch.rs`; they have not all passed yet.

Not started
- Interface: choose screen, lobby, host approval, room rules, library, transfer settings.
- Second brief: choosing the best connection automatically, connection test, Tailscale status and guide,
  hosting dashboard, 20-person stress test.
- Docs, version bump, Windows build and checks, release, then shut down the PC (asked for once all is released).
