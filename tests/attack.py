"""Attacks a copy of Afterlight that this script starts itself, from seven points of view, and fails if one succeeds.

  1 a stranger on the internet     5 a friend's PC that was taken over
  2 a device on the same network   6 somebody with a stolen sign-in
  3 a device in the same Tailscale 7 somebody who shares broken films and subtitles
  4 a member who means harm

Every PC here is a network namespace on this machine: nothing leaves it. The "Tailscale" is an ordinary link that uses
Tailscale's addresses. Needs Linux, root, iproute2, ffmpeg and libmpv.
Usage: sudo python3 tests/attack.py        (BRIDGE=path of the built afterlight-devbridge)
"""
import base64, concurrent.futures as cf, http.client, json, os, random, re, shutil, socket, sqlite3, ssl, struct, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request, hmac

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bridge = os.environ.get("BRIDGE", f"{root}/target/debug/afterlight-devbridge")
tmp, names, found, report = tempfile.mkdtemp(prefix="alk-"), [], [], {}
PORT, PEER, PASS = 7497, 7498, "moonlight-88"
HOME, TAIL, OUT = "192.168.50.1", "100.64.0.1", "81.2.3.1"


WIRE = re.search(r"pub const WIRE: u32 = (\d+)", open(f"{root}/crates/protocol/src/lib.rs").read())[1]
def sh(c): subprocess.run(c, shell=True, check=True, stderr=subprocess.DEVNULL)
def ok(what): print("ok ", what, flush=True)
def check(good, what, detail=""):
    if good: ok(what)
    else: found.append(what); print("BAD", what, str(detail)[:600], flush=True)
def until(what, f, secs=40):
    t = time.time()
    while time.time() - t < secs:
        x = f()
        if x: return x
        time.sleep(.15)
    raise RuntimeError(f"timed out: {what}")


class Net:
    """One computer's own network. `run` does something from there."""
    def __init__(s, name):
        s.name = name; names.append(name); sh(f"ip netns add {name}; ip -n {name} link set lo up"); s.pool = cf.ThreadPoolExecutor(64, initializer=s.enter)
    def enter(s):
        with open(f"/var/run/netns/{s.name}") as f: os.setns(f.fileno(), os.CLONE_NEWNET)
    def run(s, f, *a, **k): return s.pool.submit(f, *a, **k).result()
class Pc(Net):
    """A computer that runs Afterlight."""
    def start(s, env=None):
        s.dir = f"{tmp}/{s.name}"; os.makedirs(s.dir, exist_ok=True); s.log = open(f"{s.dir}/log", "a")
        s.k = subprocess.Popen(["ip", "netns", "exec", s.name, bridge, "7000", s.dir, "none"], cwd=root, stdout=subprocess.PIPE, stderr=s.log, env={**os.environ, "RUST_LOG": "info", **(env or {})}); s.k.stdout.readline()
        s.rpc("settings.set", host_port=PORT, peer_port=PEER, auto_subtitles=False)
    def _rpc(s, m, p):
        try: return json.loads(urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:7000/rpc/{m}", json.dumps(p).encode(), {"content-type": "application/json"}), timeout=60).read())
        except urllib.error.HTTPError as e: raise RuntimeError(f"{s.name} {m}: {e.read().decode()}") from None
    def rpc(s, m, **p): return s.run(s._rpc, m, p)
    def api(s, m, **p): return s.rpc("api", method=m, params=p)
    def mem(s): return next(int(l.split()[1]) / 1024 for l in open(f"/proc/{s.k.pid}/smaps_rollup") if l.startswith("Private_Dirty"))


def anyone():
    """The attacker doesn't care who answers."""
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT); c.minimum_version = ssl.TLSVersion.TLSv1_2; c.check_hostname = False; c.verify_mode = ssl.CERT_NONE; return c
TLS = anyone()
def ask(at, path, body=None, token=None, head=None, method=None, port=PORT, timeout=20):
    h = {"x-afterlight-wire": WIRE, **({"authorization": f"Bearer {token}"} if token else {}), **(head or {})}
    for left in (3, 2, 1, 0):
        c = http.client.HTTPSConnection(at, port, context=TLS, timeout=timeout)
        try: c.request(method or ("POST" if body is not None else "GET"), path, body if isinstance(body, (bytes, type(None))) else json.dumps(body), h); r = c.getresponse(); return r.status, r.read()
        except (BrokenPipeError, ConnectionResetError, ssl.SSLEOFError):
            # Told to slow down before a large request was all sent. A server that fell over would refuse the next tries too.
            if not left: raise
            time.sleep(.7)
        finally: c.close()
