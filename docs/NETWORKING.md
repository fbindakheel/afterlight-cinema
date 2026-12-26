# Networking
| Port (TCP) | Purpose | Open when |
|---|---|---|
| 47800 | Rooms, chat, sync, relay | This PC is hosting. On 127.0.0.1, and on each network you opened |
| 47801 | Films you shared | You're signed in to a host and share something. On the same networks |
| 11434, 127.0.0.1 or ::1 only | Afterlight → Ollama, for translation | While translating or testing, and when *Settings*, *Subtitles* is open. Ollama opens this port, not Afterlight |
| random, 127.0.0.1 only | Player ↔ transfer | Always; needs a per-run secret |
Voice uses UDP chosen by WebRTC.

**Which networks are open.** None, until you choose in *Settings*, *Security*. Tailscale opens by itself, but only after `tailscale status` confirms that the address belongs to it, because phone networks use the same range. A home network is opened by the identity Windows gives it together with its address range, so a café with the same numbers stays closed. When Windows reports that an address came or went, that identity is asked for again. The internet has a switch of its own. Each address is listened on separately, and a connection from outside the opened network is dropped before any encryption. If Windows or Tailscale doesn't answer, the door stays shut.

**Versions.** Every request and answer carries `x-afterlight-wire`. Host and file server refuse older apps with a sentence they can show, and the app asks a host for its edition before it sends a name, password or sign-in.

**A server on its own** (`afterlight-server`) listens on 127.0.0.1 unless told otherwise. With `tailscale` it listens on each Tailscale address of the PC, IPv4 and IPv6, looks for changes, and accepts only 100.64.0.0/10 and fd7a:115c:a1e0::/48. A Tailscale address opens the way to the sign-in and nothing more. Whoever runs the program can ask it things through its standard input; there is no such way over the network.

**Joining by address.** The app first fetches the certificate and asks for the edition, without any name or sign-in. A new fingerprint is confirmed by the person or by the invitation, kept with the address, and pinned for every connection after that. A different one is refused.

**Closing** a network, or narrowing it, ends the connections that no longer belong there, live ones included.

**Finding a path.** An invitation lists only addresses that are open. All are tried at the same time, and only the PC with the pinned certificate counts. Once one has answered, the others get 0.06 to 1.2 s more, so a dead address costs nobody time.

**Choosing.** Home network first. Among the rest, a path measured at least 30 % faster wins; otherwise the shorter round trip, with a handicap for recent failures and a small preference for Tailscale, because nothing is then open to the internet. "Public" is never preferred for its name. When two kinds of path are left and neither has been measured in the last half hour, a transfer of at most 1 MB or 2 s over each decides.

**Staying.** The path in use has a head start, so nobody hops for a few milliseconds. Afterlight looks again when the network changes, when the round trip stays several times worse than usual, when a stream can't keep up with its film (at most every three minutes), and after every drop. Room, position and finished pieces of a download survive the change.

**New addresses.** The host tells connected friends when its addresses change. They are kept beside the old ones, and the certificate still has to match.

**Files** go straight between the two PCs by the same rules, or through the host when that isn't possible. The host then passes pieces on from memory, at most 72 MB for everyone together, and writes nothing to disk. With a PC shared in Tailscale only the friend can open connections, which is exactly what fetching from the host needs.

**Tailscale.** The app runs `tailscale status --json`, at most every few seconds and only when needed, to learn whether it is connected and whether the host is reached directly. If that says nothing, the app says nothing. Addresses in 100.64.0.0/10 and fd7a:115c:a1e0::/48 count as Tailscale. No Tailscale account data is read or stored.

**Measuring.** The first 4 MB of a film are timed when the choice is shown, and kept, so nothing is fetched twice. The *Test* button moves at most 4 MB from the host, at most once every ten seconds. Packet loss isn't visible to an app over TCP; the round trip, its unevenness and the number of drops are shown instead.

**Order on the way out.** Every request says how urgent it is, by how many seconds of film the player still has: under 10, under 30, or more. While something more urgent is going out, the rest gets about 1 Mbps, enough to keep connections alive. The home network is exempt.

**NAT.** Afterlight never asks a router to open anything; UPnP was removed in 0.6. There is no hole punching of our own; Tailscale does that well. IPv6 works like any other public address, and is closed like one.

**Outside services contacted**
| Service | When | What it learns |
|---|---|---|
| `stun.cloudflare.com` | You join voice. Can be cleared in Settings | Your public address, no audio |
| `api.themoviedb.org`, `kitsu.app` | Someone uses Ratings. Only the host's PC asks | Titles looked up, the host's address |
| `image.tmdb.org`, `media.kitsu.app` | Posters appear on your screen | Your address and which picture |
| `www.themoviedb.org` | You open *Settings*, *Ratings* or *About*, which show their logo | Your address |
| `api.github.com`, `github.com` | Afterlight looks for a new version, as often as you chose and when you ask; it downloads one only as you chose in *Settings*. Can be turned off | Your address |
| `api.opensubtitles.com`, `api.subdl.com`, `dl.subdl.com` | You search for subtitles, and only with a key of your own | Your address and key; title, year, episode and languages; for OpenSubtitles also a checksum of the file |
| `tailscale.com`, `console.tailscale.com` | You press a link in the Tailscale guide. Opens in your browser | What any website learns |
| `go.microsoft.com` | The installer, if WebView2 is missing | Your address |
| `huggingface.co`, `pypi.org`, GitHub, `registry.ollama.ai` | You install a subtitle model | Your address |

Nothing else. Subtitle matching, speech recognition and translation happen on your PC.
