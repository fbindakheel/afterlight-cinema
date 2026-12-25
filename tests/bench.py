"""Measures the engine process (everything except WebView2) in an optimized build."""
import json, os, subprocess, sys, time, urllib.request, shutil, statistics as st
b = os.environ.get("BRIDGE", "target/release/afterlight-devbridge"); shutil.rmtree("/tmp/bench", ignore_errors=True)
def rpc(p, m, **a):
    r = urllib.request.Request(f"http://127.0.0.1:{p}/rpc/{m}", json.dumps(a).encode(), {"content-type": "application/json"}); return json.load(urllib.request.urlopen(r, timeout=120))
def api(p, m, **a): return rpc(p, "api", method=m, params=a)
def run(n, p):
    t = time.time(); k = subprocess.Popen([b, str(p), f"/tmp/bench/{n}", "x"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL); k.stdout.readline(); return k, (time.time() - t) * 1000
def cpu(pid): f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split(); return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
def rss(pid): return int([l for l in open(f"/proc/{pid}/status") if l.startswith("VmRSS")][0].split()[1]) / 1024
def load(pid, s): a = cpu(pid); time.sleep(s); return (cpu(pid) - a) / s * 100
def until(f, s=120):
    t = time.time()
    while time.time() - t < s:
        x = f()
        if x: return x
        time.sleep(.05)
    raise SystemExit("timeout")
a, t0 = run("a", 7301); print(f"engine start, first run: {t0:.0f} ms"); print(f"engine idle, not signed in: {rss(a.pid):.0f} MB, {load(a.pid, 15):.2f}% of one core")
rpc(7301, "settings.set", host_port=48301, peer_port=48311); rpc(7301, "conn.host", username="layla", display_name="Layla", password="moonlight-88"); until(lambda: rpc(7301, "conn.status")["current"]["up"])
room = api(7301, "room.create", name="R", ask=False)["id"]; B, _ = run("b", 7302); rpc(7302, "settings.set", host_port=48302, peer_port=48312); rpc(7302, "conn.join", link=rpc(7301, "invite.link", room=room)["link"], username="omar", password="moonlight-88"); until(lambda: rpc(7302, "conn.status")["current"]["up"])
r = api(7301, "room.get", room=room); r["rules"]["approve"] = False; api(7301, "room.update", **{**r, "room": room})
for p in (7301, 7302): rpc(p, "watch.open", room=room)
print(f"hosting, 2 people in a room, nothing playing: {rss(a.pid):.0f} MB, {load(a.pid, 20):.2f}% of one core; guest {rss(B.pid):.0f} MB, {load(B.pid, 20):.2f}%")
l = [];
for _ in range(100): t = time.perf_counter(); api(7302, "room.get", room=room); l.append((time.perf_counter() - t) * 1000)
print(f"room.get round trip through TLS: median {st.median(l):.1f} ms, p95 {sorted(l)[95]:.1f} ms")
f = "/tmp/bench/big.bin"
with open(f, "wb") as o:
    for _ in range(1000): o.write(os.urandom(1_000_000))
t = time.time(); rpc(7301, "share.add", room=room, paths=[f]); m = until(lambda: next(iter(api(7302, "media.list", room=room)), None)); print(f"hash and publish 1 GB: {time.time() - t:.1f} s")
t = time.time(); rpc(7302, "dl.start", id=m["id"]); until(lambda: any(x["status"] == "done" for x in rpc(7302, "dl.list")["items"])); print(f"download 1 GB over TLS on loopback, verified twice: {1000 / (time.time() - t):.0f} MB/s; guest memory afterwards {rss(B.pid):.0f} MB")
a.terminate(); a.wait(); t = time.time(); a, t1 = run("a", 7301); until(lambda: (rpc(7301, "conn.status")["current"] or {}).get("up")); print(f"engine restart: ready {t1:.0f} ms, hosting and signed in {(time.time() - t) * 1000:.0f} ms")
for k in (a, B): k.terminate()
