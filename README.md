<div align="center">

<img src="docs/logo.png" width="112" alt="">

# Afterlight Cinema

**Watch films together, from anywhere, without giving anything to the cloud.**

Private watch parties for Windows: films in step, voice and chat, and Arabic and English subtitles made on your own PC.

[![Release](https://img.shields.io/github/v/release/fbindakheel/afterlight-cinema?include_prereleases&label=release&color=9a8cff)](https://github.com/fbindakheel/afterlight-cinema/releases)
[![Windows build](https://img.shields.io/github/actions/workflow/status/fbindakheel/afterlight-cinema/windows.yml?branch=main&label=windows%20build)](https://github.com/fbindakheel/afterlight-cinema/actions/workflows/windows.yml)
[![Tests](https://img.shields.io/github/actions/workflow/status/fbindakheel/afterlight-cinema/ci.yml?branch=main&label=tests)](https://github.com/fbindakheel/afterlight-cinema/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/fbindakheel/afterlight-cinema/total?color=9a8cff)](https://github.com/fbindakheel/afterlight-cinema/releases)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-setup.exe)

[Portable version, no installation](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-portable.zip) · [All releases and checksums](https://github.com/fbindakheel/afterlight-cinema/releases) · [Report a problem](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose)

</div>

![Four ways to watch the same film together](docs/screenshots/50-choose.png)

> **This is a beta.** It passes automated tests on real Windows machines, but has had little use between homes. [Known limitations](#known-limitations) says what is unproven.

## What it does

| | |
|---|---|
| **Private rooms** | Invitation only. Owner, moderator and member roles, a queue, a shared watchlist, chat, reactions and voice |
| **Together, to the moment** | Play, pause and seek reach everyone. Small drifts are corrected without a jump, and late arrivals land in the right place |
| **Four ways to watch** | Stream, download first, download while watching, or use your own copy. Mixed freely in one room |
| **The original file** | Exactly what was shared, with every piece verified. Only for a friend whose line can't carry it does your PC make a smaller picture, while you watch |
| **The best connection** | Tries every way to the host at once, measures it, suggests how to watch, and changes over when one fails |
| **Subtitles that fit** | Uses the ones in the film, imports yours and matches their timing to the speech, finds some online, or creates Arabic and English. New ones appear line by line while you watch |
| **Ratings** | A diary of films, series and anime, with ratings from 1 to 10, reviews, friends' opinions and statistics |
| **Your evenings** | What you watched together, when, with whom and what each of you gave it, and a recap of your year |
| **Small comforts** | *Skip intro* found by sound, a small window that floats over other apps, invitations you can click |
| **Eleven languages** | English, العربية, Español, Français, Deutsch, Türkçe, 日本語, 한국어, 简体中文, Português and Русский |
| **Yours** | No company server, subscription, advertising or telemetry. One friend's PC holds the rooms |

<table>
<tr><td><img src="docs/screenshots/03-room.png" alt="A room with shared films and chat"></td><td><img src="docs/screenshots/51-lobby.png" alt="Waiting until everyone is ready"></td></tr>
<tr><td><img src="docs/screenshots/30-ratings-discover.png" alt="Ratings"></td><td><img src="docs/screenshots/31-title.png" alt="A title page"></td></tr>
<tr><td><img src="docs/screenshots/61-together.png" alt="Evenings watched together"></td><td><img src="docs/screenshots/62-wrapped.png" alt="Afterlight Wrapped, a recap of the year"></td></tr>
<tr><td><img src="docs/screenshots/60-quality.png" alt="Choosing a picture quality in the player"></td><td><img src="docs/screenshots/42-subtitle-timing.png" alt="Subtitle timing"></td></tr>
</table>

<sub>Screenshots of the app with invented films, people and artwork. The pictures of the player come from a test setup without video output, so the film is black in them.</sub>

## Install

1. **[Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-setup.exe)** and open it.
2. Windows shows *Windows protected your PC*. This appears because the app isn't signed: a signing certificate costs money every year. Choose **More info**, then **Run anyway**.
3. Open **Afterlight Cinema** from the Start menu.

It installs for you only, asks for no administrator rights, and brings everything it needs. You don't need a GitHub account.

**Portable:** unzip [this file](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta-portable.zip) anywhere and open `afterlight-cinema.exe`. It uses the same settings folder as the installed app.

**MSI:** [this file](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.7.0-beta/Afterlight-Cinema-0.7.0-beta.msi) is for people who manage PCs, or prefer it. It also installs for you only, without an administrator, and takes the place of a copy from the normal installer, or the other way round. Your data stays.
```
msiexec /i Afterlight-Cinema-0.7.0-beta.msi /qn                          silently, for you
msiexec /i Afterlight-Cinema-0.7.0-beta.msi /qn DESKTOPSHORTCUT=0        without a desktop shortcut
msiexec /f Afterlight-Cinema-0.7.0-beta.msi /qn                          repair it
msiexec /i Afterlight-Cinema-0.7.0-beta.msi /qn ALLUSERS=1               for everyone, from an administrator's prompt
```

**Updating:** Afterlight tells you when there is a new version, and nothing is downloaded until you say so. *Settings*, *About*, *Updates* sets how often it looks. Until the owner has set up signed updates, it opens the download page instead; run the newer installer over the old one. Rooms, history, ratings and settings stay. The host should update first.

**Going back to the version before:** close Afterlight and install the older version. If you host, also open `%LOCALAPPDATA%\app.afterlight.cinema\data\server`: move `server.db`, and any `server.db-wal` and `server.db-shm`, somewhere safe, then rename `server.before-update-….db` to `server.db`. Afterlight made that copy before the update changed the data. What was added since stays in the files you moved.

**Removing:** *Settings*, *Apps* in Windows. Your rooms and settings are kept unless you tick the box to delete them.

<details><summary>Check that your download is genuine</summary>

Download `SHA256SUMS.txt` from the same release, then run this in PowerShell and compare:
```powershell
Get-FileHash .\Afterlight-Cinema-0.7.0-beta-setup.exe
```
</details>

### What you need
- Windows 10 or 11, 64-bit.
- About 500 MB of disk space, plus room for films.
- Microsoft WebView2, already part of Windows 11. The installer fetches it when it's missing.
- For creating subtitles, optional: 0.5 to 20 GB for models. A graphics card with 8 GB or more makes it practical.

## Your first watch party

**If you're hosting**
1. Choose **Host from this PC**, pick who can reach it, and allow Afterlight on *private networks* when Windows Firewall asks.
2. Create a room, press **Invite** and send the link to your friends.
3. Drop a film, or a season's folder, into the room. Point at it and press play.

**If you're joining**
1. Click the invitation link, or choose **Join a friend** and paste it. In Discord, where such links can't be clicked, paste it.
2. Pick a name and a password. The host then lets you in.

The host's PC has to stay on while you use the rooms. **In different homes** you also need Tailscale, a free private network. Afterlight shows the steps under *Settings*, *Hosting*, *Show me how*, and so does the [hosting guide](HOSTING_GUIDE.md).

## Choose how to watch

When the host picks a film, everyone is asked once. The host's clock keeps all four in step.

| | Good when | What happens |
|---|---|---|
| **Stream now** | Your connection is well above what the film needs, or a smaller picture is fine | Starts in seconds. Only a buffer is kept, and it is cleared by itself |
| **Download and watch** | Your connection is slower than the film | You get the original file, checked byte for byte, then join. It plays later without the host too |
| **Download while watching** | You want a copy but not the wait | Plays from what has arrived. Nothing is fetched twice |
| **Use existing local file** | You already have the film | Your file is compared with the host's: piece by piece if it has the same size, otherwise by its sound from start to end. A different cut, speed or episode is refused, whatever its name. A copy that starts a little earlier or later is lined up |

Afterlight measures your connection to the film and compares it with what that film really needs. The suggestion is only a suggestion. **Change it any time** with the button in the player, without leaving the room.

**Files that can play before they are complete:** MKV, WebM, MP4, M4V, MOV, TS, M2TS, AVI, FLV, MPG, WMV and OGV. For others, such as disc images, that choice is closed and says why.

**Picture quality.** While you stream, the button beside the reactions offers *Automatic*, *Original* or a size, for you alone. Smaller pictures are made on the PC that shared the film, by its graphics card when it can. *Settings*, *Transfers and performance* on that PC limits how many, or turns them off. *Settings*, *Hosting* shows what everyone is getting.

**The host decides.** *Room settings* turns each way on or off, asks before anyone keeps a copy, and limits how many download at once. Streams always go first. A finished download is a file on your friend's PC and **can't be taken back**.

**The film waits until everyone is ready**, then starts with a short countdown. The host can start earlier; whoever isn't ready joins at the right moment.

## Subtitles

| You have | What to do |
|---|---|
| Subtitles inside the film, or a file beside it | Nothing. They're found when you share it |
| A subtitle file | Drop it onto the film. SRT, ASS, SSA and VTT, in modern or older encodings |
| Nothing, but others may have made some | *Subtitles*, *Find online*. Needs a free key from OpenSubtitles or SubDL, once |
| Nothing at all | *Settings*, *Subtitles*: install a speech model and a translator |

**While they are being made** you can already watch: the scene you are at comes first, and each finished line appears for everyone.

**Matching.** Afterlight listens to the film on your PC and lines the subtitles up with the speech. It handles a constant delay, another frame rate, slow drift, a longer intro and a missing scene. When it isn't sure it says so and changes nothing. Your file is never altered, and every change can be undone.

**Sharing.** Everyone in the room receives the subtitles with the corrected timing. Each person still chooses their own language, look and small delay (`Z` and `X` while watching).

**Translation** runs on your PC and is optional. Gemma 4 and Hy-MT2 need [Ollama](https://ollama.com), which is free.

| Model | Suits | Tested |
|---|---|---|
| Gemma 4 12B | 12 GB of graphics memory or more | On Windows 11 with the firewall on: 1,353 lines in 3 min 12 s on an RTX 4080 |
| Hy-MT2 7B | 8 GB | Sample lines in an automated test |
| MADLAD-400 3B | No strong graphics card | Sample lines in an automated test |

Machine translation is not equal to professional subtitles.

## Movies and TV in Ratings

Anime works at once. For movies and TV, **only the host** adds a free key:
1. Create an account at [themoviedb.org](https://www.themoviedb.org/signup) and open [its API page](https://www.themoviedb.org/settings/api).
2. Copy the **API Read Access Token**.
3. In Afterlight open *Settings*, *Ratings*, paste it and press **Save key**.

The key stays in Windows Credential Manager on the host's PC and is never sent to friends. Don't post it in chats or bug reports.

## Known limitations
- Not yet proven between PCs in different homes, through real Tailscale, with 4K or HDR pictures, or over long evenings.
- Your own copy is recognised by its sound, so a file with only other languages, or none, has to be identical.
- Rooms are available only while the host's PC is on. Voice is comfortable for about eight people.
- Subtitle matching was measured on films assembled from speech, not on commercial films.
- Smaller pictures were tested with the processor only, never yet on an NVIDIA, Intel or AMD card, and not with real HDR films.
- The translations of the interface were made with AI. If a line reads oddly, tell us.

The full list is in [KNOWN_ISSUES.md](KNOWN_ISSUES.md), and measurements are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## If something goes wrong

| Problem | Try |
|---|---|
| "Couldn't reach the host" | Is their Afterlight open? In different homes, follow the [hosting guide](HOSTING_GUIDE.md), then create a **new** invitation |
| Sound but no picture | *Settings*, *Transfers and performance*, *Open video in its own window* |
| Friends buffer | They can press the button beside the reactions in the player and choose *Download and watch*. *Settings*, *Hosting* shows how each friend is connected |
| Friends can't reach the host after an update | *Settings*, *Security* on the host's PC: open the network they come from |
| A friend can't connect at all | *Settings*, *Hosting*, *Test* on their side says what is missing |
| Ratings shows only anime | The host hasn't added a TMDB key |
| "Not sure it fits" on a subtitle file | It's probably for another version. Adjust it under *Timing*, or try another file |
| Translation stops or is slow | *Settings*, *Subtitles*, *Translator status*, then *Test translation connection*. It says what is wrong. *Create what's missing* goes on from the lines already done |
| Windows Firewall asks about something while you translate | Look at the program's name. Translation stays inside your PC and needs no permission. Leave the firewall on |
| Friends still see a blurry picture | *Automatic* follows their connection up again within about half a minute. *Original* in the same menu forces it |
| *Skip intro* is missing or wrong | It needs two episodes of the season, shared by one person. *Edit details* sets the times by hand, and yours always win |
| An invitation link does nothing | Paste it under *Join a friend*. *Settings*, *About* shows whether links open Afterlight |
| The installer or the MSI says another copy is there | Remove that one in Windows *Settings*, *Apps* first. Your rooms and settings stay |
| Memory use | Most of it is Microsoft's WebView2, which draws the interface |

**Still stuck, or have an idea?** [Open an issue](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose). It needs a free GitHub account; otherwise tell the friend who invited you. Please leave out invitation links, passwords, addresses and film titles. For a security problem, follow [SECURITY.md](SECURITY.md) instead.

## Privacy
Films, messages, ratings and history stay on the PCs of the people involved. The host can read what happens in their rooms: traffic is encrypted on the way, but not end to end. [docs/NETWORKING.md](docs/NETWORKING.md) lists every outside service the app contacts and when. Share only what you have the right to share. How the app is protected, and what it can't protect against, is in [SECURITY.md](SECURITY.md).

## For developers
Rust, Tauri 2, React and libmpv. [Contributing](CONTRIBUTING.md) · [Architecture](docs/ARCHITECTURE.md) · [Decisions](docs/DECISIONS.md) · [Changelog](CHANGELOG.md)
```
bash scripts/fetch-runtime.sh          # FFmpeg, libmpv and uv, with checksums
cd apps/desktop && npm ci && npx tauri build
```

## Acknowledgments & Community Contributions
Special thanks to [Alhariri-1](https://github.com/Alhariri-1) for suggesting the Ratings feature and helping shape the future of Afterlight Cinema.

## License and credits
**No license has been chosen, so all rights are reserved.** You may download and use the released app. The source code can be read here, but not copied into other projects or redistributed without the owner's permission.

Afterlight uses [FFmpeg](https://ffmpeg.org) and [libmpv](https://mpv.io) under the LGPL. Their source code is attached to every release. All other components are listed in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

<img src="https://www.themoviedb.org/assets/v4/logos/v2/blue_short-8e7b30f73a4020692ccca9c88bafe5dcb6f8a62a4c6bc55cd9ba82bb2cd95f6c.svg" alt="TMDB" height="12">

This product uses the TMDB API but is not endorsed or certified by TMDB. Anime information also comes from [Kitsu](https://kitsu.app).
