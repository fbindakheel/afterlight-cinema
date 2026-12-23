# Architecture
```
 React UI ──IPC: rpc(method, params) / "ev" events──► Tauri shell (apps/desktop/src-tauri)
                                                        │  native child window ◄── libmpv (below a transparent WebView)
                                                        ▼
                                                 engine (crates/engine)
   net        pinned TLS + WebSocket to one host, clock offset      transfer   chunked download/stream, peer server, loopback URL
   session    keeps libmpv on the room's timeline                   subgen     subtitle pipeline ──► worker.py (separate process)
   store      SQLite, Credential Manager                            subs       parse, validate, align, dual ASS
                                                        │ hosts, when enabled
                                                        ▼
                                  coordination server (crates/server): accounts, rooms, chat, playback
                                  authority, signalling, relay. Also runs alone on an always-on machine.
```
- `crates/protocol`: wire types; `cargo test` regenerates `packages/shared-types/*.ts`.
- `crates/synchronization`: pure maths, no I/O.
- `crates/devbridge`: test harness exposing the same engine over loopback HTTP. **Never shipped.**

## Playback authority
The server stores an anchor `{media, position, at, paused, speed, rev, holding}`. Everyone computes `position + (serverNow − at) × speed`; raw positions are never broadcast. Commands take effect 450 ms ahead so all players start on the same instant. Drift over 40 ms is corrected by up to ±6 % speed until under 12 ms; over 1.2 s it seeks.

## Transfers
4 MiB chunks, each checked against a BLAKE3 manifest before being written or played, then the whole file is hashed again before an atomic rename. A *stream* is the same transfer with a 192 MB window ahead of the playhead; pressing Download upgrades it in place. The player reads a loopback URL that blocks until the chunk it wants has been verified, and that chunk jumps the queue.

## Data on disk
`%LOCALAPPDATA%\app.afterlight.cinema`: `data/local.db`, `data/server/server.db` (host only), certificates and keys, `data/ai` (models), `cache`, `logs` (7 days). Uninstalling leaves it unless you ask otherwise.
