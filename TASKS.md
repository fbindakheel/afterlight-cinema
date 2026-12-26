# Tasks
What is left to do, for whoever continues the work, person or AI model. Read [AGENTS.md](AGENTS.md) first: its rules apply to everything here.

**State as of 26 December 2026, 13:45 UTC.** GitHub wins over this page. Before starting, look at `main`, the open pull requests, the latest Actions runs and the releases page.

**Keep it current.** Say which task you take. Update its state in the pull request that finishes it, and take finished tasks off: `CHANGELOG.md` keeps the history. The repository is public, so no addresses, PC names, keys or private links here.

## Now
| | Task | State |
|---|---|---|
| 1 | Finish the 0.7.0-beta release | The page is published at `ec04c02`. GitHub is building and checking the files; the page had none yet |
| 2 | Test on two real PCs over Tailscale | Not started. Needs Fahad and task 1 |
| 3 | Review Dependabot's pull requests, 4 to 13 | Not started. Only after task 1 |

### 1. Finish 0.7.0-beta
The code is merged: pull requests 14, 15 and 16. Left to do:
1. Look at the *Windows build* run for the tag `v0.7.0-beta`. While it runs, wait: don't delete or publish the page again, and don't start or cancel runs for that tag.
2. If it failed, find the cause. If GitHub's machine was at fault, repeat only the failed jobs. If the app or a test was, fix it on a branch with a pull request. Never skip or weaken a test.
3. If the code had to change and the page still has no files, ask Fahad before merging, deleting the empty page and tag, and publishing again. If the page has files, delete nothing.
4. **Done when** the page has the installer, the portable version, the MSI, `afterlight-server-windows-x64.exe`, `afterlight-server-linux-x64` and `SHA256SUMS.txt`, and every download matches its checksum. 123 Server Hub looks for those two server names exactly.

If you may not create releases, give Fahad a prefilled `releases/new` link and say what to press.

### 2. Two real PCs
No version has been tried between two homes. [docs/TWO_PC_TEST.md](docs/TWO_PC_TEST.md) covers hosting in the app. It doesn't cover what 0.7 adds yet, so give Fahad short steps for these too:
- Run the always-on server, claim it, and join it by address and by Tailscale name.
- Check that the app shows the server's fingerprint on the first visit only.
- Stream directly and through the server, and use subtitles.
- Stop the server, start it again, restart its PC, and join again.

Fix each fault on its own branch. **Done when** Fahad has reported the results and *Not proven yet* in `KNOWN_ISSUES.md` says what is now proven.

### 3. Dependabot
Read each update's notes for breaking changes, and tell Fahad which are safe. Merge none without a yes.
- **4** (`upload-artifact`): *Page switching in a real browser* failed once, on "every click answered within 100 ms". That may be a slow machine, which isn't confirmed. Repeat it before judging.
- **12** (`minisign`): doesn't compile. A function called in the engine's `update` test now takes an argument. It touches update signatures, so read it closely, together with **10** (`minisign-verify`).

## Only Fahad can do
None of these blocks other work.
- Create the key that signs updates. Until then the app only announces new versions. Steps: `CONTRIBUTING.md`. Never ask for the key.
- Turn on the web page for invitation links. Steps: `CONTRIBUTING.md`.
- Try the live OpenSubtitles, SubDL and TMDB services, which need personal keys.
- Choose a license. There is none yet.

## Later, when Fahad asks
- Everything under *Not proven yet* and *Planned* in [KNOWN_ISSUES.md](KNOWN_ISSUES.md), such as Intel and AMD graphics cards, HDR, Windows 10, and translations read by native speakers.

## What Fahad has decided
Don't reopen these without a new reason. Technical choices are in [docs/DECISIONS.md](docs/DECISIONS.md).
- Merging, publishing and deleting each need Fahad's yes.
- Everything stays free: no paid services, cloud accounts or relay servers.
- Two-step sign-in is optional but recommended in the app, for hosts too. It is mandatory only for the owner of an always-on server.
- Never ask anyone to turn off Windows Firewall or Defender, and never open router ports automatically.
- 123 Server Hub is a separate, private project. Don't change or release it as part of work here.
- Older releases stay available.
- From the release after 0.7.0-beta on, Alhariri-1 is no longer credited in the README, the app or the release notes. Entries for older versions stay as they are.
- Report plainly, in simple English: what changed, which checks ran, what is untested, and what Fahad must do.
