**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.6.0-beta/Afterlight-Cinema-0.6.0-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.6.0-beta/Afterlight-Cinema-0.6.0-beta-portable.zip) if you'd rather not install, or an [MSI](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.6.0-beta/Afterlight-Cinema-0.6.0-beta.msi) for managed PCs.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. **Everyone in your group needs this version, the host first.** It doesn't connect to older ones.

## If you host, after updating
1. **Tailscale** opens by itself and is the recommended way. Friends in your own home need you to turn on your home network in *Settings*, *Security*.
2. Turn on **two-step sign-in** on the same page. It is optional and recommended, and works with any free authenticator app. Keep the recovery codes somewhere safe.
3. Someone new now waits at the door until you let them in.
4. If friends can't reach you, look in *Windows Security*, *Firewall & network protection*, *Allow an app through firewall*. What you answered there for an older version still counts.

## New
- **Settings, Security.** Who can reach your PC, who is signed in and where, and what happened lately, on one page.
- **Emergency stop.** One button ends hosting, closes everything and voids every sign-in and invitation. Rooms and films stay.
- **Two-step sign-in**, optional and recommended.
- **You decide who comes in**, and can ban people. Removing someone works at once.
- **Your PC is closed** to other PCs until you open a network by name. Afterlight never touches your router or Windows Firewall.

## Better
- Every invitation ends, after a week unless you choose otherwise.
- Sharing a folder shares the films, music and pictures in it, nothing else.
- On Windows, the programs that prepare films and make subtitles run in a closed box without network and without your files, at the same speed.
- Everything that is bundled is an exact version, held to a checksum.
- Many smaller protections. The details are in the [security audit](https://github.com/fbindakheel/afterlight-cinema/blob/main/SECURITY_AUDIT.md), with what is still open.

Everything else: [changelog](https://github.com/fbindakheel/afterlight-cinema/blob/main/CHANGELOG.md). To go back, install 0.5.0-beta again; the [guide](https://github.com/fbindakheel/afterlight-cinema#install) says how to bring its data back.

## Credits
The Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema!

## What was checked
**Tested automatically on Windows 11, with this version's code:** the installer without administrator rights, upgrading from 0.5.0-beta with everything kept, the MSI in all its ways, watching and sharing subtitles with a second copy on the same PC, uninstalling, and the portable version.

**Tested with up to 16 separate copies of Afterlight on one Linux machine**, each in a network of its own with a limited line: never more than one frame apart in 95 of 100 looks, without stops. [Numbers](https://github.com/fbindakheel/afterlight-cinema/blob/main/docs/BENCHMARKS.md).

**Not proven yet, and where your help counts:**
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
