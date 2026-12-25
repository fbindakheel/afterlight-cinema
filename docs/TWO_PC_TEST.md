# Test with a friend: two PCs and Tailscale
About 45 minutes. **A** is the host's PC, **B** the friend's, in another home. Talk on the phone meanwhile. Nothing in this test harms your films, and everything it changes can be changed back.

For each step note *yes*, *no* or *not tried*. For a *no*, note what the screen said. Leave addresses, invitation links and passwords out of anything you send.

## Before you start
- [ ] Both have Tailscale, are signed in, and A has shared **only this PC** with B: [hosting guide](../HOSTING_GUIDE.md).
- [ ] Both install the same Afterlight version. Compare the installer's checksum with `SHA256SUMS.txt`: `Get-FileHash .\Afterlight-Cinema-0.6.0-beta-setup.exe`.
- [ ] Windows Firewall is on, on both PCs. When it asks, allow Afterlight on **private networks only**. If it doesn't ask and your friend can't connect, look under *Windows Security*, *Firewall & network protection*, *Allow an app through firewall*: an answer you gave an older version still counts.
- [ ] A has a film of a few minutes or more with speech in it, one it has already seen.

## 1. Hosting
| | Do | It should |
|---|---|---|
| 1.1 | A: update over the old version and open Afterlight | Rooms, films, chat and settings are all still there |
| 1.2 | A: *Settings*, *Security* | It says **Hosting, private**, reachable from **Tailscale** only. *The internet* is off |
| 1.3 | A: look under *What is listening* | Only addresses that start with 100. or fd7a:, and 127.0.0.1 |
| 1.4 | B, before joining: in PowerShell, `Test-NetConnection <A's home address> -Port 47800`, with A's ordinary 192.168 address | `TcpTestSucceeded: False` |
| 1.5 | B, with the old version 0.5 if it is still installed: open A's room | It is refused. Update B, and it works |

## 2. Joining and signing in
| | Do | It should |
|---|---|---|
| 2.1 | A: create a room and an invitation with **Works for one person only**. Send it | |
| 2.2 | B: open the link, make an account | B waits at the door and sees nothing of the room |
| 2.3 | A: **Let in** | B is in the room within seconds |
| 2.4 | Open the same invitation again under another name, on B or a third PC | Refused |
| 2.5 | A and B: turn on **two-step sign-in** in *Settings*, *Security*, with the authenticator app on your phone. Save the recovery codes | The app takes the code, and ten codes are shown |
| 2.6 | B: sign out, then in again, first with a wrong code | The wrong code is refused, the right one works |
| 2.7 | B: sign out, then in with a recovery code. Try the same code once more | It works once, not twice |
| 2.8 | B: type a wrong password six times | It asks B to wait. A notices nothing |
| 2.9 | A: *Settings*, *Security* | B's sign-ins and the failed tries are in the list |

## 3. Watching
| | Do | It should |
|---|---|---|
| 3.1 | B: *Settings*, *Hosting*, **Test** | Tailscale, direct or relayed, with distance and speed. Write them down |
| 3.2 | A: share the film. B: **Stream now**. Start together | Both count down together and begin at the same moment |
| 3.3 | Say a word from the film aloud at the same time | You hear it together, apart from the phone's own delay |
| 3.4 | Pause, jump ahead ten minutes, jump back | Both screens follow |
| 3.5 | Watch ten minutes | No stops, no drift. Write down how often it buffered |
| 3.6 | B: turn Wi-Fi off for ten seconds | B returns to the same moment by itself |
| 3.7 | B: choose a smaller picture under *How I'm watching* | It changes within half a minute, without losing time |
| 3.8 | Start again with **Download while watching** | It plays while the download goes on, then plays from B's PC |
| 3.9 | Join voice, both | You hear each other |

## 4. Subtitles
| | Do | It should |
|---|---|---|
| 4.1 | A: add an `.srt` file to the film | B can choose it too |
| 4.2 | A: create subtitles from the sound, and translate them into Arabic | Lines appear while the film plays, on both PCs. The graphics card is used |
| 4.3 | Jump to a later scene while they are being made | That scene comes next |
| 4.4 | B: choose Arabic and English together | Both show, Arabic from right to left |

## 5. Taking rights back
| | Do | It should |
|---|---|---|
| 5.1 | While B streams, A: *People*, remove B and ban them | B's film stops at once |
| 5.2 | B: open the old invitation | Refused |
| 5.3 | A: **Lift the ban**, send a new invitation, let B in | B is back |
| 5.4 | While B streams, A: *Settings*, *Security*, turn **Tailscale** off | B is cut off at once. Turn it on, and B comes back by itself |

## 6. Emergency stop
| | Do | It should |
|---|---|---|
| 6.1 | While B streams, A: *Settings*, *Security*, **Stop everything**, then **Stop everything now** | B is disconnected at once |
| 6.2 | B: `Test-NetConnection <A's Tailscale address> -Port 47800` | `TcpTestSucceeded: False` |
| 6.3 | A: close Afterlight and open it again | It stays closed |
| 6.4 | A: start hosting again and sign in | Rooms, films and chat are there. Old invitations and sign-ins aren't |
| 6.5 | B: sign in again | Asked for the password and code, then back in the room |

## Afterwards
- [ ] Both: does anything feel slower than before? Starting, jumping, the picture?
- [ ] Delete test rooms and invitations.
- [ ] Send the table's *no* answers, the speed from 3.1 and the count from 3.5. A crash or something that looks like a security problem: [report it privately](../SECURITY.md).
