# Known issues and gaps

## Unverified on real hardware
Built and tested on Linux, with Windows binaries run under Wine. WebView2, D3D11 video output, hardware decoding, HDR, real microphones, CUDA and router port mapping have **not** been exercised. No codec or HDR mode is claimed as validated beyond H.264/AAC in MKV and MP4.

## Missing from the brief
- §18 media compression.
- §14 TMDB/AniList metadata and artwork. Titles come from file names and can be edited; thumbnails come from the video.
- §9 OpenSubtitles or other online providers (needs the owner's API key and account).
- Progressive subtitles while recognition is still running; subtitles appear when a track is complete.
- GPU memory limits for models. Low-resource mode stops them entirely instead.
- §15 automatic intro detection. Manual markers and a Skip button exist.
- §16 favorite genres, group ratings history and a designed yearly recap.
- §11 picture-in-picture. A bar keeps controls while you browse; the picture is hidden meanwhile.
- MSI installer (requires building on Windows).
- `afterlight://` links must be pasted; clicking one does nothing yet.
- Push-to-talk works only while Afterlight is the active window.
- The interface is in English. Arabic content is laid out correctly throughout.

## Limits to know about
- Rooms are available only while the host's PC and Afterlight are on. There is one host per set of rooms; the *playback host* role migrates, the server doesn't.
- Voice is a mesh: each person sends to every other. Comfortable to about 8 talkers; beyond that a media server would be needed.
- Dual-language mode shows styled ASS tracks as plain text; single-language mode keeps their full styling.
- Built-in picture subtitles (PGS, VobSub) play but can't be translated.
- Replacing or editing a shared file makes it unavailable until shared again. That is deliberate.
- The installer is unsigned, so SmartScreen warns.
