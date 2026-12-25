# Security

## Reporting a problem
Please **don't open a public issue**. Use [Report a vulnerability](https://github.com/fbindakheel/afterlight-cinema/security/advisories/new), which only the owner can see. Say which version you have, what happens and how to repeat it, without real invitation links or passwords. This is a hobby project: expect an answer in days, not hours. Only the newest release gets fixes.

## How Afterlight is protected
**Data that leaves your PC:** films you share, to members of that room; your messages, profile and history, to the host's PC. The host can read everything in rooms they host. **This is not end-to-end encrypted**; it is encrypted in transit (TLS 1.2/1.3; voice DTLS-SRTP).

- **Two-step sign-in** is there for everyone, optional and recommended, above all for hosts.
- **Closed by default.** Other PCs reach yours only through networks you open by name in *Settings*, *Security*. Afterlight never changes your router or Windows Firewall.
- **A link isn't enough.** Someone who runs the room lets each new person in, and can remove and ban.
- **Friends reach only what you shared** in that room, by an id and a ticket that is void as soon as they are removed.
- **Host controls work only on the host's own PC**, whatever password or sign-in somebody has.
- **FFmpeg and the subtitle engine run in a closed box** on Windows, without network and without your files. The player itself is not in one.
- **Sign-ins end**: after 30 days, 14 unused, or as soon as a copied one is noticed.
- **Only versions with these protections connect** to each other.
- **Emergency stop** in *Settings*, *Security* closes everything at once.

## Read next
- [SECURITY_AUDIT.md](SECURITY_AUDIT.md): what was found and fixed, how it was tested, what is left, safe hosting, and what to do when something is wrong.
- [docs/NETWORKING.md](docs/NETWORKING.md): every port and every outside service.

**Residual risks, in short.** A flaw in the decoder inside libmpv would run with your rights, so accept films from people you trust and keep the app updated. A finished download can't be recalled. Whoever holds a password can sign in unless two-step sign-in is on. TLS keys and the ticket key are files readable by your Windows account. Updates only announce themselves until the owner has made a signing key.
