# Afterlight Cinema

A Windows app for watch parties with a small group of friends. Share a film into a private room, watch it in step with each other, talk while it plays, and get Arabic and English subtitles made on your own PC.

There is no company server, subscription, advertising or telemetry. One friend's PC holds the rooms, and films go straight from the person who has them.

> **Beta.** It works in automated tests, including on a real Windows screen, but has had little use between real PCs in different homes. What is unproven is listed in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

![A room](docs/screenshots/03-room.png)

| | |
|---|---|
| ![Ratings](docs/screenshots/30-ratings-discover.png) | ![A title page](docs/screenshots/31-title.png) |
| ![Statistics](docs/screenshots/32-statistics.png) | ![Subtitle timing](docs/screenshots/42-subtitle-timing.png) |

*Every film, poster and person shown is invented, and the artwork was drawn for these pictures. The player pictures come from the test setup, which has no video output, so the film itself is black.*

## What it does
- **Rooms.** Private and invitation-only, with owner, moderator and member roles, a queue, a shared watchlist, chat, reactions and voice.
- **Watching together.** Play, pause and seek reach everyone, and small drifts are corrected without jumps. Late arrivals land in the right place.
- **Original files.** Stream or download exactly what was shared. Every piece is verified, and downloads resume.
- **Subtitles.** Uses the ones in the file, imports yours, or creates Arabic and English from the speech. Files that are late, drifting or cut for another version can be matched to the film.
- **Ratings.** A diary of films, series and anime with 1 to 10 ratings, reviews, favorites, friends' opinions and statistics.

## Install
1. Get `Afterlight-Cinema-<version>-setup.exe`, from Releases or from the friend who hosts. There is also a portable zip that needs no installation.
2. Run it. Windows SmartScreen says *Windows protected your PC*, because the installer isn't signed (a signing certificate costs money). Compare the file with `SHA256SUMS.txt`, then choose **More info**, **Run anyway**.
3. Windows 10 or 11, 64-bit. The installer fetches Microsoft's WebView2 if it's missing.

There are no automatic updates: installing a newer version over the old one keeps your rooms, history and settings.

## Your first movie night
1. **The host** picks *Host from this PC* and allows Afterlight on private networks when Windows Firewall asks.
2. The host creates a room, presses *Invite* and sends the link.
3. **Everyone else** picks *Join a friend* and pastes the link.
4. Drop a film or a season's folder into the room, point at it and press play.

The host's PC has to be on while you use the rooms. Friends outside your home network need one more step, described in [HOSTING_GUIDE.md](HOSTING_GUIDE.md). It's free.

## Subtitles
| You have | What to do |
|---|---|
| Subtitles inside the film, or a file beside it | Nothing. They are found when you share it |
| A subtitle file | Drop it onto the film, or *Subtitles*, *Import*. SRT, ASS, SSA and VTT, in modern or older encodings |
| Nothing | *Settings*, *Subtitles*, install a speech model and a translator |

**Matching.** Afterlight listens to the film on your PC, finds the speech and lines the subtitles up with it. It handles a constant delay, a different frame rate, slow drift, a longer intro and a missing scene. When it isn't sure, it says so and changes nothing. Your file is never altered, and everything can be undone.

**Sharing.** Friends receive the subtitles themselves through the host, with the corrected timing. Each person still chooses their own language, look and small delay (`Z` and `X` while watching), and can keep a file to themselves.

**Translators** are optional and run on your PC:

| Model | Suits | State |
|---|---|---|
| Gemma 4 12B | 12 GB of GPU memory or more | Confirmed working by the owner on Windows 11. Too slow without a graphics card |
| Hy-MT2 7B | 8 GB | Translated sample lines in an automated test |
| MADLAD-400 3B | No strong GPU | Plainer, line by line |

Machine translation is not equal to professional subtitles. See [SUBTITLE_QUALITY.md](SUBTITLE_QUALITY.md).

## Ratings
Anime works at once. Movies and TV need a free key from [The Movie Database](https://www.themoviedb.org/settings/api), which **only the host** adds, under *Settings*, *Ratings*. It is kept in Windows Credential Manager on the host's PC and never sent to friends.

Each rating is visible to *only you*, *friends* (people who share a room with you, the default) or *everyone on this host*. The host's PC enforces it. Nothing is rated for you, and statistics count only what you recorded or watched.

This product uses the TMDB API but is not endorsed or certified by TMDB. Anime information comes from [Kitsu](https://kitsu.app).

## Cost
Nothing, with nothing to subscribe to. The limits are the host's electricity and upload speed.

## Privacy
Films, messages, ratings and history stay on the PCs of the people involved. The host can read what happens in their rooms: traffic is encrypted on the way, but not end to end. [NETWORKING.md](NETWORKING.md) lists every outside service the app contacts and when. Share only what you have the right to share.

## If something goes wrong
| Problem | Try |
|---|---|
| "Couldn't reach the host" | Is their Afterlight open? In different homes, see the hosting guide, then create a **new** invitation |
| Sound but no picture | *Settings*, *Transfers and performance*, *Open video in its own window* |
| Friends buffer | Ask them to download the film beforehand |
| Ratings shows only anime | The host hasn't added a TMDB key |
| "Not sure it fits" on a subtitle file | It's probably for another version. Adjust it under *Timing*, or try another file |
| Memory use | Most of it is Microsoft's WebView2, which draws the interface. *Low-resource mode* pauses background work |

## Build it
Windows needs Rust, Node 22 and the Visual Studio C++ Build Tools.
```
bash scripts/fetch-runtime.sh          # FFmpeg, libmpv and uv, with checksums
cd apps/desktop && npm ci && npx tauri build
```
To build the same installer on Linux see [docs/CROSS_BUILD.md](docs/CROSS_BUILD.md). Tests are described in [CONTRIBUTING.md](CONTRIBUTING.md), the design in [ARCHITECTURE.md](ARCHITECTURE.md) and [DECISIONS.md](DECISIONS.md).

## License
None has been chosen, so all rights stay with the owner. The libraries inside keep their own licenses: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt), and the `licenses` folder of the installed app.

## Acknowledgments & Community Contributions
Special thanks to [Alhariri-1](https://github.com/Alhariri-1) for suggesting the Ratings feature and helping shape the future of Afterlight Cinema.
