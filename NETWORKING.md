# Networking
| Port (TCP) | Purpose | Open when |
|---|---|---|
| 47800 | Rooms, chat, sync, relay | This PC is hosting |
| 47801 | Files you shared | You're signed in to a host |
| random, 127.0.0.1 only | Player ↔ transfer | Always; needs a per-run secret |
Voice uses UDP chosen by WebRTC.

**Finding a route.** Invitations list the host's LAN, private-network, IPv6 and (if set) public addresses; the app tries all at once and accepts only the pinned certificate. For files it tries the source's addresses directly, then relays through the host's PC. Direct routes are rechecked every 10 minutes, relayed ones every minute.

**NAT.** *Open ports* asks the router by UPnP, only when pressed, then checks the router's outside address: a private or 100.64/10 address means CGNAT, and the app says so rather than pretending. There is no hole punching for files. Behind CGNAT use IPv6 or a private network.

**Third parties contacted.** `stun.cloudflare.com` when you join voice (learns your public address, no audio; can be cleared in Settings). `huggingface.co`, `pypi.org` and GitHub only when you install a subtitle model. Nothing else.
