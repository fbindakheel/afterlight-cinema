"""A room server told to listen on Tailscale, on a computer with a fake Tailscale adapter and a home network.
Usage: sudo python3 tests/tailscale_only.py [afterlight-server]      Linux only, about half a minute. Changes nothing outside its own network namespaces."""
import os, re, shutil, socket, ssl, subprocess, sys, tempfile, threading, time
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); server = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "target/debug/afterlight-server"))
H, T, L = (f"rs{x}{os.getpid() % 10000}" for x in "htl"); bad = []
SIX = os.path.exists("/proc/net/if_inet6")
def sh(c, ok=True): return subprocess.run(c, shell=True, check=ok, capture_output=True, text=True).stdout
def check(ok, what, seen=""):
    print("ok  " if ok else "FAIL", what, "" if ok else f": {str(seen)[:400]}"); ok or bad.append(what)
def until(f, secs=15):
    end = time.time() + secs
    while time.time() < end:
        if r := f(): return r
        time.sleep(.1)
def inside(ns, f):
    """Runs f in a thread that lives in that network namespace."""
    out = []
    def run():
        with open(f"/var/run/netns/{ns}") as n: os.setns(n.fileno(), os.CLONE_NEWNET)
        try: out.append(f())
        except Exception as e: out.append(type(e).__name__)
    t = threading.Thread(target=run); t.start(); t.join(); return out[0]
def ask(ip, port=48690):
    """'answers' when the server speaks TLS and HTTP to this caller; otherwise how it refused."""
    c = ssl.create_default_context(); c.minimum_version = ssl.TLSVersion.TLSv1_2; c.check_hostname = False; c.verify_mode = ssl.CERT_NONE
    s = socket.create_connection((ip, port), 2); s.settimeout(2)
    with c.wrap_socket(s) as t: t.sendall(b"GET /v1/hello HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"); return "answers" if t.recv(20).startswith(b"HTTP/1.1") else "silent"
def adapter(four, six):
    sh(f"ip link add tailscale0 netns {H} type veth peer name tailscale0 netns {T}")
    for n, a, b in ((H, four, six), (T, "100.64.0.2", "fd7a:115c:a1e0::2")): sh(f"ip -n {n} addr add {a}/10 dev tailscale0; {f"ip -n {n} addr add {b}/48 dev tailscale0 nodad" if SIX else "true"}; ip -n {n} link set tailscale0 up")
data = tempfile.mkdtemp(prefix="rs-"); p = None; lines = []
try:
    for n in (H, T, L): sh(f"ip netns add {n}; ip -n {n} link set lo up")
    sh(f"ip link add eth0 netns {H} type veth peer name eth0 netns {L}")
    for n, a in ((H, "192.168.77.1"), (L, "192.168.77.2")): sh(f"ip -n {n} addr add {a}/24 dev eth0; ip -n {n} link set eth0 up")
    p = subprocess.Popen(["ip", "netns", "exec", H, server], cwd=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env={**os.environ, "AFTERLIGHT_LISTEN": "tailscale:48690", "AFTERLIGHT_DATA": f"{data}/d"})
    threading.Thread(target=lambda: lines.extend(p.stdout), daemon=True).start(); said = lambda t: any(t in x for x in list(lines))
    ports = lambda: sh(f"ip netns exec {H} ss -Hltn")
    check(until(lambda: said("Waiting for Tailscale")), "without Tailscale it waits, and says so", lines); check("48690" not in ports(), "nothing is open meanwhile", ports()); check(p.poll() is None, "and it keeps running")
    adapter("100.64.0.1", "fd7a:115c:a1e0::1")
    check(until(lambda: said("Listening on 100.64.0.1:48690")), "it opens by itself when Tailscale is there", lines); time.sleep(.3)
    check(inside(T, lambda: ask("100.64.0.1")) == "answers", "a device in the tailnet is answered (IPv4)", inside(T, lambda: ask("100.64.0.1")))
    r = inside(T, lambda: ask("fd7a:115c:a1e0::1")) if SIX else print("skip  this system has no IPv6, so that part wasn't tested"); check(not SIX or r == "answers", "a device in the tailnet is answered (IPv6)", r)
    check(not re.search(r"(192\.168\.77\.1|0\.0\.0\.0|\*|127\.0\.0\.1|\[::\]):48690", ports()), "no other address is open", ports())
    r = inside(L, lambda: ask("192.168.77.1")); check(r == "ConnectionRefusedError", "the home network finds nothing", r)
    sh(f"ip -n {L} route add 100.64.0.0/10 via 192.168.77.1"); r = inside(L, lambda: ask("100.64.0.1")); check(r != "answers" and r != "silent", "someone at home who sends to the Tailscale address is cut off before TLS", r)
    def crowd():
        held = []
        try:
            for _ in range(600):
                s = socket.socket(); s.settimeout(1)
                try: s.connect(("100.64.0.1", 48690)); held.append(s)
                except OSError: s.close()
            return len(held), int(re.search(r"VmRSS:\s+(\d+)", open(f"/proc/{pid}/status").read())[1]) // 1024
        finally: [s.close() for s in held]
    pid = int(sh(f"ip netns pids {H}").split()[0]); r = inside(T, crowd); check(isinstance(r, tuple) and r[1] < 80, "600 silent connections don't fill its memory", r); print("     (held, MB):", r)
    check(until(lambda: inside(T, lambda: ask("100.64.0.1")) == "answers", 20), "and it answers again when they are gone")
    sh(f"ip -n {H} link del tailscale0"); check(until(lambda: "48690" not in ports()), "it closes when Tailscale goes", ports())
    adapter("100.64.0.7", "fd7a:115c:a1e0::7"); check(until(lambda: inside(T, lambda: ask("100.64.0.7")) == "answers"), "and opens on the new address when it comes back", lines[-3:])
    os.kill(pid, 15); check(p.wait(20) == 0, "SIGTERM ends it cleanly", p.returncode)
finally:
    if p and p.poll() is None: p.terminate()
    for n in (H, T, L): subprocess.run(f"ip netns pids {n} | xargs -r kill; ip netns del {n}", shell=True, stderr=subprocess.DEVNULL)
    shutil.rmtree(data, ignore_errors=True)
print("FAIL" if bad else "PASS"); sys.exit(bool(bad))
