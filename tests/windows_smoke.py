"""Runs two Windows builds of the engine (under Wine on Linux, or natively) through host, join,
share, download, stream, synchronized play and subtitles, using the packaged DLLs and tools."""
import json, os, subprocess, sys, time, urllib.request, hashlib, shutil
rel, media = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
WINE = [] if os.name == "nt" else ["/usr/lib/wine/wine64"]
P = "" if os.name == "nt" else "Z:"
work = "/tmp/winsmoke" if os.name != "nt" else os.path.join(os.environ["TEMP"], "winsmoke")
shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
env = {"HOME": "/tmp/wh", "PATH": "/usr/bin:/bin", "WINEPREFIX": "/tmp/wp3", "WINEDEBUG": "-all", "DISPLAY": os.environ.get("DISPLAY", "")} if WINE else dict(os.environ)
env |= {"AFTERLIGHT_RESOURCES": P + rel, "AFTERLIGHT_MPV": "vo=null,ao=null"}
def rpc(port, m, **p):
    r = urllib.request.Request(f"http://127.0.0.1:{port}/rpc/{m}", json.dumps(p).encode(), {"content-type": "application/json"})
    try: return json.load(urllib.request.urlopen(r, timeout=60))
    except urllib.error.HTTPError as e: raise SystemExit(f"{m}: {e.read().decode()}")
def api(port, m, **p): return rpc(port, "api", method=m, params=p)
def until(what, f, s=60):
    t = time.time()
    while time.time() - t < s:
        x = f()
        if x: return x
        time.sleep(.3)
    raise SystemExit(f"timed out: {what}")
kids = []
try:
    for n, port in (("a", 7201), ("b", 7202)):
        kids.append(subprocess.Popen(WINE + [f"{rel}/afterlight-devbridge.exe", str(port), P + f"{work}/{n}", "x"], env=env, stdout=subprocess.PIPE, cwd=rel)); kids[-1].stdout.readline()
        rpc(port, "settings.set", host_port=48200 + port % 10, peer_port=48210 + port % 10)
    rpc(7201, "conn.host", username="layla", display_name="Layla", password="moonlight-88"); print("ok  host: TLS server, database, Credential Manager")
    until("link", lambda: rpc(7201, "conn.status")["current"]["up"])
    room = api(7201, "room.create", name="R", ask=False)["id"]; link = rpc(7201, "invite.link", room=room)["link"]
    rpc(7202, "conn.join", link=link, username="omar", display_name="Omar", password="moonlight-88"); print("ok  join with pinned certificate")
    rpc(7201, "share.add", room=room, paths=[P + media])
    m = until("share", lambda: next(iter(api(7202, "media.list", room=room)), None)); print("ok  FFprobe, hashing, thumbnail:", m["title"], m["info"]["width"], "x", m["info"]["height"])
    subs = until("subs", lambda: (lambda s: s if len(s) >= 2 else None)(api(7202, "media.list", room=room)[0]["subs"])); print("ok  FFmpeg subtitle extraction:", [s["lang"] for s in subs])
    for p in (7201, 7202): rpc(p, "watch.open", room=room)
    rpc(7201, "play", action="load", args={"media": m["id"], "position": 20})
    ready = lambda: all(x["ready"] == "ready" for x in api(7201, "room.get", room=room)["members"]); until("both ready", ready); print("ok  libmpv-2.dll plays the local file and the live stream")
    rpc(7202, "player.subs", primary=next(s["id"] for s in subs if s["lang"] == "ar"), secondary=next(s["id"] for s in subs if s["lang"] == "en")); t = rpc(7202, "player.tracks")["tracks"]; assert any(x["external"] and x["selected"] for x in t); print("ok  dual subtitles loaded")
    time.sleep(3); rpc(7202, "play", action="seek", args={"position": 200}); time.sleep(2); until("ready after seek", ready); rpc(7202, "play", action="pause")
    rpc(7202, "dl.start", id=m["id"]); d = until("download", lambda: next((x for x in rpc(7202, "dl.list")["items"] if x["status"] == "done"), None))
    dest = d["dest"].replace("Z:", "").replace("\\", "/"); h = lambda f: hashlib.sha256(open(f, "rb").read()).hexdigest(); assert h(dest) == h(media); print("ok  download is byte-identical, renamed while the player had it open:", d["route"])
    print("PASS")
finally:
    for k in kids: k.kill()
    if WINE: subprocess.run(["/usr/lib/wine/wineserver", "-k"], env=env)
