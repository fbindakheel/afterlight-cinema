# Contributing
The project has **no license yet**, so by default nobody but its owner may copy or redistribute it. Ask the owner before starting work.

**Set up.** Follow *Build it* in the README. On Linux, the tests need `ffmpeg` and `libmpv2`. **Layout and reasons:** `docs/ARCHITECTURE.md`, `docs/DECISIONS.md`.

**Using a coding agent?** Have it read `AGENTS.md` first, then `TASKS.md`.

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

**Security checks** run on every change (`.github/workflows/security.yml`): known weaknesses in libraries, keys in the history, the workflows, Semgrep and CodeQL. `sudo python3 tests/attack.py` plays seven attackers against a copy in networks of its own. A release waits for all of them. When a finding is wrong, write why where the scanner reads it: `osv-scanner.toml`, `.gitleaks.toml` or `scripts/codeql_gate.py`, and in `SECURITY_AUDIT.md`. Never accept a true one.

**FFmpeg and libmpv.** `scripts/runtime.lock` holds the exact builds. When upstream has deleted them, or a flaw in them is fixed, run `bash scripts/fetch-runtime.sh --renew` and commit the lock file.

**Subtitle engine.** After changing its requirements, run `bash scripts/lock-worker.sh`, which writes the exact files and hashes the app installs.

**Rules**
- Permissions are decided on the server, never only in the interface. New actions need a test as a non-member.
- Don't claim something works on hardware it wasn't run on. Put gaps in `KNOWN_ISSUES.md`.
- Never commit media, subtitles, databases, logs, keys or `.env` files. Test films come from `tests/make_media.py`.
- Nothing that requires a paid service.
- After changing dependencies, run `python3 scripts/notices.py` and check that no license conflicts.
- Credit people for what they did. Alhariri-1 suggested Ratings; keep that in the README, the app and future release notes.

**Languages.** Write interface text in English, inside `tr("...")`, or `tn(n, "{n} film", "{n} films")` when it counts something. `npm run locales` in `apps/desktop` lists what each language lacks.
To add a language: copy `src/locales/de.json` to a file named after its two-letter code, translate the right-hand sides, keep everything in `{braces}`, and add one line to `languages` in `src/lib/i18n.ts`. Each plural lists the forms its language needs. Then `npm test`, build, and `node tests/ui/languages.mjs /tmp/media /tmp/shots <code>`, which opens every page and reports what is cut off or still in English.

**Release.** Set the version in `Cargo.toml` and `apps/desktop/package.json`, update `CHANGELOG.md` and `docs/RELEASE_NOTES.md`, commit, then push a tag such as `v0.3.0-beta`. GitHub builds on Windows, installs the result, upgrades the previous release, holds a watch party, uninstalls it, and publishes only if all of that passes. It then downloads the files as a stranger would. The download links in the README name a version: change them too (the build stops if you forget). Tags with a hyphen become pre-releases.

**Invitations that are clickable in Discord, once, by the owner.** Discord only makes web addresses clickable, so `docs/join` holds a small page that opens the app. On GitHub, *Settings*, *Pages*, publish the `main` branch's `/docs` folder; then, under *Settings*, *Secrets and variables*, *Actions*, *Variables*, add `AFTERLIGHT_JOIN_PAGE` with the page's address, ending in `/join/`. The next build offers *Copy web link*. Without it everything else works, and Discord friends paste the link.

**Signing updates, once, by the owner.** The app installs a new version by itself only if it was signed with the owner's key. Until this is done, it only says that a version is out.
1. On your own PC: `cd apps/desktop && npm ci && npx tauri signer generate -w "%USERPROFILE%\afterlight-update.key"`, and choose a password. Keep that file and the password somewhere safe, with a copy that isn't on this PC. If they are lost, everyone has to install the next version by hand once. If someone else gets them, they can make updates your friends' PCs accept.
2. On GitHub, *Settings*, *Secrets and variables*, *Actions*: under *Secrets*, add `AFTERLIGHT_SIGNING_KEY` with the contents of that file, and `AFTERLIGHT_SIGNING_PASSWORD`. Under *Variables*, add `AFTERLIGHT_UPDATE_KEY` with the contents of `afterlight-update.key.pub`.
3. Release as usual. The workflow signs the installers after all checks have passed and proves that the two halves match. Copies installed from that release on can update themselves; older ones need this version by hand.

Never put the private key in the repository, an issue, a chat or a log.
