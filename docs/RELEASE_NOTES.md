**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-portable.zip) if you'd rather not install.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. The host updates first.

## New
- **Ratings.** The new Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema! Keep a diary of films, series and anime, rate them from 1 to 10, write reviews, and see what friends thought.
- **Subtitles that fit.** Drop a subtitle file onto a film. Afterlight listens to the speech and corrects delays, drift, frame rates, longer intros and missing scenes.
- **Shared subtitles.** Everyone in the room gets the corrected file, and still picks their own language, look and delay.
- **Two more translators**, running on your PC: Gemma 4 and Hy-MT2.

## Better
- Banners use sharp artwork at its own proportions.
- Film titles stay visible in small windows, and wide screens show more.
- Smaller playback buffers for films on your own disk.

## Fixed
- Black flashes when opening a page for the first time.
- The film showing behind the app after leaving the player.

## What was checked
**Tested automatically on real Windows machines, on these exact files:** installing without administrator rights, upgrading from 0.2.0 with the account, room, film, subtitles and messages kept, playing a film on screen, a second person joining and streaming, pause for everyone, matching and sharing subtitles, ratings and their privacy, uninstalling, and the portable version. No black frames in filmed page changes.

**Tested by the owner on Windows 11:** playback, and translating with Gemma 4.

**Not proven yet, and where your help counts:**
- Friends in different homes, long evenings, and real microphones.
- 4K, HDR and hardware decoding.
- Subtitle matching on commercial films. It was measured on films assembled from speech.
- Movies and TV in Ratings with the live TMDB service.
- The film showing behind the app: the cause is fixed and tested, but the fault itself never appeared on our test machines.
- PCs without WebView2, where the installer has to download it.

Memory is about 130 MB when idle and 260 MB while playing (private memory, all processes, on a test machine without a graphics card). Most of it is Microsoft's WebView2.

## Getting started
One person picks **Host from this PC**, creates a room and sends the invitation link. Everyone else picks **Join a friend**. In different homes, read the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md) first.

Something wrong? [Tell us](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose).

<sub>`FFmpeg-and-libmpv-source.zip` is the source code of two bundled libraries, included as their license asks. You don't need it.</sub>
