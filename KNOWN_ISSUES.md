# Known issues and gaps

## Not proven yet
- **Several real PCs.** Parties of up to 20 ran as separate copies on one machine, each in its own network with limited lines, some with added delay.
- **Real Tailscale.** Its address range and its status output were used in tests, not the service itself. Direct and relayed connections between two homes still need two people: the [hosting guide](HOSTING_GUIDE.md) has a five-minute test.
- **Own copies of commercial films.** The comparison was tested with made-up soundtracks, re-encoded, shifted, cut and swapped.
- **The film showing behind the app.** Fixed from a user's recording, and an automated test on Windows proves the film's window is hidden outside the player. The fault never appeared on that test machine, so the user's PC has to confirm it.
- **GPU overlays** such as NVIDIA's, 4K films, HDR, hardware decoding, long sessions, real microphones and CUDA.
- **Smaller versions on graphics cards.** NVENC, Quick Sync and AMF are written and chosen by trying them, but no test machine had such a card; only encoding on the processor has run. HDR films are converted to ordinary color, checked with a made-up film only.
- **OpenSubtitles and SubDL live.** Tested against stand-ins built from their documentation, because each needs a personal key.
- **TMDB's live service.** Tested against a stand-in with the same answers. Kitsu is checked live.
- **Gemma 4 without a graphics card.** The owner confirmed it works on their PC. On a test machine without a GPU it ran out of time; use Hy-MT2 or MADLAD there.
- **Why Gemma sometimes writes without end.** The runaway answers are proven from the owner's logs and are now stopped, but Ollama doesn't record their text, so which lines set it off isn't known.
- **Translation on a Domain network, on a separate standard Windows account, with Tailscale disconnected, or while a film plays.** Not tried since the fix. A whole film on Windows 11 with all firewall profiles on was, without administrator rights, using the test engine rather than the installed app.
- **Whole films with Hy-MT2 and MADLAD-400.** Only sample lines were tried, on a machine without a graphics card.
- **Matching subtitles to a commercial film.** Measured on 45- and 100-minute films assembled from recorded speech. Loud music, singing or little dialogue will make it less sure.
- The ten translations were written with AI and checked by machine for gaps, lost placeholders and layout. No native speaker has read them all yet. Corrections are welcome: each is one line in `apps/desktop/src/locales`.

- **Security.** No outside person has audited the app. Two-step sign-in was checked against the published examples, not with a phone. Which networks are open was tested with separate networks on Linux and on Windows PCs, not in real homes and cafés. The closed box for FFmpeg and subtitles was tested on Windows 11 with an NVIDIA card, not on Windows 10, nor with Intel or AMD cards.

- **Always-on servers.** Joining over Tailscale between two real PCs, a restart of the server's PC, and a long evening through the relay haven't been tried. Tailscale was stood in for by a network adapter with its address. The relay passed on 2.7 Gbit/s between programs on one Linux machine, not over real lines.

## Planned, not there yet
- The player's decoder, libmpv, runs inside the app and not in a closed box like FFmpeg. Why: [decision 49](docs/DECISIONS.md).
- Push-to-talk works only while Afterlight is the active window.

## Limits to know about
- An always-on server accepts only Afterlight 0.7 or newer.
- From 0.6 on, other PCs reach yours only after you open a network in *Settings*, *Security*. Tailscale opens by itself.
- 0.6 and older versions don't connect to each other. Everyone in a group updates together.
- Windows Firewall's entry for Afterlight stays after uninstalling, also the one an older version caused before you updated, because removing it needs an administrator. *Allow an app through firewall* removes it. If you once refused an older version there, that refusal still counts after updating, and friends can't reach you: allow Afterlight on *private networks* in the same place. Not tried with a real refusal.
- In the small window, the second line of subtitles overlaps the controls while they show.
- While switching between the app and the small window, the desktop flashed through once in three runs on a real Windows 11 PC, in an earlier build of 0.6 and with the window not maximized. The cause isn't known.
- Someone who loses their phone and their recovery codes can't sign in on that host again. They need a new account.
- There is no way to reset a forgotten password.
- The MSI can't tell a beta from the version it leads to, because Windows Installer knows only plain numbers. *Settings*, *Apps* shows 0.7.0 for 0.7.0-beta. Its window is in English, and installing for everyone works only from an administrator's prompt.
- When the MSI is installed for everyone, copies that other people on the PC installed for themselves stay until they remove them.
- Films watched away from the host reach it later as one stretch, dated by when they were last played.
- Who watched with whom is known from version 0.5 on. Older records show who saw a film in a room, but add nothing to *Who you watched with most*.
- Dolby Vision films are offered only at original quality, and smaller versions carry the first four soundtracks in stereo.
- A new quality shows once what is already buffered has played, up to about half a minute.
- Subtitles that are being made follow the player of the person making them. A friend who watches alone somewhere else in the film doesn't change the order. How soon the first lines come depends on the models and the graphics card; it was measured with stand-ins for both, not with Gemma on a real card. Jobs that were paused by hand go on by themselves after a restart.
- Whether both models fit in memory is judged from the size of the NVIDIA card, or of the RAM without one. On other cards, and when unsure, they take turns.
- Openings are found only between episodes of one season that one person shared, with season and episode numbers. An opening shorter than about 15 seconds, one that is mostly speech, or one that changes every week won't be found. It was tested with made-up music in several formats, not with commercial series; correct it in *Edit details* when it is wrong.
- A finished download can't be recalled by the host.
- Your own copy needs a soundtrack in common with the host's, unless it is the identical file. The person who shared the film has to be online for the first comparison.
- Rooms are available only while the host's PC and Afterlight are on. There is one host per set of rooms; the *playback host* role migrates, the server doesn't.
- Voice is a mesh: each person sends to every other. Comfortable to about 8 talkers; beyond that a media server would be needed.
- Dual-language mode shows styled ASS tracks as plain text; single-language mode keeps their full styling.
- Built-in picture subtitles (PGS, VobSub) play but can't be translated.
- Replacing or editing a shared file makes it unavailable until shared again. That is deliberate.
- Matching needs the film on this PC or its owner online, and takes about 10 seconds for a full-length film.
- The installer is unsigned, so SmartScreen warns.
