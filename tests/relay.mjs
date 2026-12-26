// A film passed on by the room server, for people who can't reach each other: several viewers, a stuck one, a limit, and what it costs.
//   node tests/relay.mjs [afterlight-server] [afterlight-devbridge]      Linux, FFmpeg, about a minute and a half
import { spawn, execFileSync } from "node:child_process";
import { createHash, createHmac } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import https from "node:https";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
const root = resolve(import.meta.dirname, ".."), [server, bridge] = [process.argv[2] ?? join(root, "target/debug/afterlight-server"), process.argv[3] ?? join(root, "target/debug/afterlight-devbridge")].map((p) => resolve(p));
const work = mkdtempSync(join(tmpdir(), "relay-")), port = 48790, at = `127.0.0.1:${port}`, wait = (ms) => new Promise((r) => setTimeout(r, ms)), kids = [];
let bad = 0; const check = (what, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : `: ${seen}`}`); if (!ok) bad++; };
const until = async (f, secs = 20) => { const end = Date.now() + secs * 1000; for (;;) { const r = await f(); if (r) return r; if (Date.now() > end) return null; await wait(100); } };
const totp = (key) => { const b = [...key].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join(""), t = Buffer.alloc(8); t.writeBigInt64BE(BigInt(Math.floor(Date.now() / 30000))); const h = createHmac("sha1", Buffer.from(b.match(/.{8}/g).map((x) => parseInt(x, 2)))).update(t).digest(); return String((h.readUInt32BE(h[19] & 15) & 0x7fffffff) % 1e6).padStart(6, "0"); };
/** Trusts this server's own certificate and no other, as the app does. */
let agent;
const trust = () => { const pem = `-----BEGIN CERTIFICATE-----\n${readFileSync(join(work, "data/server.crt")).toString("base64")}\n-----END CERTIFICATE-----\n`; agent = new https.Agent({ ca: pem, checkServerIdentity: () => undefined, keepAlive: true, maxSockets: 200 }); };
/** A viewer without the app, so the test decides what is read and when. Its server is this test's own. */
const call = (method, path, { token, body, headers = {}, hold } = {}) => new Promise((done, fail) => {
  const q = https.request({ host: "127.0.0.1", port, path, method, agent, headers: { "x-afterlight-wire": "3", ...(token && { authorization: `Bearer ${token}` }), ...(body && { "content-type": "application/json" }), ...headers } }, (r) => { if (hold) { r.pause(); r.on("error", () => {}); done({ status: r.statusCode, r }); return; } const l = []; r.on("data", (d) => l.push(d)); r.on("end", () => done({ status: r.statusCode, body: Buffer.concat(l) })); r.on("error", fail); });
  q.on("error", fail); q.end(body && JSON.stringify(body));
});
const api = async (token, m, p = {}) => { const r = await call("POST", `/api/${m}`, { token, body: p }); const v = JSON.parse(r.body || "null"); if (r.status !== 200) throw new Error(`${m}: ${r.status} ${v?.error}`); return v; };
const rpc = async (m, p = {}) => { const r = await fetch(`http://127.0.0.1:7441/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }), v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; };
try {
  const film = join(work, "Loud.Noise.2024.mkv"); execFileSync("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=24:d=14,noise=alls=60:allf=t", "-c:v", "mpeg2video", "-b:v", "45M", "-maxrate", "45M", "-bufsize", "20M", film]);
  const bytes = readFileSync(film), size = bytes.length, sum = createHash("sha256").update(bytes).digest("hex");
  const k = spawn(server, [], { cwd: work, env: { ...process.env, AFTERLIGHT_LISTEN: at, AFTERLIGHT_DATA: join(work, "data"), AFTERLIGHT_ADMIN: "stdio" }, stdio: ["pipe", "pipe", "inherit"] }); kids.push(k);
  let out = "", nth = 0; k.stdout.on("data", (d) => { out += d; });
  const ask = async (what, params) => { const id = ++nth; k.stdin.write(JSON.stringify({ id, do: what, with: params }) + "\n"); const v = await until(() => out.split("\n").filter((l) => l.startsWith("\u001eafterlight ")).map((l) => JSON.parse(l.slice(12))).find((x) => x.id === id), 10); if (!v || v.error) throw new Error(`${what}: ${v?.error}`); return v.ok; };
  await until(() => out.includes("Listening on")); trust();
  const proc = (f, re) => Number(re.exec(readFileSync(`/proc/${k.pid}/${f}`, "utf8"))[1]), mb = (what = "VmRSS") => Math.round(proc("status", new RegExp(`${what}:\\s+(\\d+)`)) / 1024), cpu = () => { const f = readFileSync(`/proc/${k.pid}/stat`, "utf8").split(") ")[1].split(" "); return (Number(f[11]) + Number(f[12])) / 100; }, written = () => proc("io", /write_bytes: (\d+)/);
  console.log(`     nobody there: ${mb()} MB`);
  const o = spawn(bridge, ["7441", join(work, "owner"), work], { cwd: work, stdio: ["ignore", "pipe", "ignore"] }); kids.push(o); await new Promise((r) => o.stdout.once("data", r)); await rpc("settings.set", { host_port: 48791, peer_port: 48792 });
  const { code } = await ask("setup_new"), { fingerprint } = await ask("status"), password = "a long enough one"; await rpc("conn.join", { addr: at, fp: fingerprint, code, username: "owner", display_name: "Owner", password });
  const up = (method, params) => rpc("api", { method, params }), { key } = await up("two.begin", { password }); await up("two.confirm", { code: totp(key) }); await until(async () => (await rpc("conn.status")).current?.up);
  const room = (await up("room.create", { name: "Relay", ask: false })).id; await rpc("share.add", { room, paths: [film] }); const m = await until(async () => (await up("media.list", { room }))[0], 40); const source = (await up("room.get", { room })).members[0].user.id, invite = (await rpc("invite.link", { room })).code;
  const viewers = []; for (const n of ["v1", "v2", "v3", "v4", "stuck"]) { const r = await api(null, "register", { username: n.padEnd(4, "x"), display_name: n, password, code: invite }); viewers.push(r.token); await api(r.token, "room.join", { code: invite }); }
  const piece = (token, from, to, more) => call("GET", `/relay/${m.id}/${source}`, { token, headers: { "x-afterlight-keep": "0", range: `bytes=${from}-${to}` }, ...more }), P = 4 << 20;
  const watch = async (token, most = size) => { const h = createHash("sha256"); let got = 0; for (let i = 0; i < most; i += P * 3) { const l = await Promise.all([0, 1, 2].filter((x) => i + x * P < most).map((x) => piece(token, i + x * P, Math.min(most, i + (x + 1) * P) - 1))); for (const x of l) { if (x.status !== 206) throw new Error(`a piece: ${x.status} ${x.body}`); h.update(x.body); got += x.body.length; } } return { got, sum: h.digest("hex") }; };
  const lag = async (during) => { const l = []; let on = true; const end = during.finally(() => { on = false; }); while (on) { const t = performance.now(); await api(viewers[0], "room.list"); l.push(performance.now() - t); await wait(50); } l.sort((a, b) => a - b); return [await end, l]; };

  const [c0, w0, t0] = [cpu(), written(), Date.now()], [l, slow] = await lag(Promise.all(viewers.slice(0, 4).map((v) => watch(v)))), secs = (Date.now() - t0) / 1000;
  check(`four people get the whole film of ${Math.round(size / 1e6)} MB, byte for byte`, l.every((x) => x.got === size && x.sum === sum), JSON.stringify(l.map((x) => x.got)));
  console.log(`     ${Math.round(4 * size * 8 / 1e6 / secs)} Mbit/s through it, ${Math.round((cpu() - c0) / secs * 100)}% of one core, ${mb("VmHWM")} MB at most, answers took ${slow.at(-1).toFixed(0)} ms at worst, wrote ${Math.round((written() - w0) / 1024)} KB to the disk`);
  check("the film isn't kept in memory", mb("VmHWM") < 120, mb("VmHWM")); check("nor on the disk", written() - w0 < 2e6, written() - w0); check("the server keeps answering", slow.at(-1) < 500, slow.at(-1));
  let st = await ask("status"); check("it counts what it passed on", st.relay.bytes >= 4 * size && st.relay.active === 0, JSON.stringify(st.relay));

  const before = mb(), held = await Promise.all(Array.from({ length: 24 }, (_, i) => piece(viewers[4], i * 1e5, i * 1e5 + 10 * P, { hold: true }))); await wait(1500);
  check("someone who asks and doesn't read holds little memory", held.every((x) => x.status === 206) && mb() - before < 60, `${held.map((x) => x.status)} ${mb() - before} MB`); console.log(`     24 stuck requests: ${mb() - before} MB more`);
  check("and can't ask for more", (await piece(viewers[4], 0, 9)).status === 429); const ok = await watch(viewers[1], P * 4); check("others go on watching", ok.got === P * 4);
  const freed = Date.now(); check("the stuck ones are ended after about a minute", !!(await until(async () => (await ask("status")).relay.active === 0, 80)), JSON.stringify((await ask("status")).relay)); console.log(`     after ${Math.round((Date.now() - freed) / 1000)} s`); held.forEach((x) => x.r.destroy());

  await ask("relay_limit", { mbps: 80 }); const t1 = Date.now(); await Promise.all(viewers.slice(0, 4).map((v) => watch(v, P * 3))); const rate = 4 * P * 3 * 8 / 1e6 / ((Date.now() - t1) / 1000);
  check(`a limit of 80 Mbit/s holds for everyone together: ${rate.toFixed(0)}`, rate < 88 && rate > 55, rate);
  k.stdin.end(); check("it stops when told", (await Promise.race([new Promise((r) => k.on("close", r)), wait(15000)])) === 0);
} catch (e) { check("the test ran to its end", false, e.stack); } finally { for (const p of kids) p.kill(); await wait(300); rmSync(work, { recursive: true, force: true }); }
console.log(bad ? "FAIL" : "PASS"); process.exit(bad ? 1 : 0);
