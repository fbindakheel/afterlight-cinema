# Networking
| Port (TCP) | Purpose | Open when |
|---|---|---|
| 47800 | Rooms, chat, sync, relay | This PC is hosting |
| 47801 | Files you shared | You're signed in to a host |
| random, 127.0.0.1 only | Player ↔ transfer | Always; needs a per-run secret |
Voice uses UDP chosen by WebRTC.

**Finding a route.** Invitations list the host's LAN, private-network, IPv6 and (if set) public addresses; the app tries all at once and accepts only the pinned certificate. For files it tries the source's addresses directly, then relays through the host's PC. Direct routes are rechecked every 10 minutes, relayed ones every minute.

**NAT.** *Open ports* asks the router by UPnP, only when pressed, then checks the router's outside address: a private or 100.64/10 address means CGNAT, and the app says so rather than pretending. There is no hole punching for files. Behind CGNAT use IPv6 or a private network.

**Outside services contacted**
| Service | When | What it learns |
|---|---|---|
| `stun.cloudflare.com` | You join voice. Can be cleared in Settings | Your public address, no audio |
| `api.themoviedb.org`, `kitsu.app` | Someone uses Ratings. Only the host's PC asks | Titles looked up, the host's address |
| `image.tmdb.org`, `media.kitsu.app` | Posters appear on your screen | Your address and which picture |
| `www.themoviedb.org` | You open *Settings*, *Ratings* or *About*, which show their logo | Your address |
| `go.microsoft.com` | The installer, if WebView2 is missing | Your address |
| `huggingface.co`, `pypi.org`, GitHub, `registry.ollama.ai` | You install a subtitle model | Your address |

Nothing else. Subtitle matching, speech recognition and translation happen on your PC.
