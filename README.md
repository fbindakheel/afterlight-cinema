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

### [⬇ Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-setup.exe)

[Portable version, no installation](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-portable.zip) · [All releases and checksums](https://github.com/fbindakheel/afterlight-cinema/releases) · [Report a problem](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose)

</div>

![A room with shared films and chat](docs/screenshots/03-room.png)

> **This is a beta.** It passes automated tests on real Windows machines, but has had little use between homes. [Known limitations](#known-limitations) says what is unproven.

## What it does

| | |
|---|---|
| **Private rooms** | Invitation only. Owner, moderator and member roles, a queue, a shared watchlist, chat, reactions and voice |
| **Together, to the moment** | Play, pause and seek reach everyone. Small drifts are corrected without a jump, and late arrivals land in the right place |
| **The original file** | Stream or download exactly what was shared. Every piece is verified, and downloads resume |
| **Subtitles that fit** | Uses the ones in the film, imports yours and matches their timing to the speech, or creates Arabic and English |
| **Ratings** | A diary of films, series and anime, with ratings from 1 to 10, reviews, friends' opinions and statistics |
| **Yours** | No company server, subscription, advertising or telemetry. One friend's PC holds the rooms |

<table>
<tr><td><img src="docs/screenshots/30-ratings-discover.png" alt="Ratings"></td><td><img src="docs/screenshots/31-title.png" alt="A title page"></td></tr>
<tr><td><img src="docs/screenshots/32-statistics.png" alt="Statistics"></td><td><img src="docs/screenshots/42-subtitle-timing.png" alt="Subtitle timing"></td></tr>
</table>

<sub>Screenshots of the app with invented films, people and artwork. The pictures of the player come from a test setup without video output, so the film is black in them.</sub>

## Install

1. **[Download the installer](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-setup.exe)** and open it.
2. Windows shows *Windows protected your PC*. This appears because the app isn't signed: a signing certificate costs money every year. Choose **More info**, then **Run anyway**.
3. Open **Afterlight Cinema** from the Start menu.

It installs for you only, asks for no administrator rights, and brings everything it needs. You don't need a GitHub account.

**Portable:** unzip [this file](https://github.com/fbindakheel/afterlight-cinema/releases/download/v0.3.0-beta/Afterlight-Cinema-0.3.0-beta-portable.zip) anywhere and open `afterlight-cinema.exe`. It uses the same settings folder as the installed app.

**Updating:** run the newer installer over the old one. Rooms, history, ratings and settings stay. The host should update first.

**Removing:** *Settings*, *Apps* in Windows. Your rooms and settings are kept unless you tick the box to delete them.

<details><summary>Check that your download is genuine</summary>

Download `SHA256SUMS.txt` from the same release, then run this in PowerShell and compare:
```powershell
Get-FileHash .\Afterlight-Cinema-0.3.0-beta-setup.exe
```
</details>

### What you need
- Windows 10 or 11, 64-bit.
- About 500 MB of disk space, plus room for films.
- Microsoft WebView2, already part of Windows 11. The installer fetches it when it's missing.
- For creating subtitles, optional: 0.5 to 20 GB for models. A graphics card with 8 GB or more makes it practical.

## Your first watch party

**If you're hosting**
1. Choose **Host from this PC**, and allow Afterlight on *private networks* when Windows Firewall asks.
2. Create a room, press **Invite** and send the link to your friends.
3. Drop a film, or a season's folder, into the room. Point at it and press play.

**If you're joining**
1. Choose **Join a friend** and paste the link.
2. Pick a name and a password. That's all.

The host's PC has to stay on while you use the rooms. **In different homes** you also need a free private network such as Tailscale, or an opened port: the [hosting guide](HOSTING_GUIDE.md) shows both.

## Subtitles

| You have | What to do |
|---|---|
| Subtitles inside the film, or a file beside it | Nothing. They're found when you share it |
| A subtitle file | Drop it onto the film. SRT, ASS, SSA and VTT, in modern or older encodings |
| Nothing | *Settings*, *Subtitles*: install a speech model and a translator |

**Matching.** Afterlight listens to the film on your PC and lines the subtitles up with the speech. It handles a constant delay, another frame rate, slow drift, a longer intro and a missing scene. When it isn't sure it says so and changes nothing. Your file is never altered, and every change can be undone.

**Sharing.** Everyone in the room receives the subtitles with the corrected timing. Each person still chooses their own language, look and small delay (`Z` and `X` while watching).

**Translation** runs on your PC and is optional. Gemma 4 and Hy-MT2 need [Ollama](https://ollama.com), which is free.

| Model | Suits | Tested |
|---|---|---|
| Gemma 4 12B | 12 GB of graphics memory or more | By the owner on Windows 11 |
| Hy-MT2 7B | 8 GB | Sample lines in an automated test |
| MADLAD-400 3B | No strong graphics card | Not with real films |

Machine translation is not equal to professional subtitles.

## Movies and TV in Ratings

Anime works at once. For movies and TV, **only the host** adds a free key:
1. Create an account at [themoviedb.org](https://www.themoviedb.org/signup) and open [its API page](https://www.themoviedb.org/settings/api).
2. Copy the **API Read Access Token**.
3. In Afterlight open *Settings*, *Ratings*, paste it and press **Save key**.

The key stays in Windows Credential Manager on the host's PC and is never sent to friends. Don't post it in chats or bug reports.

## Known limitations
- Not yet proven between PCs in different homes, with 4K or HDR films, or over long evenings.
- Rooms are available only while the host's PC is on. Voice is comfortable for about eight people.
- Subtitle matching was measured on films assembled from speech, not on commercial films.
- No automatic updates. The interface is in English.

The full list is in [KNOWN_ISSUES.md](KNOWN_ISSUES.md), and measurements are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## If something goes wrong

| Problem | Try |
|---|---|
| "Couldn't reach the host" | Is their Afterlight open? In different homes, follow the [hosting guide](HOSTING_GUIDE.md), then create a **new** invitation |
| Sound but no picture | *Settings*, *Transfers and performance*, *Open video in its own window* |
| Friends buffer | Ask them to download the film beforehand |
| Ratings shows only anime | The host hasn't added a TMDB key |
| "Not sure it fits" on a subtitle file | It's probably for another version. Adjust it under *Timing*, or try another file |
| Memory use | Most of it is Microsoft's WebView2, which draws the interface |

**Still stuck, or have an idea?** [Open an issue](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose). It needs a free GitHub account; otherwise tell the friend who invited you. Please leave out invitation links, passwords, addresses and film titles. For a security problem, follow [SECURITY.md](SECURITY.md) instead.

## Privacy
Films, messages, ratings and history stay on the PCs of the people involved. The host can read what happens in their rooms: traffic is encrypted on the way, but not end to end. [docs/NETWORKING.md](docs/NETWORKING.md) lists every outside service the app contacts and when. Share only what you have the right to share.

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
