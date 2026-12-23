**This is a beta.** Read *Known limits* before you plan an evening around it.

## New
**Ratings.** The new Ratings system was inspired by a community suggestion from @Alhariri-1. Thank you for helping improve Afterlight Cinema!

Keep a diary of films, series and anime, rate them from 1 to 10, write reviews, and see what friends thought. Anime works at once. For movies and TV the host adds a free TMDB key under *Settings*, *Ratings*.

**Subtitles that fit.** Drop a subtitle file onto a film. Afterlight listens to the speech, corrects the timing and gives the result to everyone in the room. Everybody still picks their own language, look and delay.

**Fixed.** The film showing behind the app, black flashes, slow page changes and stretched banners.

## Install
1. Download `Afterlight-Cinema-0.3.0-beta-setup.exe`, or the portable zip.
2. SmartScreen warns because the file isn't signed. Compare it with `SHA256SUMS.txt`, then choose **More info**, **Run anyway**.
3. Installing over an older version keeps your data. **The host should update first**, then everyone else.

## Host and invite
One person picks *Host from this PC*, creates a room and sends the invitation link. Their PC must stay on. Friends in other homes need a free private network such as Tailscale, or an opened port: see `HOSTING_GUIDE.md`.

## Known limits
- Tested with several copies of the app on one machine and on a real Windows screen, **not** yet between PCs in different homes.
- The film showing behind the app was fixed from a user's recording. It never appeared on the test machine, so confirmation from that PC is still needed.
- TMDB was tested against a stand-in, not the live service. Gemma 4 works on the owner's PC but is too slow without a graphics card.
- Subtitle matching was measured on films assembled from recorded speech, not on commercial films.
- No automatic updates. HDR, hardware decoding and real microphones have not been checked by us.
