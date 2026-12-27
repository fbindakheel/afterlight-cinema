// The standalone room server as its owner uses it: first start, the app joining, Ctrl+C, a restart, a taken port.
//   node tests/room_server.mjs <afterlight-server> <afterlight-devbridge> [port]
// Runs on Windows and Linux. Everything is written to a new temporary folder, and only programs it started are stopped.
import { spawn, spawnSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [server, bridge] = process.argv.slice(2, 4).map((p) => resolve(p)), port = Number(process.argv[4] ?? 47800), win = process.platform === "win32";
const work = mkdtempSync(join(tmpdir(), "afterlight-room-")), data = join(work, "new", "data"), at = `127.0.0.1:${port}`;
const running = new Set(), wait = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (what, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${what}${ok || seen === "" ? "" : `: ${seen}`}`); if (!ok) bad++; };
const until = async (f, secs = 20) => { const end = Date.now() + secs * 1000; for (;;) { const r = await f(); if (r) return r; if (Date.now() > end) return null; await wait(50); } };
/** Setup codes and links make their holder the owner, so not even this test shows them. */
const tidy = (t) => t.replace(/(only\): )\S+/g, "$1<hidden>").replace(/afterlight:\/\/join\/\S+/g, "afterlight://join/<hidden>");

function start(env, cwd = work) {
  const p = spawn(server, [], { cwd, env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"], windowsHide: true, detached: false });
  const s = { p, out: "", err: "", born: Date.now(), code: undefined };
  p.stdout.on("data", (d) => { s.out += d; }); p.stderr.on("data", (d) => { s.err += d; });
  s.end = new Promise((r) => p.on("close", (c, sig) => { s.code = sig ?? c; running.delete(p); r(s.code); }));
  running.add(p); return s;
}
/** Ctrl+C as a console sends it. Windows only delivers it from inside the program's own console. */
function ctrlC(p) {
  if (!win) { p.kill("SIGINT"); return; }
  const code = `$k = Add-Type -PassThru -Name K -Namespace W -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool FreeConsole(); [DllImport("kernel32.dll")] public static extern bool AttachConsole(uint p); [DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(IntPtr h, bool a); [DllImport("kernel32.dll")] public static extern bool GenerateConsoleCtrlEvent(uint e, uint g);'
    [void]$k::FreeConsole(); if (!$k::AttachConsole(${p.pid})) { exit 2 }; [void]$k::SetConsoleCtrlHandler([IntPtr]::Zero, $true); if (!$k::GenerateConsoleCtrlEvent(0, 0)) { exit 3 }; Start-Sleep -Milliseconds 300; [void]$k::FreeConsole(); exit 0`;
  const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", code], { windowsHide: true, stdio: "ignore" });
  check("Ctrl+C was delivered", r.status === 0, r.status);
}
const rpc = async (p, method, params = {}) => { const r = await fetch(`http://127.0.0.1:${p}/rpc/${method}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(params) }), b = await r.json(); return r.ok ? b : { error: b.error }; };
const api = (p, method, params = {}) => rpc(p, "api", { method, params });
async function app(name, p) {
  const c = spawn(bridge, [String(p), join(work, name), work], { cwd: work, stdio: "ignore", windowsHide: true });
  running.add(c); c.on("close", () => running.delete(c));
  if (!(await until(() => fetch(`http://127.0.0.1:${p}/rpc/conn.status`, { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }).then(() => true, () => false)))) throw new Error("the app didn't start");
  return p;
}
/** The code an authenticator app shows for this key. */
function totp(key, shift = 0) {
  const bits = [...key].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join(""), t = Buffer.alloc(8); t.writeBigInt64BE(BigInt(Math.floor(Date.now() / 30000) + shift));
  const h = createHmac("sha1", Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2)))).update(t).digest(), o = h[19] & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1e6).padStart(6, "0");
}
const print = (s) => /fingerprint: ([0-9a-f]{64})/.exec(s.out)?.[1];

