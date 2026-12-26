// The standalone room server as its owner uses it: first start, the app joining, Ctrl+C, a restart, a taken port.
//   node tests/room_server.mjs <afterlight-server> <afterlight-devbridge> [port]
// Runs on Windows and Linux. Everything is written to a new temporary folder, and only programs it started are stopped.
import { spawn, spawnSync } from "node:child_process";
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
const print = (s) => /fingerprint: ([0-9a-f]{64})/.exec(s.out)?.[1];

try {
  mkdirSync(join(work, "cwd"));
  const env = { AFTERLIGHT_LISTEN: at, AFTERLIGHT_DATA: data }, cwd = join(work, "cwd");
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
  check("the owner's app joins with the printed link", !claimed.error, claimed.error);
  const again = await rpc(b, "conn.join", { link, ...who("thief") });
  check("the setup code works only once", !!again.error);
  const room = await api(a, "room.create", { name: "Friday film" });
  check("a room is made", !!room.id, room.error);
  const inv = await rpc(a, "invite.link", { room: room.id }), knock = await rpc(b, "conn.join", { link: inv.link, ...who("friend") });
  check("a friend knocks with an invitation", knock.waiting === true, JSON.stringify(knock));
  const asked = await api(a, "room.knocks", { room: room.id });
  const admit = await api(a, "room.admit", { room: room.id, user: asked[0]?.user?.id ?? "", yes: true });
  check("the owner lets them in", !admit.error, admit.error);
  check("the friend is in the room", !!(await until(async () => { const v = await api(b, "room.get", { room: room.id }); return !v.error; }, 5)));
  const said = await api(b, "chat.send", { room: room.id, text: "ready" });
  check("the friend writes in the chat", !said.error, said.error);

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
} catch (e) { check("the test ran to its end", false, e.stack); } finally {
  for (const p of running) p.kill();
  await wait(500);
  if (existsSync(work)) rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
console.log(bad ? `\n${bad} checks failed` : "\nAll checks passed");
process.exit(bad ? 1 : 0);
