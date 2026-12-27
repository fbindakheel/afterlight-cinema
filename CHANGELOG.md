# Changelog

## 0.7.1-beta
- Bound JSON requests before processing them and kept existing sign-in and room permissions.
- Kept credentials, upstream error details and media names out of diagnostic logging paths.
- First-run standalone setup prints credentials only to an interactive terminal unless explicitly enabled for redirected output. Server Hub setup works as before.
- *Settings*, *About* no longer has the *Community contributions* section.

## 0.7.0-beta, 26 December 2026
A release about servers that are always on. Friends join them by address, over Tailscale, and 123 Server Hub can run one for you.

**Join by address**
- *Join a friend* takes an invitation, a room code or an address: `100.64.1.2:47800`, a Tailscale name with or without port, or IPv6. The port is 47800 unless you say otherwise.
- The first time, the app shows the server's fingerprint and asks. An invitation holds it, so then the app compares it by itself. Nothing about you is sent before that.
- If another server answers at an address you know, the app says so and sends nothing.
- Servers you used are listed, and one click joins again.
- Messages say what is wrong: Tailscale is off, the PC doesn't answer, no server is running there, a firewall may be in the way, or a version doesn't fit.

**Films passed on by the server**
- *Library* shows whether a film comes directly or through the server, and the server can limit how much it passes on.
- One person who stops reading no longer holds memory or a place on the server.

**Playing**
- A short film no longer fails now and then with *Can't play this* for a friend who starts it just as the last piece arrives.

**The small window**
- Switching to it and back no longer lets the desktop flash through for a moment.

