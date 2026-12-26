**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-portable.zip) if you'd rather not install, or an [MSI](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta.msi) for managed PCs.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. Friends with 0.6 can still use rooms on your PC. A room server that is always on needs 0.7 on every PC.

## New: a server that is always on
- **Join by address.** Under *Join a friend*, paste an invitation or type an address such as `100.64.1.2:47800` or a Tailscale name.
- **You see who you connect to.** The first time, the app compares the server's fingerprint with the invitation, or shows it and asks you. If another server answers there later, it warns you and sends nothing.
- **Your servers are remembered.** One click joins again.
- **Clear messages** when Tailscale is off, the PC doesn't answer, a firewall may be in the way or a version doesn't fit.
- **The room server is in every release**, as one file for Windows (`afterlight-server-windows-x64.exe`) and one for Linux (`afterlight-server-linux-x64`). It can open on Tailscale only, and its owner needs two-step sign-in.
- **It passes films on** when two PCs can't reach each other, from memory and without keeping them. The player shows whether a film comes directly or through the server.

How to run one, by hand or with 123 Server Hub: [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md#always-on-server-optional).

Everything else: [changelog](https://github.com/fbindakheel/afterlight-cinema/blob/main/CHANGELOG.md). To go back, install 0.6.0-beta again; the [guide](https://github.com/fbindakheel/afterlight-cinema#install) says how to bring its data back.

## Credits
The Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema!

## What was checked
**Tested automatically with this version's code:** on Windows 11, installing without administrator rights, upgrading from 0.6.0-beta, the MSI, watching with a second copy on the same PC, uninstalling, the portable version, and the room server from first start to restart. On Linux, joining by address, another server at a known address, a Tailscale-only server attacked from other networks, and four people watching through the relay at once.

**Not proven yet, and where your help counts:**
- **An always-on server over real Tailscale between two PCs.** Tests used a stand-in with Tailscale's addresses.
- The countdown between real PCs in different homes. The fault was found and fixed with made-up wrong clocks.
- Smaller pictures made by Intel and AMD cards, and from real HDR films. NVIDIA was tried on one PC, an RTX 4080.
- *Skip intro* on real series, and subtitles from the live OpenSubtitles and SubDL services.
- The translations. They were made with AI, and no native speaker has read them all.
- Real Tailscale connections between homes, a real authenticator app, lines that lose data, long evenings and real microphones.
- Windows 10. The Windows tests of this version ran on Windows 11.

## Getting started
One person picks **Host from this PC**, creates a room and sends the invitation link. Everyone else clicks it, or picks **Join a friend**. In different homes, read the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md) first.

Something wrong? [Tell us](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose).

<sub>`FFmpeg-and-libmpv-source.zip` is the source code of two bundled libraries, included as their license asks. You don't need it.</sub>
