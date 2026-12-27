**Public beta.** Watch films together with friends, on your own PCs.

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.1-beta/Afterlight-Cinema-0.7.1-beta-setup.exe)
No GitHub account needed. [Portable version](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.1-beta/Afterlight-Cinema-0.7.1-beta-portable.zip) if you'd rather not install, or an [MSI](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.1-beta/Afterlight-Cinema-0.7.1-beta.msi) for managed PCs.

Windows will show *Windows protected your PC*, because the app isn't signed (a certificate costs money every year). Choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt`.

**Updating?** Run it over the old version; your data stays. Friends with 0.6 can still use rooms on your PC. A room server that is always on needs 0.7 on every PC.

## Security and privacy fixes

- The app and room server reject malformed and excessively large or complex JSON requests. Existing room connections use the same protocol.
- Diagnostic logging excludes dependency wire traces and omits raw upstream errors and private media names from the reviewed paths.
- The standalone server shows first-run credentials in an interactive terminal or through Server Hub. Scripts that deliberately capture setup credentials can opt in with `AFTERLIGHT_SETUP_STDOUT=1`.

For setup and upgrade instructions, see the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md#always-on-server-optional). See the [changelog](https://github.com/fbindakheel/afterlight-cinema/blob/main/CHANGELOG.md) for version history.

## Getting started
One person picks **Host from this PC**, creates a room and sends the invitation link. Everyone else clicks it, or picks **Join a friend**. In different homes, read the [hosting guide](https://github.com/fbindakheel/afterlight-cinema/blob/main/HOSTING_GUIDE.md) first.

Something wrong? [Tell us](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose).

<sub>`FFmpeg-and-libmpv-source.zip` is the source code of two bundled libraries, included as their license asks. You don't need it.</sub>
