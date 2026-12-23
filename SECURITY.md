# Security review (self-review, 23 December 2026; no outside audit)
**Data that leaves your PC:** files you share, to members of that room; your messages, profile and history, to the host's PC. The host can read everything in rooms they host. **This is not end-to-end encrypted**; it is encrypted in transit (TLS 1.2/1.3; voice DTLS-SRTP).

| Threat | Measure | Tested |
|---|---|---|
| Interception | Certificate pinned from the invitation | wrong fingerprint refused |
| Outsiders finding rooms | Identical "not available" for missing and forbidden | 11 calls as a non-member |
| Guessing file URLs | Address = content hash + signed ticket for that person and file, 10 min | forged, expired, wrong-file, traversal |
| Reading other files | Only explicitly shared files, by hash; no paths or listings; links in folders skipped | yes |
| Tampered source | Per-chunk and whole-file BLAKE3 | corrupted peer: rejected, refetched |
| Weak roles | Every action checked on the server; only owners change permissions | matrix test |
| Password theft | Argon2id; session tokens stored only as SHA-256; client side in Credential Manager | yes |
| Guessing | Rate limits per account, address and user; invitations expire and can be single-use | yes |
| Hostile names | Separators, reserved names, direction-override characters removed | yes |
| Malicious media | mpv: no config, scripts, yt-dlp or nested references; settings go through an allow-list | allow-list |
| Script injection | React escaping, strict CSP, raster-only images, bound SQL parameters | yes |
| Auto-running downloads | The app can only select a file in Explorer | by design |

**Residual risks.** FFmpeg and libmpv parse untrusted media in-process with your user rights: accept files from people you trust and keep the app updated. A removed member keeps files already downloaded and a ticket for up to 10 minutes. Whoever obtains an unexpired multi-use invitation can join. TLS keys and the ticket key are files readable by your Windows account.

**Dependencies.** `cargo audit` found two vulnerabilities (SQLite, curve25519); both were fixed by upgrading. None remain; four crates are marked unmaintained, three of them Linux-only. `npm audit`: none. Full output: `docs/AUDIT.txt`.
