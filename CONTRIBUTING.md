# Contributing
The project has **no license yet**, so by default nobody but its owner may copy or redistribute it. Ask the owner before starting work.

**Set up.** Follow *Build it* in the README. On Linux, the tests need `ffmpeg` and `libmpv2`. **Layout and reasons:** `docs/ARCHITECTURE.md`, `docs/DECISIONS.md`.

**Using a coding agent?** Have it read `AGENTS.md` first.

**Before a pull request**, run what CI runs:
```
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
cd apps/desktop && npx tsc --noEmit && npx oxlint --deny-warnings && npm test
```
The interface tests drive separate copies of the real app in Chrome:
```
python3 tests/make_media.py /tmp/media && cargo build -p afterlight-devbridge && (cd apps/desktop && npm run build)
node tests/ui/party.mjs /tmp/media /tmp/shots        # a whole party
node tests/ui/ratings.mjs /tmp/media /tmp/shots      # ratings, privacy, window sizes
node tests/ui/navigation.mjs /tmp/shots              # page changes
node tests/ui/watch.mjs /tmp/media /tmp/shots        # four ways to watch
node tests/ui/quality.mjs /tmp/shots                 # smaller pictures for slow connections
python3 tests/make_speech_film.py <speech.wav> /tmp/sf && node tests/ui/subtitles.mjs /tmp/sf /tmp/shots
```

**Rules**
- Permissions are decided on the server, never only in the interface. New actions need a test as a non-member.
- Don't claim something works on hardware it wasn't run on. Put gaps in `KNOWN_ISSUES.md`.
- Never commit media, subtitles, databases, logs, keys or `.env` files. Test films come from `tests/make_media.py`.
- Nothing that requires a paid service.
- After changing dependencies, run `python3 scripts/notices.py` and check that no license conflicts.
- Credit people for what they did. Alhariri-1 suggested Ratings; keep that in the README, the app and future release notes.

**Release.** Set the version in `Cargo.toml` and `apps/desktop/package.json`, update `CHANGELOG.md` and `docs/RELEASE_NOTES.md`, commit, then push a tag such as `v0.3.0-beta`. GitHub builds on Windows, installs the result, upgrades the previous release, holds a watch party, uninstalls it, and publishes only if all of that passes. It then downloads the files as a stranger would. The download links in the README name a version: change them too (the build stops if you forget). Tags with a hyphen become pre-releases.
