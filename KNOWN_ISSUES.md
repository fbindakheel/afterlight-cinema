# Known issues and gaps

## Not proven yet
- **Several real PCs.** Every party so far ran as separate copies on one machine, some with added delay.
- **The film showing behind the app.** Fixed from a user's recording, and an automated test on Windows proves the film's window is hidden outside the player. The fault never appeared on that test machine, so the user's PC has to confirm it.
- **GPU overlays** such as NVIDIA's, 4K films, HDR, hardware decoding, long sessions, real microphones and CUDA.
- **TMDB's live service.** Tested against a stand-in with the same answers. Kitsu is checked live.
- **Gemma 4 without a graphics card.** The owner confirmed it works on their PC. On a test machine without a GPU it ran out of time; use Hy-MT2 or MADLAD there.
- **Matching subtitles to a commercial film.** Measured on 45- and 100-minute films assembled from recorded speech. Loud music, singing or little dialogue will make it less sure.

## Missing from the brief
- §18 media compression.
- §9 OpenSubtitles or other online providers (needs the owner's API key and account).
- Progressive subtitles while recognition is still running; subtitles appear when a track is complete.
- GPU memory limits for models. Low-resource mode stops them entirely instead.
- §15 automatic intro detection. Manual markers and a Skip button exist.
- §16 favorite genres, group ratings history and a designed yearly recap.
- §11 picture-in-picture. A bar keeps controls while you browse; the picture is hidden meanwhile.
- MSI installer. Not validated, so not offered.
- Automatic updates.
- TMDB's approved logo beside its text notice, which its terms ask for. Add it from their *Logos & Attribution* page before sharing the app widely.
- `afterlight://` links must be pasted; clicking one does nothing yet.
- Push-to-talk works only while Afterlight is the active window.
- The interface is in English. Arabic content is laid out correctly throughout.

## Limits to know about
- Rooms are available only while the host's PC and Afterlight are on. There is one host per set of rooms; the *playback host* role migrates, the server doesn't.
- Voice is a mesh: each person sends to every other. Comfortable to about 8 talkers; beyond that a media server would be needed.
- Dual-language mode shows styled ASS tracks as plain text; single-language mode keeps their full styling.
- Built-in picture subtitles (PGS, VobSub) play but can't be translated.
- Replacing or editing a shared file makes it unavailable until shared again. That is deliberate.
- Matching needs the film on this PC or its owner online, and takes about 10 seconds for a full-length film.
- The installer is unsigned, so SmartScreen warns.
