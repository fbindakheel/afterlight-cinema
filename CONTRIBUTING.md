# Contributing
The project has **no license yet**, so by default nobody but its owner may copy or redistribute it. Ask the owner before starting work.

**Set up.** Follow *Development* in the README. **Layout and reasons:** `ARCHITECTURE.md`, `DECISIONS.md`.

**Before a pull request**, run what CI runs:
```
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
cd apps/desktop && npx tsc --noEmit && npx oxlint --deny-warnings && npm test
```
Changes to what people see should also pass `node tests/ui/party.mjs <media dir> <screenshot dir>`.

**Rules**
- Permissions are decided on the server, never only in the interface. New actions need a test as a non-member.
- Don't claim something works on hardware it wasn't run on. Put gaps in `KNOWN_ISSUES.md`.
- Never commit media, subtitles, databases, logs, keys or `.env` files. Test films come from `tests/make_media.py`.
- Nothing that requires a paid service.

**Release.** Set the version in `Cargo.toml` and `apps/desktop/package.json`, update `CHANGELOG.md` and `docs/RELEASE_NOTES.md`, commit, then push a tag such as `v0.2.0-beta`. GitHub builds on Windows, installs the result, plays a film, and publishes only if that passes. Tags with a hyphen become pre-releases.
