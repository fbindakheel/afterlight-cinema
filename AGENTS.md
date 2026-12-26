# Afterlight Cinema: guide for coding agents

Read this first, then `TASKS.md` for what is left to do and what the owner has decided, then only the files your task touches. `README.md` is for users. The code wins over any document: if they disagree, say so and fix the document.

## What it is
A private Windows app for watching films with friends. One person's PC hosts; friends join with an invitation. No cloud and no running costs. The app does synchronized playback, streaming and downloads between PCs, chat, voice, ratings, and Arabic and English subtitles made on the user's own PC.

Rust engine and server, Tauri 2 shell, React and TypeScript interface, libmpv for video, SQLite for storage. The version is in `Cargo.toml`; what changed is in `CHANGELOG.md`.

## Where things are
| Path | What |
|---|---|
| `apps/desktop/src` | Interface. Pages in `features/`, shared parts in `components/`, engine calls in `lib/bridge.ts` |
| `apps/desktop/src-tauri` | Thin Windows shell: IPC, the window, the video surface |
| `crates/engine` | Everything on a user's PC. `lib.rs` dispatches calls; `session` playback, `transfer` streaming and downloads, `quality` smaller versions, `paths` and `net` connections, `check` own-copy comparison, `subgen`, `ollama`, `subs`, `timing`, `subshare`, `find` subtitles; `live` making them piece by piece; `intro` openings and credits; `doors` which networks may come in; `tools` starting other programs with limits, on Windows inside `container` |
| `crates/server` | The host: accounts, rooms, permissions, chat, ratings. Calls in `rpc.rs`, sign-ins and host controls in `account.rs`, who may connect in `gate.rs`, evenings in `together.rs`, the year in `wrapped.rs`, migrations in `db.rs`. On its own as `afterlight-server`: `main.rs`, `private.rs` Tailscale only, `claim.rs` the setup code, `admin.rs` what 123 Server Hub may ask |
| `crates/protocol` | Types sent over the network. `cargo test` regenerates `packages/shared-types`; never edit those by hand |
| `crates/synchronization` | Pure timing maths, no I/O |
| `crates/devbridge` | Test harness: the real engine over local HTTP, so the interface runs in a browser. Never shipped |
| `services/subtitle-worker` | Python worker for speech recognition and translation |

**How a call travels:** the interface uses `rpc()` for its own engine and `api()` for the room host. Both go to `Engine::dispatch`, and `api` carries on to `crates/server/src/rpc.rs`. Changes come back as events (`EngineEvent` in `bridge.ts`).

**Read before changing:**
- Playback, transfers or storage: `docs/ARCHITECTURE.md`
- Connections: `docs/NETWORKING.md`
- Anything visible: `docs/DESIGN_SYSTEM.md`
- Before proposing a new approach: `docs/DECISIONS.md`. Many ideas were already tried or rejected there, with reasons.
- Before reporting a bug or a missing feature: `KNOWN_ISSUES.md`
- Accounts, networks, files from others: `SECURITY_AUDIT.md`

## Run it
Linux needs `ffmpeg`, `libmpv2`, Node 22 and stable Rust. To use the interface in a browser at `http://127.0.0.1:7400`:
```
(cd apps/desktop && npm ci && npm run build)
cargo run -p afterlight-devbridge -- 7400 /tmp/person-a apps/desktop/dist
```
For a second person, use another port and another profile folder, and give that profile its own `host_port` and `peer_port` in settings. Never point a test at `%LOCALAPPDATA%\app.afterlight.cinema`: that is the owner's real data.

The MSI: add `--bundles nsis,msi` and a plain version number, as `.github/workflows/windows.yml` does. Its life is tested by `tests/windows_msi.mjs`, on Windows only.

Windows app: `bash scripts/fetch-runtime.sh`, then `cd apps/desktop && npm ci && npx tauri build`.

## Check it
```
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
cd apps/desktop && npx tsc --noEmit && npx oxlint --deny-warnings && npm test
```
Then the interface tests for what you touched. They need Linux with Google Chrome, a built interface and `cargo build -p afterlight-devbridge`. Make the test films with `python3 tests/make_media.py /tmp/media` (needs Pillow).

