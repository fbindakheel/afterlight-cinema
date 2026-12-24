# Architecture
```
 React UI ──IPC: rpc(method, params) / "ev" events──► Tauri shell (apps/desktop/src-tauri)
                                                        │  video window ◄── libmpv (locked behind a transparent WebView)
                                                        ▼
                                                 engine (crates/engine)
   net        pinned TLS + WebSocket to one host, clock offset      transfer   chunked download/stream, peer server, loopback URL
   session    keeps libmpv on the room's timeline                   subgen     subtitle pipeline ──► worker.py (separate process)
   quality    smaller versions for slow lines (FFmpeg)              usage      processor and graphics card load
   store      SQLite, Credential Manager                            subs       parse, validate, dual ASS
   timing     match subtitles to speech                             subshare   import, private and shared tracks
                                                        │ hosts, when enabled
                                                        ▼
                                  coordination server (crates/server): accounts, rooms, chat, playback
                                  authority, signalling, relay, ratings and catalog. Also runs alone on an always-on machine.
```
- `crates/protocol`: wire types; `cargo test` regenerates `packages/shared-types/*.ts`.
- `crates/synchronization`: pure maths, no I/O.
- `crates/devbridge`: test harness exposing the same engine over loopback HTTP. **Never shipped.**

## Playback authority
The server stores an anchor `{media, position, at, paused, speed, rev, holding}`. Everyone computes `position + (serverNow − at) × speed`; raw positions are never broadcast. Commands take effect 450 ms ahead, or more when someone is far away, so all players start on the same instant. A start together is an anchor 5 s ahead with the names of its `starters`: their players sit on the first frame until then, and the countdown is the engine's `starts_in`, never the PC's own clock. If a starter stops being ready, the room goes back to waiting (or on without them after *Start now*). Drift over 40 ms is corrected by up to ±6 % speed until under 12 ms; over 1.2 s it seeks.

## Transfers
4 MiB chunks, each checked against a BLAKE3 manifest before being written or played, then the whole file is hashed again before an atomic rename. A *stream* is the same transfer with a 192 MB window ahead of the playhead; pressing Download upgrades it in place. When the disk or the cache is too small for the whole film, chunks further than 64 MB behind are given back to the disk. The player reads a loopback URL that blocks until the chunk it wants has been verified, and that chunk jumps the queue.

## Smaller versions
`quality.rs`. The PC that shared a film offers sizes no larger than the original (`/q/<hash>/info`) and makes `/q/<hash>/<height>/<n>` on request, with the same ticket as the original, directly or through the host's relay. FFmpeg writes one MPEG transport stream to a pipe, which is cut at the full pictures it was told to put every four seconds. Not reading the pipe is what makes FFmpeg wait. The friend's engine writes a playlist for its own player, picks a size for each piece from the speed of the last ones and what is buffered, and moves the clock by 10 s (`BASE`, the session's `shift`). At most `max_encoders` run at once; one nobody asks for stops after 45 s and its pieces go after ten minutes.

## Subtitles
The host stores each shared file as it was, with `pieces` (from, scale, offset), a room `shift` and a revision. Every player builds its own corrected copy, so a change of timing is a small message. Personal delay is only a player setting. Private tracks stay in `data/my-subs`.

Making them (`live.rs`): a scheduler picks the next step, hearing one piece or translating up to 20 lines, by how soon it is needed at the player's position. The Python worker holds a model and answers one JSON line at a time; ending it frees the memory. What is done lies in `cache/subs/<hash>`, and the growing track is replaced in the room every 5 to 30 seconds with `part` set, which is empty once it is complete.

Matching: 16 kHz audio through a voice detector in 10 ms steps, one best shift for the file at each usual frame rate, then a dynamic-programming pass in which slow drift is cheap and a jump must earn its place. Nothing is applied under a confidence of 35.

## Ratings
`library.rs` decides in SQL who may see an entry, so no request can return what the viewer shouldn't have. `catalog.rs` runs on the host, caches answers, merges duplicates and keeps working from the cache when a service is down. A title that no service knows can still be logged by hand.

## Migrations
`crates/server/src/db.rs` holds an ordered list. Each runs once, in a transaction, when the host starts, and `user_version` records how far it got. 1: accounts and rooms. 2: ratings and catalog. 3: subtitle timing. The later ones are described where they stand. Tests upgrade a filled older database and compare the rows. Going back to an older version isn't supported, so back up `data/server` first if you might.

## Data on disk
`%LOCALAPPDATA%\app.afterlight.cinema`: `data/local.db`, `data/server/server.db` (host only), certificates and keys, `data/ai` (models), `cache`, `logs` (7 days). Uninstalling leaves it unless you ask otherwise.
