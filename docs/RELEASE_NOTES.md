**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.5.0-beta/Afterlight-Cinema-0.5.0-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.5.0-beta/Afterlight-Cinema-0.5.0-beta-portable.zip) if you'd rather not install.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. The host updates first.

## New
- **Choose how to watch.** Stream now, download first, download while watching, or use a copy you already have. Everyone in the room can pick differently and stays together.
- **Your own copy, checked.** Afterlight compares your file with the host's, by content or by sound. Another cut or episode is refused, and a copy that starts earlier or later is lined up.
- **A waiting room.** See who is choosing, downloading or ready. The film starts by itself when everyone is, with a countdown.
- **The host decides.** Allow each download, pause or stop it, and turn ways to watch on or off for each room.
- **Films on this PC.** What you downloaded plays without the host, with its subtitles, from where you stopped.
- **The best connection, chosen for you.** All ways to the host are tried at once, home network first. If one fails, Afterlight moves to another and the film carries on.
- **Measured, not guessed.** Your real speed to the film, what the film needs, and a suggestion. *Settings*, *Hosting* shows how each friend is connected and what your PC is sending.
- **Tailscale made simple.** Afterlight sees whether it's connected, and shows the steps for friends in other homes.

## Better
- Streams go ahead of downloads on the host's connection, by what is about to appear on screen.
- Streaming works even when the disk has little room, and clears up after itself.
- A film you streamed to the end is kept without downloading it again.
- Limits per friend. Friends at home aren't limited.
- Public addresses, IPv6 included, go into invitations only if you say so.

## Fixed
- Pressing Download on a film you were streaming could freeze transfers.
- Closing the player could crash the app.

## Credits
The Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema!

## What was checked
**Tested automatically on real Windows machines, on these exact files:** installing without administrator rights, upgrading from 0.3.0 with the account, room, film, subtitles and messages kept, a friend joining and choosing how to watch, playing together, pause for everyone, matching and sharing subtitles, ratings and their privacy, uninstalling, and the portable version.

**Tested with 20 separate copies of Afterlight on one Linux machine**, each in a network of its own with a limited line: all four ways at once, picking the right path, suggestions, and streams running smoothly beside downloads. [Numbers](https://github.com/fbindakheel/afterlight-cinema/blob/main/docs/BENCHMARKS.md).

**Not proven yet, and where your help counts:**
- Friends in different homes, and real Tailscale connections, direct or relayed. In our tests its addresses were used, but not Tailscale itself.
- 4K and HDR pictures and hardware decoding. Only their data rate was tested.
- Long evenings and real microphones.
- Your own copies of commercial films, and subtitle matching on them.
- Movies and TV in Ratings with the live TMDB service.

## Getting started
One person picks **Host from this PC**, creates a room and sends the invitation link. Everyone else picks **Join a friend**. **The host should update first, then everyone else.** In rooms made before this version, downloads don't need the host's yes until you turn that on. In different homes, read the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md) first.

Something wrong? [Tell us](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose).

<sub>`FFmpeg-and-libmpv-source.zip` is the source code of two bundled libraries, included as their license asks. You don't need it.</sub>