try {
  mkdirSync(join(work, "cwd"));
  const env = { AFTERLIGHT_LISTEN: at, AFTERLIGHT_DATA: data, AFTERLIGHT_SETUP_STDOUT: "1" }, cwd = join(work, "cwd");
  const hidden = start({ ...env, AFTERLIGHT_DATA: join(work, "hidden"), AFTERLIGHT_SETUP_STDOUT: "0" }, cwd);
  await until(() => hidden.out.includes("Nobody owns this server yet") || hidden.code !== undefined);
  check("redirected output omits setup credentials by default",
    hidden.out.includes("Nobody owns this server yet") && !/setup code.*:|afterlight:\/\/join\//.test(hidden.out + hidden.err));
  hidden.p.kill();
  await hidden.end;
  console.log("\n1. First start, with a data folder that doesn't exist yet");
  let s = start(env, cwd);
  await until(() => s.out.includes("Listening on") || s.code !== undefined);
  const took = Date.now() - s.born;
  check(`"Listening on ${at}" after ${took} ms`, s.out.includes(`Listening on ${at}`), s.out + s.err);
  await until(() => /paste this.*\n/.test(s.out), 3);
  const fp = print(s), link = /afterlight:\/\/join\/\S+/.exec(s.out)?.[0];
  check("the fingerprint and setup code are printed", !!fp && /setup code.*: \S{19}/.test(s.out) && !!link);
  console.log(tidy(s.out).replace(/^/gm, "     | "));

  console.log("2. The app connects, makes a room, and a friend joins it");
  const [a, b] = [await app("owner", port + 11), await app("friend", port + 12)], who = (n) => ({ username: n, display_name: n, password: "a long enough one" });
  const claimed = await rpc(a, "conn.join", { link, ...who("owner") });
  check("the owner's app joins with the printed link, and has to turn on two-step sign-in", claimed.needs === "two", JSON.stringify(claimed));
  const early = await api(a, "room.create", { name: "Too early" });
  check("nothing works before that", /two-step/i.test(early.error ?? ""), JSON.stringify(early));
  const made = await api(a, "two.begin", { password: who("owner").password }), on = await api(a, "two.confirm", { code: totp(made.key) });
  check("two-step sign-in is on, with recovery codes", on.codes?.length === 10, on.error);
  check("the app is connected right after", !!(await until(async () => (await rpc(a, "conn.status")).current?.up, 8)));
  const off = await api(a, "two.off", { password: who("owner").password, code: on.codes[0] });
  check("and the owner can't turn it off again", !!off.error);
  const again = await rpc(b, "conn.join", { link, ...who("thief") });
  check("the setup code works only once", !!again.error);
  const room = await api(a, "room.create", { name: "Friday film" });
  check("a room is made", !!room.id, room.error);
  console.log("   Joining by address");
  const seen = await rpc(b, "conn.look", { text: at });
  check("the address alone shows the fingerprint to compare", seen.fp === fp && seen.sure === false && !seen.known, JSON.stringify(seen));
  const cut = async (what, text, want) => { const r = await rpc(b, "conn.look", { text }); check(what, want.test(r.error ?? ""), JSON.stringify(r)); };
  await cut("a different fingerprint in the invitation is refused", `Address: ${at}\nFingerprint: ${"ab".repeat(32)}`, /different server answers/);
  await cut("a port where nothing listens is explained", `127.0.0.1:${port + 7}`, /no room is open on that port/);
  await cut("another program is told apart", `127.0.0.1:${port + 11}`, /Something else answers/);
  await cut("nonsense is explained", "hello there, friend", /isn't an address/);
  const inv = await rpc(a, "invite.link", { room: room.id }), knock = await rpc(b, "conn.join", { addr: at, fp: seen.fp, code: inv.code, ...who("friend") });
  check("a friend knocks with the address and the room code", knock.waiting === true, JSON.stringify(knock));
  const asked = await api(a, "room.knocks", { room: room.id });
  const admit = await api(a, "room.admit", { room: room.id, user: asked[0]?.user?.id ?? "", yes: true });
  check("the owner lets them in", !admit.error, admit.error);
  check("the friend is in the room", !!(await until(async () => { const v = await api(b, "room.get", { room: room.id }); return !v.error; }, 5)));
  const said = await api(b, "chat.send", { room: room.id, text: "ready" });
  check("the friend writes in the chat", !said.error, said.error);
  const bridgeRequest = (body, headers = {}) => fetch(`http://127.0.0.1:${b}/rpc/conn.host`, {
    method: "POST", headers: { "content-type": "application/json", ...headers }, body,
  });
  check("bridge rejects a different browser origin before reading the body",
    (await bridgeRequest("not JSON", { origin: "http://127.0.0.1:1" })).status === 403);
  check("bridge rejects bodies above its byte limit",
    (await bridgeRequest(JSON.stringify({ password: "x".repeat(2 * 1024 * 1024) }))).status === 413);
  const marker = "synthetic-sensitive-value";
  const malformed = await bridgeRequest(JSON.stringify({ username: "test", display_name: "Test", password: [marker] }));
  check("bridge returns a fixed error for invalid credential types",
    malformed.status === 400 && (await malformed.json()).error === "Invalid request.");
  const before = await api(a, "room.get", { room: room.id });
  const update = { ...before, room: room.id };
  const invalid = await api(b, "room.update", { ...update, name: { marker } });
  const denied = await api(b, "room.update", { ...update, name: "Unauthorized change" });
  const noPlayback = await api(a, "room.update", { ...update, name: "Invalid change",
    rules: { ...before.rules, stream: false, download: false, local: false } });
  const after = await api(a, "room.get", { room: room.id });
  check("invalid and unauthorized requests from a signed-in member leave the room unchanged",
    invalid.error === "Invalid request." && /change room settings/.test(denied.error ?? "") &&
    /at least one way to watch/.test(noPlayback.error ?? "") && before.name === "Friday film" && after.name === before.name);

  const list = (await rpc(b, "conn.status")).hosts;
  check("the friend's app remembers the server", list.length === 1 && list[0].addr === at && list[0].signed, JSON.stringify(list));

  console.log("3. Ctrl+C with both still connected");
  const t = Date.now(); ctrlC(s.p); await Promise.race([s.end, wait(60_000)]);
  check(`it stopped by itself in ${Date.now() - t} ms, with code ${s.code}`, s.code === 0, s.code);
  console.log(tidy(s.out.slice(s.out.indexOf("Stopping"))).replace(/^/gm, "     | "));
  const files = readdirSync(data);
  check("everything is in one database file", files.includes("server.db") && !files.some((f) => f.endsWith("-wal") && statSync(join(data, f)).size > 0), files);
  check("nothing was written beside the data folder", readdirSync(cwd).length === 0, readdirSync(cwd));

  console.log("4. The second start, on the same data");
  s = start(env, cwd); await until(() => /fingerprint/.test(s.out) || s.code !== undefined); await wait(200);
  check("the same fingerprint", print(s) === fp, print(s));
  check("no setup code any more", !/setup code|join\//.test(s.out));
  console.log(tidy(s.out).replace(/^/gm, "     | "));
  const back = await until(async () => { const l = await api(b, "chat.list", { room: room.id }); return JSON.stringify(l).includes("ready") ? l : null; }, 40);
  check("the friend's app comes back by itself, with the room and the chat", !!back);

  console.log("5. A second copy on the same port, and other mistakes");
  const fails = async (what, e, want) => { const x = start({ ...env, ...e }, cwd); await Promise.race([x.end, wait(15_000)]); check(`${what}: code ${x.code}`, x.code === 1 && want.test(x.err), x.err + x.out); console.log(`     | ${x.err.trim()}`); };
  await fails("the same port", { AFTERLIGHT_DATA: join(work, "other") }, /port \d+ is already in use/);
  await fails("the same data on another port", { AFTERLIGHT_LISTEN: `127.0.0.1:${port + 1}` }, /already using the data folder/);
  await fails("an address that isn't one", { AFTERLIGHT_LISTEN: "nonsense" }, /AFTERLIGHT_LISTEN/);
  await fails("an address this PC doesn't have", { AFTERLIGHT_LISTEN: "192.0.2.77:47801", AFTERLIGHT_DATA: join(work, "third") }, /doesn't have the address/);
  check("the first copy wasn't disturbed", s.code === undefined && !(await api(a, "room.get", { room: room.id })).error);
  if (win) { const m = spawnSync("powershell", ["-NoProfile", "-Command", `[math]::Round((Get-Process -Id ${s.p.pid}).PeakWorkingSet64/1MB)`], { encoding: "utf8" }); console.log(`     memory at most: ${m.stdout.trim()} MB`); }
  ctrlC(s.p); await Promise.race([s.end, wait(60_000)]);
  check("it stopped cleanly again", s.code === 0, s.code);

  console.log("6. Somebody else answers at the same address");
  const fake = start({ ...env, AFTERLIGHT_DATA: join(work, "fake") }, cwd); await until(() => print(fake));
  const warned = await until(async () => { const c = (await rpc(b, "conn.status")).current; return c?.other ? c : null; }, 40);
  check("the friend's app notices and warns", !!warned && warned.up === false);
  const look = await rpc(b, "conn.look", { text: at });
  check("a new look says it's not the one from before", look.before?.fp === fp && look.fp === print(fake), JSON.stringify(look));
  check("the impostor never got a sign-in", !/signin|failed/.test(fake.out + fake.err));

  console.log("7. Run by another program, such as Server Hub");
  ctrlC(fake.p); await fake.end;
  const hub = spawn(server, [], { cwd, env: { ...process.env, ...env, AFTERLIGHT_ADMIN: "stdio" }, stdio: "pipe", windowsHide: true }), got = { out: "" }; running.add(hub);
  hub.stdout.on("data", (d) => { got.out += d; });
  let nth = 0;
  const ask = async (what, params) => { const id = ++nth; hub.stdin.write(JSON.stringify({ id, do: what, with: params }) + "\n"); const l = await until(() => got.out.split("\n").find((l) => l.startsWith("\u001eafterlight ") && l.includes(`"id":${id},`) || l.startsWith("\u001eafterlight ") && l.endsWith(`"id":${id}}`)), 10); return l && JSON.parse(l.slice(12)); };
  const st = await ask("status");
  check("it answers its status", st?.ok?.claimed === true && st.ok.fingerprint === fp && st.ok.people === 2, JSON.stringify(st));
  const mate = (await ask("people")).ok.people.find((p) => p.user.username === "friend");
  await until(async () => (await rpc(b, "conn.status")).current?.up, 20);
  await ask("block", { user: mate.user.id, on: true });
  check("someone blocked there is out at once", !!(await until(async () => (await api(b, "chat.list", { room: room.id })).error, 5)));
  hub.stdin.end();
  check("it stops by itself when that program is gone", (await Promise.race([new Promise((r) => hub.on("close", r)), wait(15_000)])) === 0);
} catch (e) { check("the test ran to its end", false, e.stack); } finally {
  for (const p of running) p.kill();
  await wait(500);
  if (process.env.KEEP) console.log(work); else if (existsSync(work)) rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
console.log(bad ? `\n${bad} checks failed` : "\nAll checks passed");
process.exit(bad ? 1 : 0);
