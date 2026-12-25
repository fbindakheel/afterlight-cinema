**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.5.0-beta/Afterlight-Cinema-0.5.0-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.5.0-beta/Afterlight-Cinema-0.5.0-beta-portable.zip) if you'd rather not install, or an [MSI](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.5.0-beta/Afterlight-Cinema-0.5.0-beta.msi) for managed PCs.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. The host updates first, then everyone else.

## Fixed
- **The countdown is the same for everyone.** Before, a friend could still see it while the film was already running for the others, because each PC counted by its own clock.

## New
- **Smaller pictures for slow connections.** When a friend's line can't carry the original, your PC makes a smaller version for them while you watch. It follows their connection up and down, and each person can choose for themselves. *Settings*, *Hosting* shows who gets what.
- **Subtitles while they are being made.** Start watching at once: the scene you are at comes first, and every finished line appears for the whole room.
- **Subtitles found online**, on OpenSubtitles and SubDL, with a free key of your own.
- **Skip intro and Skip credits**, found by comparing the sound of a season's episodes. Nothing is skipped by itself, and your own times always win.
- **A small window** that floats over your other apps, with the film and its controls.
- **Invitations you can click.** Afterlight asks before it contacts anyone.
- **Watched together.** Every evening you shared, who was there and what each of you gave it.
- **Afterlight Wrapped.** Your year in numbers and pictures, made on your PC.
- **Eleven languages**, with Arabic from right to left.
- **News of new versions**, in *Settings*, *About*.
- **An MSI**, for people who manage PCs or prefer one.

## Better
- A host that can be reached from the internet is much harder to keep busy from outside.
- Afterlight gives memory back to Windows while it is minimized.
- Before an update changes your data, a copy stays beside it. The [guide](https://github.com/fbindakheel/afterlight-cinema#install) says how to go back.

Everything in detail: [changelog](https://github.com/fbindakheel/afterlight-cinema/blob/main/CHANGELOG.md).

## Credits
The Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema!

## What was checked
**Tested automatically on real Windows machines, on these exact files:** the installer without administrator rights, upgrading from 0.4.0 with everything kept, the MSI in all its ways, a friend joining and watching in step, sharing subtitles, ratings and their privacy, uninstalling, and the portable version.

**Tested with up to 16 separate copies of Afterlight on one Linux machine**, each in a network of its own with a limited line: never more than one frame apart in 95 of 100 looks, without stops. [Numbers](https://github.com/fbindakheel/afterlight-cinema/blob/main/docs/BENCHMARKS.md).

**Not proven yet, and where your help counts:**
- The countdown between real PCs in different homes. The fault was found and fixed with made-up wrong clocks.
- Smaller pictures made by NVIDIA, Intel and AMD cards, and from real HDR films.
- *Skip intro* on real series, and subtitles from the live OpenSubtitles and SubDL services.
- The translations. They were made with AI, and no native speaker has read them all.
- Real Tailscale connections, lines that lose data, long evenings and real microphones.

## Getting started
One person picks **Host from this PC**, creates a room and sends the invitation link. Everyone else clicks it, or picks **Join a friend**. In different homes, read the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md) first.

Something wrong? [Tell us](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose).

<sub>`FFmpeg-and-libmpv-source.zip` is the source code of two bundled libraries, included as their license asks. You don't need it.</sub>
