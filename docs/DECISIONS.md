# Decisions
1. **Host-on-PC, not a cloud server.** The only option with no recurring cost and no third party. The same server runs headless (`afterlight-server`) for an always-on machine.
2. **Trust by fingerprint.** The invitation carries the host certificate's SHA-256. No domain, public CA or paid certificate, and an interceptor can't substitute its own.
3. **One transfer core for streaming, downloading and progressive playback**, instead of three.
4. **Relay through the host's own PC** when two friends can't reach each other. It's labelled in Downloads, free, and limited by the host's upload speed.
5. **libmpv in its own window, locked behind the app.** The WebView is transparent while a film plays and shows that window through it. A child window inside the app was tried first: on Windows 11 the desktop showed through instead. The window is hidden whenever the player isn't on screen, because Windows would otherwise reveal it while animating the app.
6. **WebRTC from WebView2 for voice, as a mesh.** Brings Opus, echo cancellation and noise suppression; LiveKit would need a server.
7. **Python only as a short-lived worker**, installed privately by the bundled `uv`. Exiting is what guarantees GPU memory is freed.
8. **Translation: Ollama first, MADLAD-400 3B second.** A language model sees 20 lines plus context, so names and jokes carry; MADLAD (Apache 2.0) works line by line. NLLB-200 was rejected: its license is non-commercial.
9. **LGPL builds of FFmpeg and libmpv**, dynamically linked.
10. **Releases are built on GitHub's Windows machines** with Microsoft's toolchain. The GNU cross-build on Linux makes the same installer for quick tests.
11. **TMDB for movies and TV, with the host's own key.** Its terms allow personal use with attribution. A key inside the app would be public, so the host adds their own and only the host's PC uses it.
12. **Kitsu for anime, not AniList.** AniList's terms bar apps that compete with its own list tracking. Kitsu needs no key.
13. **Our own subtitle matcher.** ALASS is GPL-3.0, which would decide this project's license for its owner. ffsubsync needs Python and handles one shift only. Ours uses WebRTC's voice detector and a search that allows drift and rare jumps, and compares the result with every wrong position to say how sure it is.
14. **Timing is stored beside the subtitle file, not in it.** Undo, restore and sharing are then exact, and room timing and personal delay stay separate.
15. **No automatic updates yet.** A safe updater needs a private signing key that only the owner holds.
16. **Gemma 4 and Hy-MT2 are optional.** Both are Apache 2.0 and run in Ollama, which people install themselves.
17. **One transfer core for all ways to watch.** Streaming, downloading and both at once differ only in what is fetched and what is kept, so changing between them never fetches anything twice.
18. **Own copies are recognised by sound.** Titles and durations lie. A sketch of 24 excerpts (sign of energy changes in 33 bands) survives re-encoding and shows a constant shift, a missing scene and a speed difference apart. It never leaves the room.
19. **Downloads are tied to short-lived permissions.** A ticket for keeping lasts two minutes and is renewed by the host, so pausing or refusing works at once. What has already arrived can't be recalled, and the app says so.
20. **No transcoding.** Replaced by 25. Left out of 0.4: the bundled FFmpeg is the LGPL build; a second encoded stream per friend would need bitmap subtitle burning, HDR tone mapping, separate seeking and sync, and the host's graphics card while they watch. Downloading first solves the same problem at original quality.
21. **No relay, TURN server or hole punching of our own.** Tailscale is free, does it better, and keeps the host off the internet.
22. **Two lines to the same PC are compared by what they deliver, not by name.** Tailscale direct counts as a full-speed path.
23. **The translator is watched, not trusted.** Gemma 4 sometimes writes until its whole context is full: about 7,700 tokens where 440 were enough, on the owner's PC with the firewall on and off. Answers are read as they are written, stopped when they repeat or grow far past any real answer, and asked again for fewer lines. Raising the temperature alone, as before, wasn't enough.
24. **Ollama only on this PC.** Afterlight connects to 127.0.0.1 or ::1 and ignores an `OLLAMA_HOST` that names another computer, so subtitles can't leave by accident. Windows Firewall doesn't filter these addresses by default, so Afterlight neither asks for nor adds a rule.
25. **Smaller versions are made in pieces, for whoever needs them.** The original stays the first choice and is still sent untouched. Only when a line can't carry it does the PC that shared the film re-encode four seconds at a time, a few pieces ahead. Every picture keeps the time it has in the original, so nobody's place shifts, and each piece can have another size, so quality changes without the player opening anything again. Text subtitles were always sent separately and simply stay. Friends at one quality share one encoder.
26. **H.264 from the graphics card or Windows itself.** NVENC, Quick Sync and AMF are tried on a few frames first, because a card's name promises nothing. The fallback is the encoder in Windows, then OpenH264. x264 is GPL and isn't bundled.
27. **Smaller versions come only from whoever shared the film.** They can't be checked against the original's hash, so no other friend may supply them, and every piece must be a plain transport stream before the player sees it.
