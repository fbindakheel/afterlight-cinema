"""Twenty people in one room, each in a network of their own, with the host's upload limited like a home line.

Needs Linux, root, iproute2, ffmpeg and libmpv. Networks are real and separate (kernel network namespaces), but the
"Tailscale" ones are ordinary links that use Tailscale's address range: this measures Afterlight, not Tailscale.
Usage: python3 tests/stress.py [people=20] [film Mbit/s=10] [host upload Mbit/s=100]
"""
import json, os, random, shutil, statistics as st, subprocess, sys, tempfile, threading, time, urllib.request, queue
N, RATE, UP = (int(a or d) for a, d in zip((sys.argv[1:] + [""] * 3)[:3], ("20", "10", "100")))
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); bridge = os.environ.get("BRIDGE", f"{root}/target/release/afterlight-devbridge")
tmp = tempfile.mkdtemp(prefix="alc-"); names = []
def sh(c): subprocess.run(c, shell=True, check=True, stderr=subprocess.DEVNULL)
class Pc:
    """One computer. Every call to it is made from inside its own network."""
    def __init__(s, name):
        s.name, s.q = name, queue.Queue(); names.append(name); sh(f"ip netns add {name}; ip -n {name} link set lo up"); threading.Thread(target=s.loop, daemon=True).start()
    def loop(s):
        with open(f"/var/run/netns/{s.name}") as f: os.setns(f.fileno(), os.CLONE_NEWNET)
        while True:
            m, p, out = s.q.get()
            try:
                r = urllib.request.Request(f"http://127.0.0.1:7000/rpc/{m}", json.dumps(p).encode(), {"content-type": "application/json"}); out.put((True, json.loads(urllib.request.urlopen(r, timeout=60).read())))
            except urllib.error.HTTPError as e: out.put((False, e.read().decode()))
            except Exception as e: out.put((False, str(e)))
    def ask(s, m, **p): o = queue.Queue(); s.q.put((m, p, o)); return o
    def rpc(s, m, **p):
        ok, v = s.ask(m, **p).get()
        if not ok: raise RuntimeError(f"{s.name} {m}: {v}")
        return v
    def api(s, m, **p): return s.rpc("api", method=m, params=p)
    def start(s, env=None):
        s.dir = f"{tmp}/{s.name}"; os.makedirs(s.dir, exist_ok=True); s.log = open(f"{s.dir}/log", "a")
        s.k = subprocess.Popen(["ip", "netns", "exec", s.name, bridge, "7000", s.dir, "none"], stdout=subprocess.PIPE, stderr=s.log, env={**os.environ, "RUST_LOG": "warn", **(env or {})}); s.k.stdout.readline()
    def mem(s):
        for l in open(f"/proc/{s.k.pid}/smaps_rollup"):
            if l.startswith("Private_Dirty"): return int(l.split()[1]) / 1024
    def cpu(s): f = open(f"/proc/{s.k.pid}/stat").read().rsplit(")", 1)[1].split(); return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
def until(what, f, secs=60):
    t = time.time()
    while time.time() - t < secs:
        x = f()
        if x: return x
        time.sleep(.2)
    raise SystemExit(f"FAIL timed out: {what}")
def link(a, ia, ipa, b, ib, ipb, up=None, down=None):
    sh(f"ip link add {ia} netns {a} type veth peer name {ib} netns {b}")
    for n, i, ip in ((a, ia, ipa), (b, ib, ipb)): sh(f"ip -n {n} addr add {ip} dev {i}; ip -n {n} link set {i} up")
    for n, i, r in ((a, ia, up), (b, ib, down)):
        if r: sh(f"tc -n {n} qdisc add dev {i} root tbf rate {r}mbit burst 256k latency 60ms")