def call(at, m, p, token=None, **k): return ask(at, f"/api/{m}", p, token, **k)
def opens(at, port, timeout=.5):
    try: socket.create_connection((at, port), timeout).close(); return True
    except OSError: return False
def scan(at, first=1, last=65535):
    """Every TCP port, a few thousand at a time."""
    import select
    hit = []
    for a in range(first, last + 1, 800):
        l, p = {}, select.poll()
        for port in range(a, min(a + 800, last + 1)):
            s = socket.socket(); s.setblocking(False); e = s.connect_ex((at, port)); l[s.fileno()] = (s, port); p.register(s, select.POLLOUT)
        end = time.time() + .6
        while l and time.time() < end:
            for fd, _ in p.poll(100):
                s, port = l.pop(fd); p.unregister(fd)
                if s.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR) == 0: hit.append(port)
                s.close()
        for s, _ in l.values(): s.close()
    return hit


def phone(key, later=0):
    """What an authenticator app shows for this key."""
    k = key.replace(" ", ""); d = hmac.new(base64.b32decode(k + "=" * (-len(k) % 8)), struct.pack(">Q", int(time.time()) // 30 + later), "sha1").digest(); o = d[19] & 15
    return f"{(struct.unpack('>I', d[o:o + 4])[0] & 0x7fffffff) % 10**6:06}"


class Ws:
    """Just enough of a WebSocket to misbehave with."""
    def __init__(s, at, token, head=()):
        s.s = TLS.wrap_socket(socket.create_connection((at, PORT), 10)); s.s.settimeout(10)
        s.s.sendall("\r\n".join(["GET /ws HTTP/1.1", "Host: x", "Upgrade: websocket", "Connection: Upgrade", "Sec-WebSocket-Version: 13", "Sec-WebSocket-Key: " + base64.b64encode(os.urandom(16)).decode(), f"x-afterlight-wire: {WIRE}", *([f"Authorization: Bearer {token}"] if token else []), *head, "", ""]).encode())
        got = b""
        while b"\r\n\r\n" not in got:
            b = s.s.recv(1)
            if not b: break
            got += b
        s.status = int(got.split()[1]) if got else 0
    def send(s, data, op=1):
        b = data if isinstance(data, bytes) else json.dumps(data).encode(); n = len(b); m = os.urandom(4)
        h = bytes([0x80 | op]) + (bytes([0x80 | n]) if n < 126 else bytes([0xFE]) + struct.pack(">H", n) if n < 65536 else bytes([0xFF]) + struct.pack(">Q", n)) + m
        k = (m * (n // 4 + 1))[:n]; s.s.sendall(h + (int.from_bytes(b, "big") ^ int.from_bytes(k, "big")).to_bytes(n, "big"))
    def read(s, secs=1.0):
        out, end = [], time.time() + secs
        def take(n):
            b = b""
            while len(b) < n:
                s.s.settimeout(max(.05, end - time.time())); x = s.s.recv(n - len(b))
                if not x: raise EOFError
                b += x
            return b
        try:
            while time.time() < end:
                a, n = take(2); n &= 127
                if n == 126: n = struct.unpack(">H", take(2))[0]
                elif n == 127: n = struct.unpack(">Q", take(8))[0]
                b = take(n)
                if a & 15 == 8: out.append("closed"); break
                if a & 15 == 1: out.append(json.loads(b))
        except (TimeoutError, socket.timeout): pass
        except (EOFError, OSError): out.append("closed")
        return out


def methods():
    """Everything a host answers to, read from its source, so that a new call can't be forgotten here."""
    out = set()
    for f in ("rpc", "account", "catalog", "together", "wrapped"):
        s = open(f"{root}/crates/server/src/{f}.rs").read().split("#[cfg(test)]\nmod ")[0]; out |= set(re.findall(r'"((?:[a-z]+\.)+[a-z_]+)"\s*(?:\||=>)', s)); out |= set(re.findall(r'"((?:host\.admin|session|two|cat|group|lib|password)\.[a-z_.]+)"', s))
    return sorted(m for m in out if not m.endswith("."))


def main():
    random.seed(4); host = Pc("khost"); outside, near, vpn, tail = Net("kout"), Net("knear"), Net("kvpn"), Net("ktail"); friend = Pc("kfriend")
    def link(a, ia, ipa, b, ib, ipb):
        sh(f"ip link add {ia} netns {a} type veth peer name {ib} netns {b}")
        for n, i, ip in ((a, ia, ipa), (b, ib, ipb)): sh(f"ip -n {n} addr add {ip} dev {i}; ip -n {n} link set {i} up")
    link("khost", "wan", f"{OUT}/30", "kout", "eth0", "81.2.3.2/30"); link("khost", "ts", f"{TAIL}/10", "ktail", "eth0", "100.64.0.7/10")
    sh(f"ip -n khost link add home type bridge; ip -n khost addr add {HOME}/24 dev home; ip -n khost link set home up")
    for n, ip in (("knear", "192.168.50.66/24"), ("kfriend", "192.168.50.20/24"), ("kvpn", "10.66.0.2/24")): sh(f"ip link add v{n} netns khost type veth peer name eth0 netns {n}; ip -n khost link set v{n} master home; ip -n khost link set v{n} up; ip -n {n} addr add {ip} dev eth0; ip -n {n} link set eth0 up")
    sh(f"ip -n kvpn route add 192.168.50.0/24 dev eth0; ip -n khost route add 10.66.0.0/24 dev home") # Another network whose packets still arrive at the same card.
    fake = f"{tmp}/tailscale"; open(fake, "w").write("#!/bin/sh\necho '" + json.dumps({"BackendState": "Running", "Self": {"TailscaleIPs": [TAIL]}, "Peer": {}}) + "'\n"); os.chmod(fake, 0o700)
    film = f"{tmp}/Harbor Night (2024).mkv"; subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=40", "-f", "lavfi", "-i", "sine=d=40", "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "2M", film], check=True)
    secret = f"{tmp}/khost/private diary.txt"; os.makedirs(os.path.dirname(secret), exist_ok=True); open(secret, "w").write("nobody may read this")

    print("\n── Before anything is opened"); host.start({"AFTERLIGHT_TAILSCALE": "/nowhere"})
    host.rpc("conn.host", username="layla", display_name="Layla", password=PASS); until("host up", lambda: (host.rpc("conn.status")["current"] or {}).get("up"))
    room = host.api("room.create", name="Friday <img src=x onerror=alert(1)>")["id"]; other = host.api("room.create", name="Secret plans")["id"]
    host.rpc("share.add", room=room, paths=[film]); media = until("shared", lambda: next(iter(host.api("media.list", room=room)), None))
    for who, at, what in ((outside, OUT, "the internet"), (near, HOME, "the home network"), (tail, TAIL, "Tailscale")): p = who.run(scan, at); check(p == [], f"all 65,535 ports are closed to {what}", p)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM): pass
    udp = subprocess.run(["ip", "netns", "exec", "khost", "ss", "-Hlnup"], capture_output=True, text=True).stdout; check(not re.search(r"(0\.0\.0\.0|\*|\[::\]):\d+", "\n".join(l.split()[3] for l in udp.splitlines())), "no open UDP port either", udp)

    print("\n── 2. A device on the same network, once the host opened it")
    n = next(x for x in host.rpc("host.status")["networks"] if x["ip"] == HOME); host.rpc("net.open", key=n["key"], on=True); until("open", lambda: near.run(opens, HOME, PORT))
    p = near.run(scan, HOME); check(set(p) == {PORT, PEER}, "only the two ports that are needed are open there", p); check(outside.run(scan, OUT, 7000, 8000) == [] and tail.run(scan, TAIL, 7000, 8000) == [], "and still none to the internet or Tailscale")
    def stranger(at):
        try: return call(at, "server.info", {})[0]
        except (OSError, http.client.HTTPException): return "refused"
    check(vpn.run(stranger, HOME) == "refused", "somebody from another network who reaches the same card is turned away before encryption"); seen = host.api("host.admin.overview"); check("10.66.0.2" in json.dumps(seen), "and the host can see that it happened", seen)
    old = {(p, w): near.run(ask, HOME, p, {}, None, {"x-afterlight-wire": w}, port=q)[0] for w in ("1", "0", "-5", "", "x", "99999999999999") for p, q in (("/api/login", PORT), ("/api/register", PORT), ("/api/room.list", PORT), (f"/f/{media['hash']}", PEER))}
    check(set(old.values()) == {426}, "an app from before these protections gets nothing, neither from the host nor from someone who shares", old)
    all_calls, bad = methods(), []; report["calls"] = len(all_calls)
    ids = {"room": room, "id": media["id"], "media": media["id"], "user": "layla", "hash": media["hash"], "name": "x", "text": "x"}
    # The limit on attempts is tested below. Here each question gets a real answer.
    for m in all_calls:
        s, b = near.run(call, HOME, m, ids)
        if s not in (401, 429): bad.append((m, s, b[:80]))
    check(not bad and len(all_calls) > 90, f"none of the {len(all_calls)} calls answers without signing in", bad or len(all_calls))
    for path, meth in (("/speed", "GET"), ("/ws", "GET"), (f"/relay/{media['id']}/layla", "GET"), ("/relay-up/x", "POST")): s = near.run(ask, HOME, path, b"" if meth == "POST" else None, method=meth)[0]; check(s in (400, 401, 426), f"{path.split('/')[1]} asks who is there", s)
    check(near.run(lambda: Ws(HOME, None, ["Origin: https://evil.example"]).status) == 401, "a web page can't open the live connection")
    for path in ("/../../etc/passwd", "/f/../../etc/passwd", "/f/%2e%2e%2f%2e%2e%2fetc%2fpasswd", f"/f/{media['hash']}", f"/f/{media['hash']}%00", f"/q/{media['hash']}/720/../../0", "/q/..%2f..%2f/info"): s, b = near.run(ask, HOME, path, port=PEER); check(s in (400, 404) and b"root:" not in b, f"no file without a ticket: {path[:44]}", (s, b[:60]))
    forged = base64.urlsafe_b64encode(json.dumps({"hash": media["hash"], "user": "layla", "exp": 9e15, "keep": True}).encode()).decode().rstrip("=")
    for t in (forged, forged + "." + base64.urlsafe_b64encode(b"\0" * 64).decode().rstrip("="), "." * 2000): s = near.run(ask, HOME, f"/f/{media['hash']}", None, None, {"x-afterlight-ticket": t}, port=PEER)[0]; check(s == 404, "a ticket somebody wrote themselves is worth nothing", s)

    print("\n── Guessing"); time.sleep(2)
    def guess(name, pw):
        t = time.time(); s, b = call(HOME, "login", {"username": name, "password": pw, "device": "x"}); return s, b, time.time() - t
    time.sleep(45) # The questions above used up this address's attempts.
    real, ghost = [near.run(guess, "layla", "wrong-password-1") for _ in range(4)], [near.run(guess, "nobody77", "wrong-password-1") for _ in range(4)]
    check({r[:2] for r in real} == {r[:2] for r in ghost}, "a wrong password and an unknown name get the same answer", (real, ghost)); a, b = (sorted(r[2] for r in x)[1] for x in (real, ghost)); check(abs(a - b) < .5 * max(a, b) + .03, f"and take the same time ({a * 1000:.0f} and {b * 1000:.0f} ms)")
    s = [near.run(guess, "layla", f"guess-{i}")[0] for i in range(30)]; check(s.count(429) >= 20, f"guessing is stopped: {s.count(429)} of 30 not even tried", s)
    check(host.rpc("api", method="room.list", params={}) and True, "the owner notices nothing of it")
    many = lambda: list(near.pool.map(lambda i: call(HOME, "login", {"username": f"name{i}" + "x" * 30, "password": "x", "device": "x"})[0], range(2000))); many(); before = host.mem(); l = many(); check(l.count(429) > 1900 and host.mem() - before < 15, f"2,000 more invented names cost {host.mem() - before:.0f} MB and are turned away", l.count(429))
    status = host.rpc("security.status"); check(any(e.get("kind") in ("failed", "wrong", "refused") or "wrong" in json.dumps(e) or "fail" in json.dumps(e) for e in status.get("events", host.api("host.admin.events") if "host.admin.events" in all_calls else [])), "failed attempts are in the security history", status.keys())

    print("\n── 4. A member who means harm")
    inv = host.rpc("invite.link", room=room)["link"]; friend.start({"AFTERLIGHT_TAILSCALE": "/nowhere"}); friend.rpc("conn.join", link=inv); r = friend.rpc("conn.join", link=inv, username="omar", display_name="Omar", password=PASS); check(r == {"waiting": True}, "with an invitation alone, one waits outside", r)
    def token_of(name): time.sleep(11); s, b = friend.run(call, HOME, "login", {"username": name, "password": PASS, "device": "raw"}); assert s == 200, (s, b); return json.loads(b)["token"], json.loads(b)
    tok, _ = token_of("omar"); knock = host.api("room.knocks", room=room)[0]["user"]["id"]; me = knock; admin = host.rpc("conn.status")["current"]["user"]
    ids = {"room": room, "id": media["id"], "media": media["id"], "user": admin, "hash": media["hash"], "to": me, "text": "x", "name": "x", "role": "moderator", "yes": True, "message": "1", "uses": 1, "hours": 1, "on": True, "allow": True, "code": "x", "old": "x", "new": "a-new-password", "password": "x", "blocked": True, "media_id": media["id"], "body": "x", "state": "x", "items": [], "action": "pause", "keep": True, "q": "x", "stars": 5, "score": 5}
    harmless = {"server.info", "profile.update", "room.list", "room.join", "media.recent", "session.list", "two.status", "two.begin", "party.list", "history.list", "history.clear", "history.add"} # About oneself only.
    def sweep(token, body, skip=()):
        out = {}
        for m in all_calls:
            if m in skip: continue
            s, b = friend.run(call, HOME, m, body, token)
            while s == 429 and b"Slow" in b: time.sleep(1); s, b = friend.run(call, HOME, m, body, token)
            out[m] = (s, b)
        return out
    private = ("password.change", "two.off", "two.confirm", "two.codes", "session.end", "session.end_others", "history.clear")
    def leaks(b, *more): return [w for w in (b"Harbor", b"Secret plans", media["hash"].encode(), *more) if w in b]
    out = sweep(tok, ids, private); bad = {m: (s, b[:120]) for m, (s, b) in out.items() if leaks(b)}; check(not bad, "somebody still waiting learns nothing about the room, whatever they ask", bad)
    check(all(s != 500 for s, _ in out.values()), "and nothing breaks", [m for m, (s, _) in out.items() if s == 500])
    host.api("room.admit", room=room, user=me, yes=True); until("in", lambda: any(r["id"] == room for r in friend.api("room.list")))
    out = sweep(tok, {**ids, "room": other}, private); bad = {m: b[:160] for m, (s, b) in out.items() if b"Secret plans" in b}; check(not bad, "a member of one room learns nothing about another", bad)
    owner_only = [m for m in all_calls if m.startswith("host.admin")] + ["room.delete", "room.update", "member.role", "member.remove", "room.bans", "room.unban", "room.admit", "room.knocks"]
    bad = {m: friend.run(call, HOME, m, ids, tok) for m in owner_only}; bad = {m: r for m, r in bad.items() if r[0] == 200}; check(not bad, f"none of {len(owner_only)} calls for the owner works for a member", bad)
    s, b = friend.run(call, HOME, "host.admin.overview", {}, tok, head={"x-afterlight-here": "x" * 64}); check(s != 200, "nor by claiming to sit at the host's PC", s)
    evil = ["' OR 1=1 --", "'; DROP TABLE users; --", "\0", "\ud83d\ude00" * 3000, "../../../etc/passwd", "%s%n{}", "\u202e", "$(touch /tmp/pwned)", "`id`", "A" * 200_000, None, -1, 1e308, [], {}, [[[[]]]], True]
    crash = []
    for v in evil:
        body = {k: v for k in ids}; body["room"] = room
        for m in all_calls:
            if m in private or m in ("room.leave", "group.leave", "session.end"): continue
            for b in (body, {**ids, **{k: v for k in ("id", "text", "name", "q")}}):
                s, r = friend.run(call, HOME, m, b, tok)
                if s == 429: time.sleep(.6); s, r = friend.run(call, HOME, m, b, tok)
                if s >= 500 and s != 503 and not (s == 502 and m.startswith("cat.")): crash.append((m, str(v)[:20], s, r[:80]))
    check(not crash, f"{len(evil) * 2 * len(all_calls):,} hostile inputs break nothing", crash[:6]); check(not os.path.exists("/tmp/pwned") and len(host.api("room.list")) == 2, "and nothing was run or deleted")
    for body in (b"", b"[", b"{" * 100_000, b"\xff\xfe", b'{"room":' + b"[" * 50_000): s = friend.run(ask, HOME, "/api/room.get", body, tok)[0]; check(s in (400, 422, 429), f"damaged request of {len(body):,} bytes refused", s); time.sleep(.1)

    print("\n── 5. A friend's PC that was taken over"); friend_ws = friend.run(Ws, HOME, tok); check(friend_ws.status == 101, "it is connected")
    friend.run(friend_ws.send, {"t": "active", "room": room}); quiet = lambda: sorted(host.rpc("api", method="room.get", params={"room": room}) and time.time() - t for t in [time.time()] * 1 for _ in range(1))
    def feel(n=15):
        l = []
        for _ in range(n): t = time.time(); host.api("room.get", room=room); l.append(time.time() - t); time.sleep(.05)
        return sorted(l)[n // 2] * 1000
    calm, mem = feel(), host.mem(); stop = threading.Event()
    def flood(kind):
        n = 0
        while not stop.is_set():
            try:
                if kind == "ws":
                    w = Ws(HOME, tok)
                    while not stop.is_set(): w.send({"t": "signal", "room": room, "to": admin, "data": "x" * 200_000}); w.send({"t": "react", "room": room, "kind": "x"}); n += 2
                elif kind == "tls": socket.create_connection((HOME, PORT), 2).sendall(os.urandom(600)); n += 1
                elif kind == "slow":
                    s = TLS.wrap_socket(socket.create_connection((HOME, PORT), 5)); s.sendall(b"POST /api/login HTTP/1.1\r\nhost: x\r\ncontent-length: 9000\r\n\r\n{"); n += 1; stop.wait(5)
                else: call(HOME, "room.list", {}, tok); n += 1
            except Exception: time.sleep(.02)
        return n
    links0 = host.rpc("conn.status")["current"]["up"]; jobs = [(k, friend.pool.submit(flood, k)) for k in ["ws"] * 4 + ["tls"] * 8 + ["slow"] * 20 + ["api"] * 8]; time.sleep(3); busy = feel(); peak = host.mem(); up = host.rpc("conn.status")["current"]["up"]; time.sleep(5); up2 = host.rpc("conn.status")["current"]["up"]; stop.set()
    sent = {}
    for k, j in jobs: sent[k] = sent.get(k, 0) + j.result()
    report["flood"] = {"sent": sent, "answer_ms": [round(calm, 1), round(busy, 1)], "host_mb": [round(mem), round(peak)]}
    check(busy < 250, f"flooded with {sent}, the host still answers its owner in {busy:.0f} ms (at rest {calm:.0f} ms)"); check(peak - mem < 150, f"and grows from {mem:.0f} to {peak:.0f} MB"); check(links0 and up and up2, "and the owner's own connection holds")
    big = friend.run(Ws, HOME, tok)
    try: friend.run(big.send, b"x" * 3_000_000)
    except OSError: pass
    check("closed" in friend.run(big.read, 3), "a message of 3 MB ends the connection")
    until("friend's app is back", lambda: (friend.rpc("conn.status")["current"] or {}).get("up")); src = None
    def sources(): s, b = friend.run(call, HOME, "source.list", {"id": media["id"], "keep": False}, tok); return s == 200 and json.loads(b)
    src = until("a ticket", sources); t = {"x-afterlight-ticket": src["ticket"]}; get = lambda h, tk=t, r="bytes=0-99": friend.run(ask, HOME, f"/f/{h}", None, None, {**tk, "range": r}, port=PEER)
    s, b = get(media["hash"]); check(s == 206 and len(b) == 100, "a member gets the film that is shared", s)
    for h in ("0" * 64, "..%2Fprivate%20diary.txt", media["hash"][:-1] + ("0" if media["hash"][-1] != "0" else "1")): s = get(h)[0]; check(s in (400, 404), "and with the same ticket nothing else", s)
    for r in ("bytes=-1", "bytes=99999999999999999999-", "bytes=5-1", "bytes=0-1,2-3", "x" * 5000): s, b = get(media["hash"], r=r); check(s in (206, 416, 431, 400) and len(b) < 5 << 20, f"odd range {r[:28]} handled", s)
    def hog():
        c = http.client.HTTPSConnection(HOME, PEER, context=TLS, timeout=5); c.request("GET", f"/f/{media['hash']}", headers={**t, "x-afterlight-wire": str(WIRE)}); return c, c.getresponse().status
    hogs = [friend.run(hog) for _ in range(40)]; many = sum(s == 206 for _, s in hogs); check(0 < many <= 24, f"one person gets {many} streams at once, not 40"); [c.close() for c, _ in hogs]

    print("\n── 6. A stolen sign-in"); w = friend.run(Ws, HOME, tok); stolen = lambda: near.run(call, HOME, "room.get", {"room": room}, tok)[0]; s = stolen(); check(s == 200, "a copied session works, as anyone's would, until it is ended", s)
    s = near.run(call, HOME, "password.change", {"old": "wrong", "new": "a-new-password"}, tok)[0]; check(s != 200, "but can't take the account over without the password", s)
    seen = json.loads(friend.run(call, HOME, "session.list", {}, tok)[1]); check(len(seen) >= 2 and not any(tok in json.dumps(x) for x in seen), "its owner sees it in the list", seen)
    slow = http.client.HTTPSConnection(HOME, PEER, context=TLS, timeout=5)
    current = next(x["id"] for x in seen if x["current"]); friend.api("session.end", id=current); time.sleep(.5)
    check(stolen() == 401, "signed out from another PC, it is dead at once"); check("closed" in near.run(w.read, 3), "with its live connection"); s = get(media["hash"])[0]; check(s == 404, "and its tickets for films", s)
    own = open(f"{tmp}/khost/data/server/ticket.key", "rb").read() if os.path.exists(f"{tmp}/khost/data/server/ticket.key") else b""
    host_token = subprocess.run(["grep", "-rlaF", tok, tmp], capture_output=True, text=True).stdout; check(not host_token, "the sign-in is in no log or database, not even on the host", host_token)
    written = subprocess.run(["grep", "-rlaF", PASS, tmp], capture_output=True, text=True).stdout; check(not written, "nor is any password", written)
    tok, _ = token_of("omar"); new = json.loads(friend.run(call, HOME, "session.renew", {}, tok)[1])["token"]; check(friend.run(call, HOME, "me", {}, new)[0] == 200 and friend.run(call, HOME, "me", {}, tok)[0] == 200, "the app exchanges its token, and what was on its way still arrives")
    spy = friend.run(Ws, HOME, new); check(spy.status == 101, "the one in use opens a live connection")
    with sqlite3.connect(f"{tmp}/khost/data/server/server.db", timeout=5) as db: db.execute("UPDATE sessions SET turned=turned-600000 WHERE turned>0") # Ten minutes later.
    check(near.run(call, HOME, "me", {}, tok)[0] == 401 and friend.run(call, HOME, "me", {}, new)[0] == 401, "a copy of an old token ends the sign-in for the thief too, whoever comes first"); check(any(e["kind"] == "copied" for e in host.api("host.admin.events")), "and the host sees it"); check("closed" in friend.run(spy.read, 3), "and what was opened with it is closed")
    print("\n── A network that is closed again"); tok, _ = token_of("omar"); w = friend.run(Ws, HOME, tok); check(w.status == 101, "connected"); home = next(x for x in host.rpc("host.status")["networks"] if x["ip"] == HOME)["key"]
    host.rpc("net.open", key=home, on=False); check("closed" in friend.run(w.read, 3), "closing the network ends the live connections that came through it"); host.rpc("net.open", key=home, on=True); until("open again", lambda: near.run(opens, HOME, PORT))
    print("\n── Removed and banned"); tok, _ = token_of("omar"); w = friend.run(Ws, HOME, tok); src = until("a ticket", sources); t = {"x-afterlight-ticket": src["ticket"]}; check(get(media["hash"], t)[0] == 206, "watching")
    host.api("member.remove", room=room, user=me, ban=True); time.sleep(.5); check(get(media["hash"], t)[0] == 404, "after being removed, the ticket is void at once"); check(friend.run(call, HOME, "media.list", {"room": room}, tok)[0] in (403, 404), "and the room is gone")
    code = re.sub(r"\s", "", inv); r = None
    try: r = friend.rpc("conn.join", link=inv)
    except RuntimeError as e: r = str(e)
    check("waiting" not in json.dumps(r) and not any(x["id"] == room for x in friend.api("room.list")), "nor does the old invitation bring them back", r)

    print("\n── 7. Broken films and subtitles"); raw = open(film, "rb").read(); d = f"{tmp}/broken"; os.makedirs(d); files = []
    for i in range(24):
        b = bytearray(raw[:random.choice([400_000, 2_000_000, len(raw)])])
        for _ in range(random.choice([3, 40, 4000])): b[random.randrange(min(len(b), random.choice([300, 5000, len(b)])))] = random.randrange(256)
        files.append((f"broken {i}.mkv", bytes(b)))
    files += [("empty.mkv", b"\0" * 1000), ("noise.mp4", os.urandom(300_000)), ("huge size.mkv", raw[:40] + b"\x01\xff\xff\xff\xff\xff\xff\xff" + raw[48:9000]), ("list.mkv", f"ffconcat version 1.0\nfile '{secret}'\n".encode()), ("list.m3u8", f"#EXTM3U\n#EXTINF:1,\nfile://{secret}\n".encode()), ("net.mkv", b"#EXTM3U\n#EXTINF:1,\nhttp://192.168.50.66:9/x\n"), ("x.avs", b'Import("/etc/passwd")')]
    for n, b in files: open(f"{d}/{n}", "wb").write(b)
    heard = []; trap = near.pool.submit(lambda: (lambda s: (s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1), s.bind(("192.168.50.66", 9)), s.listen(), s.settimeout(45), heard.append(s.accept())))(socket.socket()))
    was = host.k.poll(); t0 = time.time(); host.rpc("share.add", room=other, paths=[f"{d}/{n}" for n, _ in files]); until("every file dealt with", lambda: all(x["stage"] == "failed" for x in host.rpc("share.list")) if isinstance(host.rpc("share.list"), list) else len(host.api("media.list", room=other)) >= 20, 120); check(host.k.poll() is None and was is None, f"{len(files)} damaged files looked at in {time.time() - t0:.0f} s, and Afterlight still runs")
    l = host.api("media.list", room=other); check(b"nobody may read" not in json.dumps(l).encode(), "none of them carried another file out"); check(not heard, "or made the host call another computer")
    media2 = next((m for m in host.api("media.list", room=room)), media); subs = {"bomb": "1\n00:00:01,000 --> 99:59:59,999\n" + "<b>" * 200_000, "script": "1\n00:00:01,000 --> 00:00:02,000\n<script>fetch('http://evil')</script>{\\p1}m 0 0 l 1 1", "nul": "1\n00:00:01,000 --> 00:00:02,000\n\0\0\ud800x".encode("utf-8", "replace").decode(), "ass": "[Script Info]\n[V4+ Styles]\n[Fonts]\nfontname: ../../evil.ttf\n!!!!\n[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\fn../../x}hi", "negative": "1\n-1:00:00,000 --> 00:00:00,-5\nx\n" * 500}
    for k, v in subs.items():
        f = f"{d}/{k}.{'ass' if k == 'ass' else 'srt'}"; open(f, "w").write(v)
        try: r = host.rpc("subs.add", media=media2["id"], path=f, paths=[f])
        except RuntimeError as e: r = str(e)
        check(host.k.poll() is None and "panicked" not in str(r), f"subtitles: {k}", r)
    log = open(f"{tmp}/khost/log").read(); check("panicked" not in log, "no part of the host fell over in all of this", [l for l in log.splitlines() if "panicked" in l][:3])

    print("\n── 1 and 3. Tailscale, and the internet"); host.k.terminate(); host.k.wait(); host.start({"AFTERLIGHT_TAILSCALE": fake}); until("up again", lambda: (host.rpc("conn.status")["current"] or {}).get("up")); until("Tailscale open", lambda: tail.run(opens, TAIL, PORT))
    p = tail.run(scan, TAIL); check(set(p) <= {PORT, PEER}, "a device in the same Tailscale finds only Afterlight's own ports", p)
    bad = [m for m in all_calls[:40] if tail.run(call, TAIL, m, ids)[0] not in (401, 429)]; check(not bad, "and is asked to sign in like anybody else", bad); check(outside.run(scan, OUT) == [], "the internet still finds nothing")
    print("\n── Emergency stop"); live = tail.run(lambda: TLS.wrap_socket(socket.create_connection((TAIL, PORT), 5))); t0 = time.time(); host.rpc("security.stop"); took = time.time() - t0
    check(all(w.run(scan, a) == [] for w, a in ((tail, TAIL), (near, HOME), (outside, OUT))), f"in {took * 1000:.0f} ms every port is closed on every network")
    def dead():
        try: live.sendall(b"GET / HTTP/1.1\r\nhost: x\r\n\r\n"); return live.recv(10) == b""
        except OSError: return True
    check(tail.run(dead), "and open connections are cut")


try: main()
finally:
    for p in list(names):
        subprocess.run(f"ip netns pids {p} | xargs -r kill; ip netns del {p}", shell=True, stderr=subprocess.DEVNULL)
    if found: print("logs in", tmp)
    else: shutil.rmtree(tmp, ignore_errors=True)
print(json.dumps(report)); print("PASS" if not found else f"{len(found)} FAILED:\n  " + "\n  ".join(found)); sys.exit(bool(found))
