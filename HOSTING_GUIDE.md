# Hosting guide
Your PC keeps the rooms. Friends can connect while Afterlight is open on it.

**Same home network.** Nothing to set up. Allow Afterlight on *private networks* when Windows Firewall asks.

**Friends elsewhere — recommended: a private network.** Free, no router changes, works behind CGNAT.
1. Install Tailscale (or a similar tool) on your PC and sign in.
2. Friends install it too. Share your machine with them, or have them join your network.
3. In Afterlight open *Settings → Hosting*. It should list an address marked *private network*.
4. Create a **new** invitation; it now includes that address.

**Friends elsewhere — port forwarding.** *Settings → Hosting → Open ports*, or forward TCP 47800 and 47801 to your PC by hand and fill in *Public address*. This exposes the sign-in endpoint to the internet; an invitation is still required to get in. If the app reports CGNAT, use a private network.

**Upload speed is the limit.** Streaming a 10 Mbps film to four friends needs about 40 Mbps up. Otherwise ask them to download beforehand, or turn on *Help share files I've downloaded* so they pass copies to each other.

**Always-on server (optional).** Run `afterlight-server` with `AFTERLIGHT_DATA` set. It prints a setup code for the first account. The app has no screen for claiming such a server yet.

**Back up** `%LOCALAPPDATA%\app.afterlight.cinema\data\server` while Afterlight is closed.