def main():
    random.seed(1); host, net = Pc("ahost"), Pc("anet")
    # The host's one line to the world: everyone who isn't at home shares its upload.
    link("ahost", "wan", "81.2.3.1/30", "anet", "up0", "81.2.3.2/30", up=UP); sh("ip -n ahost addr add 100.64.0.1/32 dev wan; ip -n ahost route add default via 81.2.3.2; ip netns exec anet sysctl -qw net.ipv4.ip_forward=1; ip -n anet route add 100.64.0.1/32 via 81.2.3.1")
    sh("ip -n ahost link add home type bridge; ip -n ahost addr add 192.168.50.1/24 dev home; ip -n ahost link set home up")
    kinds = (["home"] * 5 + ["internet"] * 4 + ["tailscale"] * 6 + ["relay"] * 4)[:N - 1] if N >= 20 else [["home", "internet", "tailscale", "relay"][i % 4] for i in range(N - 1)]
    speed, pcs = {"home": None, "internet": 50, "tailscale": 65, "relay": 8}, []
    for i, k in enumerate(kinds):
        p = Pc(f"g{i}"); p.kind = k; pcs.append(p)
        if k == "home":
            sh(f"ip link add h{i} netns ahost type veth peer name eth0 netns g{i}; ip -n ahost link set h{i} master home; ip -n ahost link set h{i} up; ip -n g{i} addr add 192.168.50.{10 + i}/24 dev eth0; ip -n g{i} link set eth0 up; ip -n g{i} route add default via 192.168.50.254 dev eth0 onlink")
        else:
            own = f"100.64.1.{i + 1}" if k in ("tailscale", "relay") else f"82.0.{i}.2"
            link("anet", f"d{i}", f"10.9.{i}.1/30", f"g{i}", "eth0", f"10.9.{i}.2/30", up=speed[k]); sh(f"ip -n g{i} addr add {own}/32 dev eth0; ip -n anet route add {own}/32 via 10.9.{i}.2; ip -n g{i} route add default via 10.9.{i}.1 src {own}")
            # Each way in exists only for the people who would have it.
            shut = "100.64.0.1" if k == "internet" else "81.2.3.1"; sh(f"ip -n g{i} route add blackhole {shut}/32")
    # What `tailscale status --json` would say, for the display only.
    fake = f"{tmp}/tailscale"; peer = lambda direct: json.dumps({"BackendState": "Running", "Self": {"TailscaleIPs": ["100.64.9.9"]}, "Peer": {"h": {"TailscaleIPs": ["100.64.0.1"], "CurAddr": "81.2.3.1:41641" if direct else "", "Relay": "fra"}}})
    for d in (0, 1): open(f"{fake}{d}", "w").write(f"#!/bin/sh\necho '{peer(d)}'\n"); os.chmod(f"{fake}{d}", 0o700)
    film, copy = f"{tmp}/Harbor Night (2024).mkv", f"{tmp}/copy.mkv"; secs = 150
    subprocess.run(f"ffmpeg -v error -y -f lavfi -i testsrc2=s=640x360:r=24:d={secs} -f lavfi -i 'aevalsrc=sin(2*PI*t*(300+200*sin(t*3)+150*sin(t*7.3))):d={secs}' -c:v libx264 -preset ultrafast -g 48 -b:v {RATE}M -minrate {RATE}M -maxrate {RATE}M -bufsize {RATE}M -x264-params nal-hrd=cbr -c:a aac '{film}'", shell=True, check=True); shutil.copy(film, copy); size = os.path.getsize(film)
    host.start(); idle0 = host.cpu(); time.sleep(5); report = {"people": N, "film_mbit": round(size * 8 / secs / 1e6, 1), "host_upload_mbit": UP}
    host.rpc("conn.host", username="layla", display_name="Layla", password="moonlight-88"); until("host up", lambda: (host.rpc("conn.status")["current"] or {}).get("up")); host.rpc("settings.set", public_hosting=True, auto_subtitles=False)
    room = host.api("room.create", name="Friday", ask=False)["id"]; r = host.api("room.get", room=room); r["rules"].update(approve=False, max_downloads=4); host.api("room.update", **{**r, "room": room, "member_limit": 50})
    inv = host.rpc("invite.link", room=room)["link"]; joins = {}
    for i, p in enumerate(pcs):
        p.start({"AFTERLIGHT_TAILSCALE": f"{fake}{int(p.kind == 'tailscale')}"} if p.kind in ("tailscale", "relay") else None); t = time.time(); p.rpc("conn.join", link=inv, username=f"friend{i}", display_name=f"Friend {i}", password="moonlight-88"); joins.setdefault(p.kind, []).append(time.time() - t); p.rpc("watch.open", room=room)
    print("joined; seconds to connect and make an account:", {k: round(max(v), 1) for k, v in joins.items()}); report["join_s_worst"] = round(max(max(v) for v in joins.values()), 2)
    host.rpc("watch.open", room=room); time.sleep(4); report["host_mb_everyone_in_room"] = round(host.mem())
    c0, t0 = host.cpu(), time.time(); time.sleep(15); report["host_cpu_waiting_percent"] = round((host.cpu() - c0) / (time.time() - t0) * 100, 1)
    host.rpc("share.add", room=room, paths=[film]); m = until("film shared", lambda: next(iter(host.api("media.list", room=room)), None))
    host.rpc("play", action="load", args={"media": m["id"]}); [until("asked", lambda p=p: p.rpc("watch.state")["stage"] == "choosing", 30) for p in pcs]
    # Everyone measures at the same moment: the worst case for a home line.
    best = {}
    for p in pcs: p.o = until("measured", lambda p=p: (lambda o: o if o["speed"] or o["speed_note"] else None)(p.rpc("watch.options")), 90); best.setdefault(p.kind, []).append(f'{p.o["best"]} ({(p.o["speed"] or 0) / 125000:.0f} Mbit/s)')
    print("suggested:", json.dumps(best, indent=1))
    # Ways to watch, spread over all kinds of connection. Nobody streams over a line slower than the film.
    streams = 0
    for i, p in enumerate(pcs):
        fits = p.kind == "home" or (p.kind != "relay" and (streams + 1) * RATE * 1.25 < UP)
        p.how = "local" if i % 5 == 4 else "download" if not fits else ["stream", "progressive"][i % 2]; streams += p.how in ("stream", "progressive") and p.kind != "home"
        p.rpc("watch.local", path=copy) if p.how == "local" else p.rpc("watch.how", how=p.how)
    print("ways:", {k: [p.how for p in pcs if p.kind == k] for k in dict.fromkeys(kinds)}, f"; {streams} of them stream over the host's line, {streams * RATE} of {UP} Mbit/s"); live = [host] + [p for p in pcs if p.how != "download"]; t = time.time()
    if os.environ.get("SHOW"): [print(int(time.time() - t), [(x["user"]["username"][6:], x["ready"], x["watch"]["stage"]) for x in host.api("room.get", room=room)["members"] if x["ready"] != "ready"], [(u["who"][:4], u["urgent"], round(u["speed"] / 125000)) for u in host.rpc("host.status")["uploads"]], os.getloadavg()[0]) or time.sleep(6) for _ in range(8)]
    until("everyone but the downloads is ready", lambda: all(x["ready"] == "ready" for x in host.api("room.get", room=room)["members"] if x["user"]["username"] in ["layla"] + [f"friend{pcs.index(p)}" for p in live[1:]]), 120); report["ready_after_s"] = round(time.time() - t, 1)
    host.rpc("play", action="play"); until("all playing", lambda: all((p.rpc("player.tracks")["line"] or {}).get("at", 0) and p.rpc("player.tracks")["line"]["at"] > 1 for p in live), 60)
    peak, stalls, gaps, c0, t0, off = 0, 0, [], host.cpu(), time.time(), {}
    while time.time() - t0 < 45:
        outs = [(p, p.ask("player.tracks"), time.time()) for p in live]; at = []
        for p, o, t in outs: ok, v = o.get(); at.append((v["line"]["at"] or 0) - (time.time() - time.time())); 
        # Asked of all at once, answered within milliseconds of each other.
        gaps.append((max(at) - min(at)) * 1000); mid = st.median(at); [off.setdefault(f"{p.name} {p.kind if p is not host else chr(104)} {p.how if p is not host else chr(104)}", []).append(round((x - mid) * 1000)) for (p, *_), x in zip(outs, at)]; mem = host.api("room.get", room=room)["members"]; stalls += any(x["ready"] == "buffering" for x in mem if x["user"]["username"] in [f"friend{pcs.index(p)}" for p in live[1:]]); peak = max(peak, sum(u["speed"] for u in host.rpc("host.status")["uploads"])); time.sleep(.5)
    print("furthest from the middle, ms:", {k: v[::12] for k, v in sorted(off.items(), key=lambda x: -max(map(abs, x[1])))[:8]}, "load", os.getloadavg()[0]); gaps.sort(); report.update(apart_ms_median=round(st.median(gaps)), apart_ms_p95=round(gaps[int(len(gaps) * .95)]), seconds_with_someone_buffering=stalls * .5, host_cpu_percent=round((host.cpu() - c0) / (time.time() - t0) * 100), host_mb_playing=round(host.mem()), guest_mb_streaming=round(max(p.mem() for p in live[1:])), peak_upload_mbit=round(peak * 8 / 1e6))
    kinds_seen = sorted({x["net"]["kind"] for x in host.api("room.get", room=room)["members"] if x["net"]}); report["connections_reported"] = kinds_seen
    print("WATCHING", json.dumps(report)); until("downloads finished", lambda: all(p.rpc("watch.state")["how"] == "download" and p.rpc("watch.state")["stage"] == "ready" for p in pcs if p.how == "download"), 120 + 4 * len(pcs) * size * 8 / 1e6 / UP) if any(p.how == "download" for p in pcs) else None; report["host_mb_afterwards"] = round(host.mem())
    print("RESULT", json.dumps(report)); ok = report["apart_ms_median"] < 250 and stalls <= 2; print("PASS" if ok else "FAIL"); return ok
try: good = main()
finally:
    for n in names: subprocess.run(f"ip netns pids {n} | xargs -r kill -9; ip netns del {n}", shell=True, stderr=subprocess.DEVNULL)
    if os.environ.get("KEEP") is None: shutil.rmtree(tmp, ignore_errors=True)
sys.exit(0 if good else 1)
