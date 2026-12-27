# Security audit, 25 December 2026
Covers the change from 0.5.0-beta to 0.6.0-beta. An AI agent wrote and tested the fixes; a second one, which had not seen the work, then attacked the result by reading it, and what it found is fixed and listed below. **No outside person has audited Afterlight.** There is no score here, because no number would say more than the lists do.

**In short.** Before, hosting listened on every network the PC was on, a leaked link was enough to walk into a room, and a hostile host could write files on a guest's PC. Now everything is closed until it is opened by name, somebody has to let new people in, and what one friend's broken or stolen PC can do is limited and can be taken back. No critical or high finding is known to be open. The biggest remaining risk is a flaw in the software that decodes films: see [Worst cases](#worst-cases).

## Architecture and trust boundaries
| Part | Runs as | Trusts |
|---|---|---|
| Interface (React in WebView2) | its own sandboxed Edge processes | the engine's answers as data, never as HTML |
| Shell and engine (Rust, Tauri 2) | one process with your normal rights | nothing from the network until it is checked |
| Host server (axum, TLS) | inside the engine, only while hosting | a session per request; "the host's own PC" is proved by a secret made at every start |
| File server (axum, TLS) | inside the engine, only while something is shared | a ticket signed by the host |
| libmpv | **inside the engine's process** | see Limitations |
| FFmpeg, FFprobe | a process each, in a Windows AppContainer and a job | nothing; they get one open file and a list of formats |
| Subtitle worker (Python) | a process in an AppContainer of its own | text in, text out; reads only Afterlight's own folders |
| Ollama | a program of its own, not ours | text in, text out |

A boundary lies between: the internet and your networks; the network and the servers; one member and another; one room and another; **a guest and the host, in both directions**; a film and the programs that read it; GitHub and an installed copy.

## Attack surface
| Way in | Who can reach it | Guarded by |
|---|---|---|
| TCP 47800, rooms, calls, live connection, relay | this PC; other networks only when opened | network check before TLS, then a session and a permission for each call |
| TCP 47801, shared films | the same, only while something is shared | network check, then a ticket for one person, one film and named PCs |
| 127.0.0.1, random port, player | programs on this PC | a secret per run |
| 127.0.0.1:11434 | belongs to Ollama; Afterlight only calls it | refused if set to another computer |
| UDP for voice | people in the same call, chosen by WebView2 | DTLS-SRTP |
| `afterlight://` links | any website or chat | strict form, a question first |
| Films, pictures, subtitle files, archives | anyone in the room, and subtitle sites | known formats only, limits on size, memory and time |
| Calls from the interface to the engine | the app's own page | content security policy, no remote content, checked arguments |
| Settings, database, keys on disk | programs running as you | your Windows account; secrets in Credential Manager |
| Updates | GitHub | signature, version and name; without a key only a notice |
| Libraries, build machines | their makers | lock files with hashes, pinned actions, scans |

## Threat model
| Attacker | Wants | What stands in the way |
|---|---|---|
| Stranger on the internet | any way in | no port is open; if you open one: throttled sign-in, invitation, somebody at the door |
| Device on your network or in a café | the sign-in | closed until you open that network by name; Windows' own identity for it, not only its numbers |
| Another device in Tailscale | the same | its address opens the door to the sign-in and nothing more |
| Someone with an old or a changed app | to skip the new rules | versions before 0.6 are refused; a changed app meets the same checks on the server |
| Friend who means harm, or whose PC was taken over | files, other rooms, a crash | permissions on the server, opaque ids, tickets, limits per person, removal that works at once |
| Thief with a password | the account | two-step sign-in if turned on; host controls never work away from the host's PC |
| Thief with a session | the account | password asked again for anything lasting; it ends after a day for the host's account and 30 days for others, or as soon as both copies are used; visible and ended in *Security* |
| Whoever made a film or subtitle file | code on your PC | format list, a closed box for FFmpeg; not for libmpv |
| Hostile host | the guest's PC | nothing a host sends becomes a path, a program or an address to fetch |
| Library, build or update tampered with | everyone | hashes, scans, attestations, signatures; partly open, see Limitations |

## What was found
Severity follows the harm to a group of friends: *high* gives files or a way in, *medium* needs a leaked secret or a second mistake, *low* is a nuisance. Nothing was found that gave a stranger without an invitation control of a PC. Everything below is **fixed**; the last column names the test that keeps it so.

| # | Severity | What was wrong and what it meant | Fix | Test |
|---|---|---|---|---|
| 1 | High | A hostile host could put `../` in a film's fingerprint or a subtitle's format, and the guest's app used it in a file name: a file written anywhere the guest can write | Fingerprints are 64 hex digits or refused while reading; subtitles are `.srt` or `.ass` only | `hostile_host.rs` |
| 2 | High | A ticket named only the film. Someone removed could offer the same fingerprint in a room of their own and fetch the film from its real owner | Tickets name the PCs they are good for; who offers a film is kept per room | `rpc.rs`, `attack.py` |
| 3 | High | Both servers listened on every address of every adapter, VPNs and café Wi-Fi included, and the file server also on guests' PCs with nothing shared | 127.0.0.1 only; each other network opened by name | `doors.rs`, `attack.py` |
| 4 | High | Sharing a folder shared every file in it, documents too, and Afterlight's own data folder could be shared, with its keys | Only films, music and pictures; own folder, device paths and alternate streams refused | `share.rs` |
| 5 | Medium | *Open ports* asked the router by UPnP to open this PC to the internet | Removed, with its library | none left to test |
| 6 | Medium | Whoever held a link walked into the room, and a link for one person made any number of accounts | Somebody lets each person in; one account per place | `rpc.rs`, `security.mjs` |
| 7 | Medium | Someone removed could come back with any link. No bans | Bans; all refusals look alike | `rpc.rs`, `attack.py` |
| 8 | Medium | Signing out left the live connection and running transfers going; nobody could see or end sessions | A list, and ending one cuts all of it | `account.rs`, `attack.py` |
| 9 | Medium | A ticket for watching stayed good for 10 minutes after removal | Void at once, 2 minutes at most | `attack.py` |
| 10 | Medium | Guessing one account from many addresses was never slowed | Longer waits per network and per account, without locking the owner out | `account.rs` |
| 11 | Medium | The host's password alone gave host controls from anywhere; no second step existed | Those work only on the host's PC; two-step sign-in for everyone who wants it | `account.rs` |
| 12 | Medium | FFmpeg ran without limits on formats, addresses, time or memory. Playlists were recognized only by their first bytes | Format and protocol lists, time limits, Windows jobs, low integrity for readers | `tools.rs`, `player.rs` |
| 13 | Medium | The subtitle engine's packages and models were whatever was newest that day | Exact files with hashes, exact model versions with checksums | build and `worker.py` |
| 14 | Medium | Workflows used movable tags of actions, and caches could reach a release build | Commits pinned, no caches for releases, least rights, attestation | zizmor, Security workflow |
| 15 | Medium | One member could fill the host's disk | 1 GB per person | `rpc.rs` |
| 16 | Low | Windows tools and `libmpv` were looked up by name, so a planted file could be run instead | Full paths, own folder only | `tools.rs` |
| 17 | Low | Films from friends carried no mark for Windows | Marked like a browser's downloads | `media.rs` |
| 18 | Low | Invented names in failed sign-ins were remembered without bound. **Found by the attack test** | Address limit first | `attack.py` |
| 19 | Low | A member could flood another one's line with call signals. **Found by the attack test** | 32 KB each, 10 a second | `attack.py` |
| 20 | Low | Invitations could last forever, and every member saw all of them | 30 days at most; members see their own | `rpc.rs` |
| 21 | Low | Knowing a film's fingerprint told you whether a room had it elsewhere | Kept per room | `rpc.rs` |
| 22 | Low | Moving straight from an allowed network to another one that gives the same address could leave this PC open there. **Found in review** | Windows reports address changes, and the network is asked for again | `doors.rs`, on Windows |
| 23 | Low | A session ended in the same instant its connection opened stayed connected up to 30 s. **Found in review** | Checked again once registered | by reading |
| 24 | Low | A room with 50 people waiting used up the invitation of the 51st. **Found in review** | Checked first | by reading |

**Found by the separate reviewer in the new code**, never in a release. It found nothing critical or high. All are fixed.

| # | Severity | What was wrong | Fix | Test |
|---|---|---|---|---|
| 25 | Medium | Whoever exchanged a stolen sign-in twice wasn't noticed any more | Every exchanged one is remembered | `account.rs` |
| 26 | Medium | Closing or narrowing a network left live connections open | They are cut at once | `gate.rs`, `attack.py` |
| 27 | Medium | A live connection could outlast its session by sending anything but text | Everything that arrives is checked, and the end of a copied session closes it | `attack.py` |
| 28 | Medium | Messages didn't count towards the space one person has (15) | They do, and there is a limit on how fast | `rpc.rs` |
| 29 | Low | A stored sign-in was shown to a host before its version was known | Asked first | `doors.rs` |
| 30 | Low | Tickets without names, from old hosts, still counted (2) | Refused | `doors.rs` |
| 31 | Low | An open film could be handed to another program starting in the same instant, on Windows | One start at a time, from the first handle to the last | by reading |
| 32 | Low | Everything in the closed box shared one identity | Three: looking, making, subtitles | `boxed.rs` |
| 33 | Low | With a full disk the emergency stop gave up before closing anything | It closes first | by reading |
| 34 | Low | 20,000 invented names switched off the counting of wrong passwords | The least important ones make room | `account.rs` |
| 35 | Low | A release made from an earlier build could have been checked on another commit | Build, checks and tag have to be the same one | by reading |
| 36 | Low | A package was installed while the signing key was in reach | Installed before | by reading |

Found last, by the Windows tests on GitHub: closing a network was reported a moment before its port was shut. Nobody could come in, because the gate behind it closes first. Now Afterlight waits until the port is shut (`doors.rs`, test and code).

## Before and after
| | 0.5.0-beta | Now |
|---|---|---|
| Open to other PCs after *Host from this PC* | every network, IPv4 and IPv6 | nothing, or Tailscale once it confirms itself |
| Router | could be asked to open ports | never touched |
| Holding a link | you're in | you're at the door |
| Removed from a room | up to 10 more minutes, may return | cut at once, link or not |
| Stolen host password | host controls from anywhere | a normal member; none of the host controls |
| Seeing who is signed in, ending it | no | *Settings*, *Security* |
| Stopping everything | close the app | *Emergency Stop*, 4 ms in the test |
| FFmpeg | your rights, no limits | a closed box: no network, none of your files but the open film, no other programs; film formats only, limits on memory and time |
| A stolen sign-in | 60 days | 30 at most, one for the host's account away from home, and it gives itself away |
| An app or host without these protections | | refused |
| Checks before a release | tests | tests, five scanners, attack test, Windows limits |

## Controls
**IV** implemented and verified. **IN** implemented, not fully verified. **P** partial. **NO** not implemented. **NA** not applicable.

| Control | State | Notes |
|---|---|---|
| Private by default, interfaces opened by name, IPv4 and IPv6 | IV | every port scanned from three networks |
| Tailscale address alone proves nothing | IV | Tailscale must confirm its own address, then sign-in is needed |
| Works with real Tailscale | IN | simulated with its address range and status output; on a Windows PC running the real one, Afterlight recognized it. Two homes: [test with a friend](docs/TWO_PC_TEST.md) |
| No UPnP or NAT-PMP | IV | code and library removed |
| Fails closed | IV | no answer from Windows or Tailscale means closed |
| Refused before costly work | IV | before TLS |
| Hosting off means off | IV | |
| Works with the firewall on | IV | checked on GitHub's Windows PCs; streaming between two real PCs not |
| Own firewall rules, narrowly scoped | NO | needs an administrator. Windows asks once and makes the rule. Afterlight filters by network itself |
| Removing that rule on uninstall | NO | same reason; [remove it by hand](#settings-that-are-up-to-you) |
| Argon2id, salts, same answer and time for unknown names | IV | |
| Growing waits, limits per address and account | IV | |
| Sessions: random, stored hashed, expire, listed, ended | IV | 30 days, 14 unused, 1 for the host's account away from the host's PC |
| Sessions: exchanged twice a day, a copy ends both | IV | a copy that is used before the app exchanges its own works until then |
| Older versions can't connect, in either direction | IV | the version is what the other side says. It keeps old apps out, not a changed one |
| Closing a network ends what came through it | IV | |
| Two-step sign-in with recovery codes | IV | checked against RFC 6238's examples; no real phone app tried |
| Two-step sign-in required for hosts | NO | the owner decided that it is optional for everyone. It is recommended while setting up hosting and on the Security page. The host controls can't be used remotely at all |
| Account recovery | P | recovery codes, and the host can end sessions; there is no password reset |
| Secrets in Windows Credential Manager | P | sign-ins, API keys and the key that locks two-step secrets are. TLS and ticket keys are files only your account can read |
| Host approval, bans, invitations that end, single use, limits | IV | |
| Permission for every call on the server | IV | 94 calls tried without signing in, and as a member |
| Only shared files, by opaque id | IV | |
| Links and junctions, device paths, streams, network shares | P | links inside shared folders are skipped. A folder you choose on a network share is allowed on purpose |
| A file swapped after sharing | IV | fingerprint checked, sharing stops |
| FFmpeg, FFprobe in an AppContainer | IV | on Windows 11: no network, no files by path, no other programs, no way around it. NVENC works inside, at the same speed. Intel and AMD cards not tried |
| Subtitle worker in an AppContainer | IV | on Windows 11: CUDA works inside, at the same speed. It may start programs inside its box and has no limit on memory, since that depends on the model. Downloading a model runs outside, and reads no film |
| libmpv isolated | NO | looked into, not built: it draws into the app's window. [Decision 49](docs/DECISIONS.md) |
| Interface isolated | IV | WebView2's sandbox, strict content policy, frozen prototypes |
| Tickets: signed, short, revoked at once | IV | |
| Ranges, request sizes, connections and streams limited | IV | |
| Smaller versions limited | IV | two at once unless changed |
| Subtitle files and archives: size, bombs, scripts, broken text | IV | 31 damaged films and 5 hostile subtitles |
| Prompt injection in subtitles | P | the model has no tools and sees only lines of text; answers must fit the lines asked for. A film can still make its own translation wrong |
| Ollama only on this PC, not reachable by friends | IV | |
| SQL, scripts, shell, forged requests, foreign web pages | IV | bound parameters, no shell, the sign-in travels in a header, which web pages can't send |
| Overload | IV | flooded with 15,000 requests in 8 s the host answered its owner in 23 ms and grew by 1 MB |
| Many addresses at once on an internet-open host | P | limits per address and in total; it can be kept busy |
| Security page, Emergency Stop | IV | |
| Dependencies locked, scanned, listed in each release | IV | |
| Bundled FFmpeg and libmpv pinned | IV | one exact build of each, held to a checksum in the source. When upstream deletes it, building stops until a new one is written down |
| Actions pinned, least rights, no secrets for forks | IV | |
| Checksums | IV | |
| Attestation | IN | runs only on a real release |
| Updates: signature, right name and version, never older | IV | with test keys |
| Updates that install themselves | NO | off until the owner makes a key. Until then only a notice |
| Installer signed for Windows | NO | certificates cost money |
| History without secrets, 90 days, 5,000 entries | IV | searched for passwords and tokens |
| Telemetry | NA | none exists |

## Tools and exact results
| What | Result |
|---|---|
| `cargo test`, Linux | all pass: engine 53 and 16 suites of whole apps, server 41 and the strangers test, protocol 37, timing 4 |
| Interface unit tests | 34 pass; type check and lint clean |
| Interface tests in Chrome | 17 of 17: navigation, watch, quality, update, ratings, together, idle, invite, pip, live, skip, find, translator, security, party, subtitles, languages (88 pages in each language). *Watch* failed twice before that and had found a real fault: a friend who joined could land on Home. It is fixed, with a test of its own |
| `tests/attack.py` | 92 checks pass on the final code. First run: 2 real weaknesses (18, 19), fixed, repeated |
| Windows 11 PC with an RTX 4080, commit `3043218`. Two small changes came after it, to how ports close and how Windows' permission lists are read; GitHub's Windows machines test those | `cargo test`: 104 pass, 0 fail, 1 skipped because it could change a network setting. In Windows Sandbox, a fresh one each time: clean install 19 steps, upgrade from 0.5.0-beta 22, the app on the screen 21, the MSI 13, all pass. The upgrade and the app test first failed because of the tests: one counted firewall rules that Windows had made for 0.5.0-beta (0.6.0-beta adds none), one pressed a button after it had hidden itself. Both were corrected and repeated |
| Windows on GitHub | This version is merged only once the installer, MSI, upgrade and watch party pass there too: [runs](https://github.com/fbindakheel/afterlight-cinema/actions/workflows/windows.yml) |
| OSV-Scanner 2.8.1, on the final code | 0 known weaknesses; 3 unmaintained libraries accepted, below |
| cargo audit, npm audit | 0 weaknesses |
| Gitleaks 8.30.1, whole history | 0 secrets |
| zizmor 1.33.1 | 0 findings |
| Semgrep 1.190.0 | 6 findings at first, all changed or explained; 0 on the final code |
| CodeQL, four languages | 0 serious findings beyond the two below on `f2ab31d`. On the finished code it found five more: two reads of Windows' permission lists that were checked already and are now written so that they can't go wrong, and three in tests, changed. This version is merged only once it passes: [runs](https://github.com/fbindakheel/afterlight-cinema/actions/workflows/security.yml) |

OWASP ZAP and Trivy were not used: the server has no web pages to crawl, and there are no containers. `attack.py` does what ZAP would have done, with sign-ins.

**Speed and memory**, 0.5.0-beta against the final code, twice each in turn, same Linux PC with 4 virtual cores and no graphics card, optimized, two people on one PC:

| | 0.5.0-beta | 0.6.0-beta |
|---|---|---|
| Idle | 10 MB, 0 % of a core | 11 MB, under 0.1 % |
| Hosting two people | 36 MB, 0.1 % | 37 MB, 0.05 % |
| Answer from the host, middle and 95th percentile | 0.9 to 1.0 and 1.3 ms | 0.9 to 1.0 and 1.5 to 1.6 ms |
| Download of 1 GB, checked | 462 and 463 MB/s | 450 and 463 MB/s |
| Hosting and signed in after a restart | 107 ms | 158 ms |
| 1080p at 12 Mbps: processor, host and friend | 9 to 10 % and 9 % | 9 to 10 % and 8 to 9 % |
| 1080p: memory, host and friend | 158 and 183 to 188 MB | 155 and 166 to 200 MB |
| 1440p at 24 Mbps: processor | 15 to 16 % and 14 to 15 % | 15 to 16 % and 15 to 16 % |
| 1440p: memory | 193 to 198 and 328 to 334 MB | 199 and 313 to 337 MB |
| Ready after *Stream now* | 0.4 s | 0.2 to 0.4 s |
| Time between the two screens, buffering | 0 ms, none | 0 ms, none |

The player ran without a screen. **Graphics cards, the whole app's memory with WebView2 on a real PC, and real lines between homes were not measured.**

## Findings that are not weaknesses
| Finding | Why |
|---|---|
| CodeQL: unsafe deserialization, `lib.rs` | plain fields of fixed types; JSON can't create anything else |
| CodeQL: logging of private data, `find.rs` | the message of a failed test, with invented titles |
| Semgrep: script fetched and run, `translators.yml` | Ollama's own installer on a throwaway test machine, never part of a release |
| Gitleaks: a key | the public half of a pair used in a test |
| OSV: `zvariant`, `zvariant_derive`, `zbus_names` unmaintained | no weakness known, only in Linux builds, which nobody gets |

Accepted ones are written in the files the scanners read, each with its reason. Any new serious finding stops a release.

## Limitations
- **libmpv decodes films inside the app.** A flaw in a decoder gives an attacker your rights, not an administrator's.
- The closed box exists on Windows only. A flaw in Windows' own box, or in a graphics driver it talks to, would still get out.
- Two films being read at the same moment share a box, so a taken-over reader might reach the other one's.
- A host reads everything in the rooms they host. Not end-to-end encrypted.
- A finished download can't be taken back, and a changed app can keep what it streams.
- A stolen session works until it is noticed, ended or over, at most 30 days, except for host controls and account changes.
- **A host with only a password** is as safe as that password. Two-step sign-in is recommended, not required.
- A member can name addresses for their PC that others' apps then try once, with a TLS greeting only.
- Ollama's model tags can change upstream.
- Everyone in a group has to update together: 0.6 and older versions don't connect.
- `tailscale serve` or a port forward you set up yourself makes requests look as if they came from this PC. They still need a sign-in, and host controls stay closed.
- The history keeps 5,000 entries, so a long flood can push old ones out.
- If the key in Credential Manager is lost, two-step codes stop working on that host; recovery codes still do.
- **This work was public before the fixed version was out,** for some hours on 25 December 2026 and again while it was checked for the release. Anyone who read it then can know what 0.5.0-beta gets wrong.
- Not tried: two real homes over Tailscale, a real authenticator app, Intel and AMD cards, Windows 10, HDR, translations read by native speakers.

## Settings that are up to you
1. **Host and friends: update, all of you.** After the update other PCs can't reach yours until you choose who may, unless you use Tailscale.
2. *Settings*, *Security*: turn on **two-step sign-in**, and keep the recovery codes away from this PC.
3. Leave Windows Firewall on for all networks. When it asks, allow Afterlight on **private networks only**.
4. After uninstalling: *Windows Security*, *Firewall & network protection*, *Allow an app through firewall*, and remove Afterlight Cinema.
5. The owner: create the signing key described in `CONTRIBUTING.md`, protect `main`, and turn on GitHub's private vulnerability reports.

## Hosting safely
1. Use Tailscale and **share only this one PC**, never your whole network. Steps: [hosting guide](HOSTING_GUIDE.md).
2. Open a home network only if friends sit in it. Leave *The internet* closed.
3. Make one invitation per person, for one use. Let in only people you recognize.
4. Accept films and subtitle files only from people you trust, and keep Afterlight updated.
5. Look at *Security* now and then: who is signed in, and what was refused.

## If something is wrong
1. *Settings*, *Security*, **Stop everything now**. It ends hosting, closes every port, and voids every sign-in, invitation and ticket. Rooms and films stay.
2. If you think the PC itself was taken over, disconnect it from the network and run a full Microsoft Defender scan before anything else.
3. Change your password. Turn on two-step sign-in.
4. Start hosting again, block whoever it was under *People*, and send new invitations.
5. A friend's PC was taken over: block them, tell them to change passwords from another device, let them back in later.
6. Tell the owner privately: [SECURITY.md](SECURITY.md).

## Worst cases
What could still happen, most serious first.
1. **A film made to attack the decoder**, from a friend or their taken-over PC, using a flaw in libmpv that nobody has fixed. FFmpeg, which sees the film first, would keep it in its box; the player wouldn't. It could read, change or send your personal files with your rights. Windows would still ask before it became an administrator.
2. **A tampered library or build** reaches FFmpeg, libmpv or a package before its maker notices. Everyone who installs that version is affected. Checksums from the same place wouldn't show it.
3. **A friend's PC is taken over.** The attacker sees and downloads what that friend may, reads the chat, and pretends to be them, until you remove them. They don't reach other rooms, unshared files or host controls.
4. **The host's PC is taken over.** Everything in its rooms can be read, and everyone who streams gets what it sends. Guests' files stay out of reach, apart from the first case.
5. **The host opened Afterlight to the internet, and a flaw in it becomes known.** This is why it is closed by default.

# Added in 0.7.0-beta, 26 December 2026
Covers the server on its own, joining by address, and running it from 123 Server Hub. The same way of working: one AI agent wrote and tested it, another that hadn't seen the work read the changes and attacked them. **Still nobody from outside has audited it.**

| Attack | Result |
|---|---|
| Reaching a Tailscale-only server from another network, or with a made-up sender | Dropped before encryption. 600 silent connections cost it 16 MB |
| Guessing or reusing the setup code | Once, 30 minutes, 20 tries. It is in no log |
| Another server at a known address | Noticed by its certificate before a name or password is sent |
| Using the owner's account without a second step | Refused for everything but setting it up |
| Orders to the server from the network, or hidden in names and messages | There is no such address, and logs go to another output than answers |
| Filling the relay with viewers who don't read | Ended after about a minute, 22 MB for 24 of them |
| An app from before 0.7 | Refused with a sentence that says to update |

**Found by the second agent:** nothing critical or high. Making an invitation from the dashboard now also asks for password and code, as it suggested. **Not tried:** a real Tailscale network between two homes, and IPv6 where the test machine had none.

## 0.7.1-beta security changes

- CodeQL alert #5 traced the loopback development harness to the engine's typed argument decoder. The harness now checks the browser origin and HTTP host and bounds JSON before decoding. The shipped room API keeps its authentication and permission checks and also applies structural limits before dispatch.
- CodeQL alert #6 traced numerical scores from synthetic subtitle fixtures to a test assertion. The assertion now uses a fixed message. Production diagnostic output separately excludes dependency wire traces and omits private media names, raw subprocess output and upstream error details from the reviewed paths.
- Room settings changes are validated before any write and applied in one database transaction.
- Standalone first-run codes and links are shown in an interactive terminal. Capturing them from redirected stdout requires `AFTERLIGHT_SETUP_STDOUT=1`. Server Hub still retrieves setup information over its managed command channel.
- The two previous CodeQL gate exceptions for these files have been removed.
