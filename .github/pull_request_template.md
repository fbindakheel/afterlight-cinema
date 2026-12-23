## What changes for the person using it

## How it was checked
- [ ] `cargo fmt --all --check`, `cargo clippy`, `cargo test`
- [ ] In `apps/desktop`: `npx tsc --noEmit`, `npx oxlint --deny-warnings`, `npm test`
- [ ] If it touches the player or the window: the **Windows build** workflow, and its screenshots looked at
- [ ] No secrets, private media, personal paths or room details in the diff or screenshots
- [ ] `CHANGELOG.md` and `KNOWN_ISSUES.md` updated if behavior changed