| Changed | Run |
|---|---|
| Any page | `node tests/ui/navigation.mjs /tmp/shots` |
| Sign-in, rooms, invitations, Security page | `node tests/ui/security.mjs /tmp/shots`, `node tests/ui/party.mjs /tmp/media /tmp/shots` |
| Anything a stranger, friend or film can reach | `sudo python3 tests/attack.py`, Linux only, about four minutes |
| Playback, streaming, downloads, rooms | `node tests/ui/watch.mjs /tmp/media /tmp/shots` |
| Smaller versions, hosting page | `node tests/ui/quality.mjs /tmp/shots` |
| Updates | `node tests/ui/update.mjs /tmp/shots` |
| Ratings | `node tests/ui/ratings.mjs /tmp/media /tmp/shots` |
| Watched together, Wrapped | `node tests/ui/together.mjs /tmp/media /tmp/shots` |
| Interface text or layout | `npm run locales`, `node tests/ui/languages.mjs /tmp/media /tmp/shots [language ...]` |
| The room server on its own, joining by address | `node tests/ui/address.mjs /tmp/shots`, `node tests/room_server.mjs target/debug/afterlight-server target/debug/afterlight-devbridge`; Linux only: `sudo python3 tests/tailscale_only.py`, `node tests/relay.mjs` |
| Events, or anything that asks the engine by itself | `node tests/ui/idle.mjs` |
| Invitation links | `node tests/ui/invite.mjs /tmp/shots` |
| The small window | `node tests/ui/pip.mjs /tmp/media /tmp/shots`; its looks only on Windows |
| Making subtitles | `node tests/ui/live.mjs /tmp/shots`; the worker: `python3 tests/subtitle_worker.py` with its packages |
| Openings and Skip buttons | `node tests/ui/skip.mjs /tmp/shots` |
| How programs are started, on Windows | `cargo test -p afterlight-engine --test boxed`, with `AFTERLIGHT_FFMPEG` naming the bundled `ffmpeg.exe` |
| Subtitles found online | `node tests/ui/find.mjs /tmp/media /tmp/shots` |
| Subtitles | `node tests/ui/subtitles.mjs` (its film: see `CONTRIBUTING.md`) |
| Translation | `node tests/ui/translator.mjs /tmp/shots`; with real models, `tests/translate_film.mjs` |

On Windows, run what you can and open a pull request: CI runs all of these. Report which checks you ran and which you didn't.

## Rules
**Never, unless the owner asks for it**
- Publish a release, push a tag, or push to `main`. Pushing a `v*` tag starts a release.
- Force-push, rewrite history, or delete branches, tags or releases.
- Choose a license, make the app cost money, or add cloud accounts, a paid service, telemetry, or a relay or TURN server.
- Create, ask for or handle the key that signs updates. Only the owner may hold it: see `CONTRIBUTING.md`.
- Bundle GPL or non-commercial components. Check the license of every new dependency, then run `python3 scripts/notices.py`.

**Never**
- Commit keys, passwords, `.env` files, private addresses, databases, logs, films, subtitles of private films, or AI models. The repository is public.
- Weaken or skip a test to make it pass, or claim something works on hardware it wasn't run on. Put gaps in `KNOWN_ISSUES.md`.
- Remove or reset users' data or settings.
- Remove the credit to `Alhariri-1`, who suggested Ratings, from the README, Settings → About or release notes.

**Always**
- Decide permissions on the server, never only in the interface. Test every new action as someone outside the room.
- Change the database only by adding a migration to the end of the list in `db.rs`. Never edit an old one: people have already run it.
- Remember that friends may run another version. New fields in `crates/protocol` need a default. Raise `WIRE` and `OLDEST` there only when older apps would be unsafe, since that shuts them out.
- FFmpeg and libmpv come from `scripts/runtime.lock`. Renew it with `scripts/fetch-runtime.sh --renew`, never by hand.
- Start other programs only through `tools.rs`, open addresses only through `doors.rs`, and never use text from the network in a path.
- Keep films off any path the user didn't agree to, and check received data against its hash before playing or saving it.
- Put interface text in `tr()` or `tn()`, and add it to every file in `apps/desktop/src/locales`. Use `ms`, `pe`, `start` and `end`, not left and right.
- Write interface text plainly: say what happened and what to do.

## Easy to break
- **The video window.** While the small window is open, it sits behind that one instead (`pip.rs`, `surface.rs`). libmpv draws in a separate window that shows through a transparent WebView. Styles that make a page's background transparent, or change when the player opens and closes, can show the desktop through the app or leave the film behind it.
- **Playback has one authority.** The server's anchor decides the position. Never send raw positions between players.
- **One transfer core** serves streaming, downloading and both at once. Don't add a second path, and don't hold its lock while scheduling.
- **libmpv is never unloaded** once loaded; unloading it crashed the app.

## Working on a task
1. Create a branch from `main`, one per task. If several agents work at once, give each its own branch and working copy.
2. Find the cause before changing code. For a bug, write the test that fails first.
3. Keep the change to what was asked. Mention other problems you find; don't fix them silently.
4. Update `TASKS.md` when a task's state changes, `CHANGELOG.md` when users will notice, and `docs/DECISIONS.md` when you make a choice others might question.
5. Finish with: what changed, which checks ran and their results, what is untested, and anything the owner must decide.

Releasing is described at the end of `CONTRIBUTING.md`.
