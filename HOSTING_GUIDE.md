# Hosting guide
Your PC keeps the rooms. Friends can connect while Afterlight is open on it. Nothing here costs money.

**Your PC is closed until you choose who may reach it**, in *Settings*, *Security*, or when you set up hosting. **Tailscale is the recommended way** and opens by itself. New people then wait at the door until you, or a moderator, let them in.

**Recommended: two-step sign-in**, in *Settings*, *Security*, with any free authenticator app. Someone who learns your password then still can't sign in. Keep the recovery codes away from this PC.

You don't choose a connection. Your invitation holds every way to reach your PC, and each friend's Afterlight tries them all at once, checks that it really is your PC, and uses the best one.

## Friends in your home
In *Settings*, *Security*, turn on your home network. When Windows Firewall asks, allow Afterlight on *private networks*.

## Friends in other homes: Tailscale (recommended)
Tailscale is a free private network. It needs no router changes, and nothing on your PC becomes open to the internet. You share **only this one PC**, not your home network. The same steps are in the app: *Settings*, *Hosting*, *Show me how*.

**You, once**
1. Install Tailscale from [tailscale.com/download](https://tailscale.com/download) and sign in.
2. Open [your list of machines](https://console.tailscale.com/admin/machines), press the three dots beside this PC, then **Share**.
3. Copy the invite link and send it to your friend. Make one per friend, or turn on **Reusable link**. Treat it like a password.
4. In Afterlight, check that *Settings*, *Security* says **Reachable through Tailscale**. Then create a **new** invitation in your room and send it.

**Each friend, once**
1. Install Tailscale and sign in with their own account.
2. Open your Tailscale link and accept it.
3. Open your Afterlight invitation.

Don't invite friends as *users* of your network. That would let them reach your other devices.

**Direct or relayed.** Tailscale usually connects two homes directly. When it can't, it passes the data through its own relays, which is slower. *Settings*, *Hosting* shows which one each friend has. Over a relay, downloading before the film is usually the better choice, and Afterlight suggests it when the measurement says so.

## How much upload you need
Streaming takes the film's own data rate, once per friend who streams. Resolution alone doesn't tell you: a 1080p film can need 5 or 30 Mbps.

| Film | Typical need | Three friends streaming |
|---|---|---|
| 1080p from a streaming service | 5 to 8 Mbps | 15 to 25 Mbps |
| 1080p Blu-ray original | 20 to 35 Mbps | 60 to 105 Mbps |
| 4K original | 40 to 80 Mbps | 120 to 240 Mbps |

Friends at home, with their own copy, or who downloaded before, take nothing from your line. The waiting room warns you when streams need more than your PC was measured to deliver. Then ask someone to download first, or turn on *Help share files I've downloaded* on their PCs so copies spread between friends.

What people are watching always goes first. Limits are in *Settings*, *Transfers*: in total, per friend, and downloads at once per room.

## Allowing downloads
In new rooms a friend who wants to keep a copy asks first. You, a moderator or whoever shared the film can allow, pause or stop it. *Room settings*, *Ways to watch* changes the rules. **A finished download can't be taken back.** Rooms from before version 0.4 keep letting everyone download until you turn asking on.

## Without Tailscale: your public address
Not recommended, and only for people who know their router.
1. *Settings*, *Security*: turn on **The internet**, and read the warning.
2. Forward TCP 47800 and 47801 in your router yourself. Afterlight never changes a router or Windows Firewall.
3. *Settings*, *Hosting*, *Addresses and ports*: fill in *Public address*. IPv6 addresses are added by themselves.

Anyone in the world can then try to sign in. An invitation and your yes are still needed to get in. If your router's outside address starts with 100.64 to 100.127, your provider shares it between customers: use Tailscale.

## Is it working? A five-minute test with a friend
For a thorough one, with sign-in, subtitles and the emergency stop: [two-PC test](docs/TWO_PC_TEST.md).

1. You: *Settings*, *Hosting* shows **Hosting is on** and **Tailscale connected**.
2. Your friend joins with the new invitation, then opens *Settings*, *Hosting* and presses **Test**. They see the way used, the distance in ms and the speed.
3. Play any film. Your friend chooses *Stream now*. Pause, jump ahead, and watch both screens for a minute.
4. Your friend turns their Wi-Fi off for ten seconds and on again. They should return to the same moment.
5. Play it again, and let them choose *Download while watching*.

If something is off, [open an issue](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose) with the result of the test. Leave out addresses and links.

| They see | It means |
|---|---|
| This host uses an older version, or your version is too old | Everyone needs 0.6 or newer, and 0.7 for an always-on server |
| A different server now answers at this address | Its certificate changed. Ask the host for the fingerprint before you go on; nothing was sent |
| Tailscale isn't installed, or isn't connected | The next step is in the message |
| Tailscale is on, but the host's PC didn't answer | Your Afterlight is closed, Tailscale is off in *Settings*, *Security*, you haven't shared your PC in Tailscale, or Windows Firewall blocks it |
| *Tailscale, relayed* and a low speed | Works, but download before watching |

**Windows Firewall:** open *Firewall & network protection*, *Allow an app through firewall*, and check that Afterlight Cinema is allowed on private networks. A refusal given to an older version still counts after updating.

## Always-on server (optional)
`afterlight-server` (`afterlight-server.exe` on Windows) is the same host without a window. It is one file, takes no arguments, runs as an ordinary user and changes nothing on the PC: opening a firewall is up to you.

| Variable | Meaning | Without it |
|---|---|---|
| `AFTERLIGHT_LISTEN` | `tailscale` or `tailscale:47800`: only this computer's Tailscale addresses. Or an address and port | `127.0.0.1:47800`, this PC only |
| `AFTERLIGHT_DATA` | Folder for the database, certificate and keys. Made if it isn't there; nothing is written elsewhere | `afterlight-data` in the current folder |
| `AFTERLIGHT_ADDRS` | What invitations name as this host's addresses, separated by commas | This computer's Tailscale and home network addresses |

- It prints `Listening on` once it accepts connections, with the certificate's fingerprint. The fingerprint stays the same as long as the folder does.
- Until somebody has an account, it also prints a setup code and a link in an interactive terminal. **Whoever pastes the link under *Join a friend* first becomes the owner**, so keep it to yourself. For unattended setup, use Server Hub or set `AFTERLIGHT_SETUP_STDOUT=1` while capturing stdout privately. Then make a room and invite friends as usual.
- Ctrl+C, or being asked to stop by the system, saves everything and ends with code 0. If it can't start, it says why and ends with code 1.
- The owner turns on two-step sign-in in the app before anything else works.
- *Settings*, *Security* in the app can't manage such a server from another PC, on purpose. 123 Server Hub can, on the server's own PC.

### With 123 Server Hub
It runs on Windows and Ubuntu, and does the rest for you.

**You, once**
1. On the server's PC, install Tailscale and sign in.
2. In Server Hub, turn on two-step sign-in for your account under *Settings*.
3. *Create server*, *Afterlight Cinema*. It downloads the room server and checks it. On Ubuntu, run `sudo server-hub-agent cinema-account` first, so that Cinema gets an account of its own that can reach nothing but its folder.
4. Start it, open its *Cinema* page and press *Make a setup code*, then *Copy setup link*.
5. In Afterlight Cinema on your own PC: *Join a friend*, paste the link, choose a name and password, and turn on two-step sign-in. Make a room.
6. On the *Cinema* page, *Rooms and invitations*, press *Invite* and send the text to your friend.

**Each friend**
1. Install Tailscale and accept your share of the server's PC.
2. Install Afterlight Cinema 0.7 or newer.
3. Open the invitation, or paste it under *Join a friend*.

Backups, updates, going back to an earlier version, blocking someone and the emergency shutdown are on the same page.

## Back up
`%LOCALAPPDATA%\app.afterlight.cinema\data\server` while Afterlight is closed.
