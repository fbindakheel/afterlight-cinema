# Hosting guide
Your PC keeps the rooms. Friends can connect while Afterlight is open on it. Nothing here costs money.

You don't choose a connection. Your invitation holds every way to reach your PC, and each friend's Afterlight tries them all at once, checks that it really is your PC, and uses the best one.

## Friends in your home
Nothing to set up. When Windows Firewall asks, allow Afterlight on *private networks*.

## Friends in other homes: Tailscale
Tailscale is a free private network. It needs no router changes, and nothing on your PC becomes open to the internet. You share **only this one PC**, not your home network. The same steps are in the app: *Settings*, *Hosting*, *Show me how*.

**You, once**
1. Install Tailscale from [tailscale.com/download](https://tailscale.com/download) and sign in.
2. Open [your list of machines](https://console.tailscale.com/admin/machines), press the three dots beside this PC, then **Share**.
3. Copy the invite link and send it to your friend. Make one per friend, or turn on **Reusable link**. Treat it like a password.
4. In Afterlight, check that *Settings*, *Hosting* says **Tailscale connected**. Then create a **new** invitation in your room and send it.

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
For people who know their router. *Settings*, *Hosting*, *Advanced*:
- **Open ports** asks the router to forward TCP 47800 and 47801, or forward them yourself and fill in *Public address*.
- **Reachable from the internet** puts your public addresses, IPv6 included, into invitations.

The sign-in page is then open to the internet. An invitation is still needed to get in, and Afterlight never changes Windows Firewall or your router by itself. If the app reports CGNAT, your provider shares one address between customers: use Tailscale.

## Is it working? A five-minute test with a friend
1. You: *Settings*, *Hosting* shows **Hosting is on** and **Tailscale connected**.
2. Your friend joins with the new invitation, then opens *Settings*, *Hosting* and presses **Test**. They see the way used, the distance in ms and the speed.
3. Play any film. Your friend chooses *Stream now*. Pause, jump ahead, and watch both screens for a minute.
4. Your friend turns their Wi-Fi off for ten seconds and on again. They should return to the same moment.
5. Play it again, and let them choose *Download while watching*.

If something is off, [open an issue](https://github.com/fbindakheel/afterlight-cinema/issues/new/choose) with the result of the test. Leave out addresses and links.

| They see | It means |
|---|---|
| Tailscale isn't installed, or isn't connected | The next step is in the message |
| Tailscale is on, but the host's PC didn't answer | Your Afterlight is closed, you haven't shared your PC in Tailscale, or Windows Firewall blocks it |
| *Tailscale, relayed* and a low speed | Works, but download before watching |

**Windows Firewall:** open *Firewall & network protection*, *Allow an app through firewall*, and check that Afterlight Cinema is allowed on private networks.

## Always-on server (optional)
Run `afterlight-server` with `AFTERLIGHT_DATA` set, and `AFTERLIGHT_ADDRS` to a comma-separated list of addresses friends can use. It prints a setup code for the first account. The app has no screen for claiming such a server yet.

## Back up
`%LOCALAPPDATA%\app.afterlight.cinema\data\server` while Afterlight is closed.