**`afterlight-server`, for a PC that is always on**
- Every release has it as one file for Windows and one for Linux.
- `AFTERLIGHT_LISTEN=tailscale` opens it only on this PC's Tailscale addresses. Everyone else is turned away before any encryption starts, and it waits if Tailscale is off.
- Its owner needs two-step sign-in before anything else. Hosting inside the app doesn't change: there it stays a choice.
- The setup code works once and for 30 minutes, and ends after 20 wrong tries.
- [123 Server Hub](HOSTING_GUIDE.md#with-123-server-hub) can install, watch, back up, update and manage it from a dashboard. It accepts no such orders over the network.
- It accepts only version 0.7 or newer. Hosting inside the app still accepts 0.6.
- Prints a link that makes you the owner in the app, and only while nobody has an account. Before, there was no way to claim such a server in the app.
- Invitations name its Tailscale and home network addresses by themselves.
- Stops cleanly when the system asks for it, not only after Ctrl+C, and leaves a complete database file.
- Says plainly when the port is taken, the address is wrong, or another server uses the same data.

## 0.6.0-beta, 26 December 2026
A release about security. How it was tested and what is left is in [SECURITY_AUDIT.md](SECURITY_AUDIT.md). **Everyone has to update, the host first: 0.6 doesn't connect to 0.5 or older, in either direction.** The app says so on both sides.

**After updating, check who can reach your PC**
- Your PC is now closed to other PCs until you say otherwise. Tailscale opens by itself. **Friends in your home need you to turn on your home network** in *Settings*, *Security*. If you were reachable from the internet through the *Reachable from the internet* switch, you still are; if only through a public address, turn it on again.
- *Open ports* is gone. Afterlight no longer asks routers to open anything.
- Someone who runs the room lets each new person in, also in rooms you already have. Everyone in them stays. The owner can turn it off under *Room settings*.

**New: Settings, Security**
- Who can reach this PC, what is open, who is signed in and where, what was refused, and what happened lately.
- **Emergency stop** ends hosting, closes everything and voids every sign-in and invitation. Rooms, films and accounts stay.
- **Two-step sign-in** with any free authenticator app, with recovery codes. Recommended for everyone, above all for whoever hosts. It is offered while you set up hosting.
- Closing a network ends the connections that came through it, at once.
- A sign-in lasts 30 days at most, 14 unused, and one day for the host's account away from the host's PC. The app exchanges it twice a day by itself, so a stolen copy gives itself away and ends.
- The host can block people, sign them out and delete all invitations, only from the host's own PC.

**Rooms**
- People can be banned. Someone removed is cut off at once, with whatever they were watching.
- Every invitation ends: after a week, or as chosen, after thirty days at most. One for a single person makes one account.
- Sharing a folder shares the films, music and pictures in it, nothing else.

**Underneath**
- Guessing passwords gets slower and slower, without locking you out where you are signed in.
- On Windows, FFmpeg and the subtitle engine run in a closed box: no network, none of your files except the one they work on, no other programs. They are as fast as before, also on the graphics card.
- FFmpeg opens only film formats, no addresses, and has limits on memory and time. Films from friends carry Windows' mark for files from elsewhere.
- A hostile host can no longer choose where a guest's app writes files.
- FFmpeg and libmpv in each release are exact versions too, held to checksums in the source.
- Messages count towards the space each person has on the host's PC.
- Fixed: a room you had just closed could open again by itself.
- Fixed: on a busy PC, joining a friend's room could leave you on Home instead of in the room.
- The subtitle engine and its models are exact versions, checked. If it is installed already, it keeps working.

## 0.5.0-beta, 25 December 2026
**Starting together**
- Fixed: a friend could still see the countdown while the film was already running for others. The number on screen was worked out from each PC's own clock, which may be seconds wrong, while the film followed the host's. Everyone, the host included, now waits on the first frame and sees the same countdown by the room's clock.
- *Start now* counts down for everyone who is ready. Whoever isn't joins the running film.
- If someone stops being ready during the countdown, it stops and starts again when they are back. Pausing, seeking or changing the speed can no longer set the film off early.
- Commands are scheduled further ahead when a friend is far away.

**Smaller pictures for slow connections**
- When a friend's line can't carry the original, your PC makes a smaller version for them while you watch: 4K, 1440p, 1080p, 720p, 480p or 360p, never larger than the film. It follows their connection up and down without a break, and stays in time with everyone.
- *How I'm watching* in the player: automatic, the original, or a size. Each person has their own.
- On NVIDIA, Intel or AMD graphics when they work, otherwise on the processor. Friends at the same quality share one. *Settings*, *Transfers*: how many at once, or never.
- *Settings*, *Hosting* shows each friend's picture, bitrate, connection and method, what goes out, and how busy the processor and graphics card are.

**Subtitles while they are being made**
- You no longer wait for the whole film. Speech is recognized in pieces and translated a few lines at a time, starting with the scene being watched, and everyone in the room sees each line as soon as it is ready, in Arabic, English or both. Jump ahead, and that scene comes next.
- *Subtitles* shows how much has been heard and translated, and how long the rest will take. *Pause* frees the memory of both models at once; *Resume* goes on from there. So does low-resource mode, a crash, or closing the app.
- When the speech model and the translator don't fit in memory together, they take turns: short ones at first, so the first lines come soon.
- Long films no longer need half a gigabyte of memory for their soundtrack.

**Openings found by themselves**
- After you share two or more episodes of a season, your PC compares their sound, finds the opening and the credits, and everyone in the room gets *Skip intro* and *Skip credits*, or *Next episode*. A scene before the opening doesn't confuse it, and a scene after the credits is not skipped.
- It works in the background, keeps what it heard, and stops for low-resource mode. When it is less than sure the button says *Skip intro?*, and when it isn't sure at all there is none. Nothing is ever skipped by itself.
- *Edit details* shows how sure it is. Times you set, or clear, are never replaced, and those you had already set stay. *Settings*, *Transfers* turns it off.

**Picture in picture**
- The film moves into a small window of its own that floats over everything, or not if you unpin it. Move it by the picture, resize it by its edges, and it comes back where you left it, on the same screen.
- Play, pause, position, volume, mute, *Skip intro* and your keys work there, with the same permissions as in the player. `I` opens it and brings you back; a double click fills the screen.
- It is the same picture, not a second one: the film doesn't stop, nothing is decoded twice, and everyone stays in time.

**Invitations you can click**
- An `afterlight://` link in a browser or a chat opens Afterlight, or the window that is already open, and asks before joining. Until you say yes, nothing is contacted. Damaged links are refused; expired and revoked ones say so.
- The installer registers the links. The portable version does it itself when no other copy has them, and *Settings*, *About* can turn that off.
- Pasting a link or a room code works as before.

**An MSI as well**
- For people who manage PCs or prefer one. For you only and without an administrator, or for everyone with `ALLUSERS=1`; silent with `/qn`. It takes the place of a copy from the normal installer and the other way round, so there are never two. Rooms and settings always stay.
- The normal installer speaks the app's eleven languages. The MSI speaks English.

**Safer and lighter**
- Someone without an account can no longer keep a host's PC busy with large requests or endless sign-in tries.
- A file that calls itself a film but only points to other files on the PC is never opened by FFmpeg.
- Before an update changes your data, a copy stays beside it, so you can go back to the version before.

**Your language**
- The whole app now speaks العربية, Español, Français, Deutsch, Türkçe, 日本語, 한국어, 简体中文, Português and Русский as well as English. It starts in the language Windows uses; *Settings*, *Appearance* and the first screen change it.
- In Arabic everything runs from right to left. The film's own controls don't, because time doesn't.
- Dates, numbers, sizes and plurals follow the language. Film titles, chat and reviews stay as they were written.
- In a small window, a room's buttons no longer slide out of sight.

**Watched together**
- *Ratings*, *Watched together* keeps every evening you shared with friends: what, when, how long, who was there, and what each of you gave it, with reviews. Filter by friend, year, genre and kind, open an evening again, and see your group's favorites, where you disagreed, and whose taste is closest to yours.
- Dropping out and coming back is one evening. Watching it again is a new one. Nothing is rated for you.
- Only the people who were there can see an evening, and each rating keeps its own setting. *Take me out of this record* removes you from one, and *Settings*, *Ratings* keeps you out of all of them.
- What you watched before this version is carried over as one record per film, marked as approximate.

**Afterlight Wrapped**
- Your year so far, or any earlier one: hours really spent watching, films and episodes finished, genres, actors and directors, your most active month, your longest session, what you watched again, and who you watched with.
- Save it as pictures or export the numbers. Both are made on your PC and go nowhere by themselves. The page also says what it can't know.

**Subtitles found online**
- *Subtitles*, *Find online* searches OpenSubtitles and SubDL in up to six languages and puts what fits your copy first. You see the lines before anything is added, and nothing already there is replaced unless you choose it.
- Optional. Each needs a free key of your own, under *Settings*, *Subtitles*. Without one, nothing is ever sent.

**Updates**
- Afterlight looks for new versions on GitHub every day, week or month, or only when asked. *Settings*, *About* shows what's new, downloads it, and installs it now or when you close the app.
- A download is installed only if its signature is the owner's. Never during a film, never an older version, and your data stays where it is. The first signed release has to be installed by hand.

**Translation no longer appears to freeze**
- Gemma sometimes kept writing without end. Each time cost about a minute with nothing moving, and asking again could end the same way. Such answers are now stopped within seconds, their finished lines are kept, and the rest is asked for in smaller groups. This was seen with Windows Firewall on and off: the firewall was not the cause, and no exception is needed.
- Finished lines are saved as they arrive. A translation goes on from there after an error, after Ollama restarts, and after Afterlight is closed and opened again.
- If Ollama closes, Afterlight opens it again on Windows and reconnects. *Cancel* takes effect at once.
- Errors say what happened: Ollama closed, not answering, out of memory, a crashed model, or one still loading.

**Settings, Subtitles, Translator status**
- Shows the connection, the model, graphics card use, progress and the last problem. *Test translation connection* translates one line.

## 0.4.0-beta, 24 December 2026
**Four ways to watch**
- Stream now, download and watch, download while watching, or use an existing local file. Mixed in one room, and changeable while watching.
- A measured suggestion that compares your connection with what the film needs.
- Own copies are compared piece by piece or by sound. Another cut, speed, episode or film is refused; a constant shift is evened out, subtitles included.
- A waiting room with everyone's progress, and a start when all are ready. *Start now* skips the wait.
- Downloads need the host's yes in new rooms. The host can pause, resume or stop each one, set how many run at once, and turn each way to watch on or off.
- Downloaded films play from *Downloads* without the host, with subtitles and position. History catches up with the host later.

**Connections**
- Every address of the host is tried at once and the best is used: home network first, then the better of the internet and Tailscale by measured speed, distance and past failures.
- When a path fails or the network changes, another takes over. Room, position and downloads continue.
- Friends learn the host's new addresses by themselves, so old invitations keep working.
- *Settings*, *Hosting*: Tailscale status and guide, everyone's connection, what this PC sends, and a connection test.
- Public addresses are left out of invitations unless allowed. Before, public IPv6 addresses were included without asking.

**Transfers**
- Three levels of urgency, by what is about to be on screen. Downloads slow down while a stream needs the line.
- A limit per friend. The home network isn't limited.
- Streams with little disk space give back what was watched.

**Fixed**
- Pressing Download on a film being streamed could freeze transfers.
- A crash after closing the player, when its library was unloaded too early.
- A changed speed limit took effect only after the pieces under way.

## 0.3.0-beta, 24 December 2026
**Ratings.** The new Ratings system was inspired by a community suggestion from [@Alhariri-1](https://github.com/Alhariri-1). Thank you for helping improve Afterlight Cinema!
- Discover, My Ratings, Friends and Statistics, with movies, series and anime.
- Ratings from 1 to 10, rewatches, reviews, favorites, a watchlist and title pages. Private, friends-only or public, decided by the host.
- A question after finishing a film. It never rates anything by itself.

**Subtitles**
- Import SRT, ASS, SSA and VTT by choosing or dropping a file, in modern and older encodings.
- Match a file to the film's speech: delay, drift, frame rate, longer intros and missing scenes.
- Share subtitles with the room, replace them while watching, or keep them to yourself.
- Correct the timing for everyone, or only for yourself. Undo the match or restore the original at any time.
- The chosen track and delay are remembered for each film.

**Interface**
- Banners use sharp pictures at their own proportions instead of an enlarged thumbnail.
- Wide screens show more, and film titles no longer disappear in small windows.
- The installer carries the app's own artwork. The app links to new versions and to the issue page.
- Full license texts, and the source code of FFmpeg and libmpv beside every release.
- Database upgrades run by themselves and keep existing data.

## 0.2.0-beta, 23 December 2026
- Fixed: the film showing behind the app, black flashes on the first visit to a page, and slow page changes.
- Fixed: the picture not appearing on Windows. The film now has a window of its own, locked behind the app.
- Gemma 4 and Hy-MT2 as translators, a first-launch setup, and visible progress for the speech engine download.

## 0.1.0, 23 December 2026
First version: rooms, synchronized playback, sharing and downloads, automatic subtitles, voice and chat.
