# Security

## Reporting a problem
Please **don't open a public issue**. Use [Report a vulnerability](https://github.com/fbindakheel/afterlight-cinema/security/advisories/new), which only the owner can see. Say which version you have, what happens and how to repeat it, without real invitation links or passwords. This is a hobby project: expect an answer in days, not hours. Only the newest release gets fixes.

## Self-review, 25 December 2026 (no outside audit)
**Data that leaves your PC:** files you share, to members of that room; your messages, profile and history, to the host's PC. The host can read everything in rooms they host. **This is not end-to-end encrypted**; it is encrypted in transit (TLS 1.2/1.3; voice DTLS-SRTP).

| Threat | Measure | Tested |
|---|---|---|
| Interception | Certificate pinned from the invitation | wrong fingerprint refused |
| Outsiders finding rooms | Identical "not available" for missing and forbidden | 11 calls as a non-member |
| Guessing file URLs | Address = content hash + signed ticket for that person and file. 10 min for watching, 2 min and renewed for keeping a copy | forged, expired, wrong-file, traversal |
| Reading other files | Only explicitly shared files, by hash; no paths or listings; links in folders skipped | yes |
| Copies nobody agreed to | Asked, refused, paused and full are decided on the host for every ticket; older versions that can't say which they want get nothing in rooms that ask | yes, as member and as outsider |
| Open to the internet by accident | Public addresses are given out only after the host turns that on | yes |
| Wrong PC at a known address | Every path is checked against the pinned certificate; new addresses from the host change nothing about that | another host among the addresses |
| Learning where friends live | Friends see the kind of connection, delay and speed, never addresses | yes |
| Deleting files | Only films downloaded with Afterlight, after a question; your own files can't be deleted from the app | yes |
| Tampered source | Per-chunk and whole-file BLAKE3 | corrupted peer: rejected, refetched |
| Weak roles | Every action checked on the server; only owners change permissions | matrix test |
| Password theft | Argon2id; session tokens stored only as SHA-256; client side in Credential Manager | yes |
| Guessing | Rate limits per account, address and user; invitations expire and can be single-use | yes |
| Strangers wearing the host out | Without an account: 16 KB per question, nothing larger is read, an invitation is checked before the slow password work, at most three passwords at once, 60 tries in a row per address. Silent connections are closed | yes, 90 sign-ins at once while the owner keeps working |
| Members filling the host's disk | Limits on pictures, files, descriptions and connections per person | yes |
| "Films" that only point to other files | FFmpeg would follow such a list to another file in the same folder. Recognized by content and never opened by FFmpeg | yes, with a real list |
| Updates from someone else | Signed for one file and one version, checked again before starting; without the owner's key there is only a notice | yes: changed, unsigned, renamed, older |
| Smaller versions of films | Only from whoever shared the film, with a ticket, as a plain transport stream | yes |
| Records of evenings and Wrapped | Only for people who were there; each rating keeps its own setting | yes, as an outsider |
| Hostile names | Separators, reserved names, direction-override characters removed | yes |
| Malicious media | mpv: no config, scripts, yt-dlp or nested references; settings go through an allow-list | allow-list |
| Script injection | React escaping, strict CSP, raster-only images, bound SQL parameters | yes |
| Private ratings and reviews | Decided in SQL on the host, for every list, count and statistic | yes, three people |
| Hostile subtitle files | 8 MB limit, parsed as text, shown escaped, 40 tracks per film, rate limits; file paths are never sent | yes |
| Invitation links from strangers | Strictly checked for form and size, shown before anything is contacted, never logged, never run. Registered for this Windows user only | yes, hostile links included |
| Subtitles found online | Only when you search. Sent: title, year, episode, languages, and a checksum of the file to OpenSubtitles. Your key stays in Credential Manager. Only listed results can be fetched, 8 MB at most, archives are read in memory and their file names ignored | yes, against stand-ins |
| Catalog key | Only on the host, in Credential Manager, never in answers or logs | yes |
| Links to web pages | The app opens only addresses on a short list | yes |
| Auto-running downloads | The app can only select a file in Explorer | by design |

**Residual risks.** Many addresses together can still keep a host busy that is open to the internet; Tailscale avoids that. Someone in a room who already knows the fingerprint of a file can learn whether you share it there. FFmpeg and libmpv parse untrusted media in-process with your user rights: accept files from people you trust and keep the app updated. A removed member keeps files already downloaded and a ticket for up to 10 minutes. A changed app could keep what it was only allowed to stream; the permission to download is a rule between friends, not copy protection. Whoever obtains an unexpired multi-use invitation can join. TLS keys and the ticket key are files readable by your Windows account.

**Dependencies.** `cargo audit` found two vulnerabilities (SQLite, curve25519); both were fixed by upgrading. None remain; four crates are marked unmaintained, three of them Linux-only. `npm audit`: none. Both checks run on every change. Full output: `docs/AUDIT.txt`.
