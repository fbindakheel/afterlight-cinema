// Translates a whole film's subtitles with the real models on this PC, through the app's own engine, in a
// throwaway profile. Reports the longest wait without progress and how many runaway answers were stopped.
// Usage: node tests/translate_film.mjs <devbridge> <resources folder> <gemma4|hy-mt2> [--srt file.srt] [--lines 900] [--restart]
// --restart also kills the app in the middle and expects it to go on by itself. Nothing leaves this PC.
import { execFileSync, spawn } from "node:child_process"; import { copyFileSync, existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"; import { tmpdir } from "node:os"; import { join, resolve } from "node:path"; import assert from "node:assert/strict";
const args = process.argv.slice(2), opt = (n) => { const i = args.indexOf(n); return i < 0 ? null : args[i + 1]; }, [bridge, res, model] = [resolve(args[0]), resolve(args[1]), args[2]];
const dir = mkdtempSync(join(tmpdir(), "alt-")), port = 7461, wait = (ms) => new Promise((r) => setTimeout(r, ms)), t0 = Date.now(), say = (s) => console.log(`${((Date.now() - t0) / 1000).toFixed(0).padStart(5)} s  ${s}`);
const rpc = async (m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }), v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; }, api = (method, params = {}) => rpc("api", { method, params });
let k; const boot = async () => { k = spawn(bridge, [port, join(dir, "me"), dir], { stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, AFTERLIGHT_RESOURCES: res, RUST_LOG: "afterlight_engine=warn" } }); await new Promise((r, no) => { k.stdout.once("data", r); k.once("exit", () => no(new Error("the engine stopped"))); }); };
const tool = ["ffmpeg.exe", "bin/ffmpeg.exe"].map((x) => join(res, x)).find(existsSync) ?? "ffmpeg";
const who = ["Omar", "Mrs. Hale", "the captain", "your brother", "Nadia"], where = ["the harbor", "the old station", "room twelve", "the lighthouse", "Cairo"], said = [
  (a, b) => `Where were you last night, ${a}?`, (a, b) => `I waited at ${b} until dawn.`, () => "No, no, no, no!", () => "...", (a) => `- Is ${a} dead?\n- Don't be ridiculous.`, () => "♪ And the river keeps on rolling ♪", () => "[door slams]", (a, b) => `If ${a} finds out about ${b}, we're finished.`, () => "Ha ha ha ha!", () => "You're pulling my leg.", (a) => `Tell ${a} it was never about the money.`, () => "Hmm.", (a, b) => `Forty years I've lived in ${b}, and not once\nhas anybody asked me that.`, () => "Go! Go! Go!", () => "It's 9:45. We had a deal." ];
const at = (s) => new Date(s * 1000).toISOString().slice(11, 23).replace(".", ","), n = Number(opt("--lines") ?? 900);
let ok = false;
try {
  const film = join(dir, "Long Test (2020).mp4"); execFileSync(tool, ["-v", "error", "-f", "lavfi", "-i", `color=s=64x64:r=1:d=${Math.min(n * 6, 9000)}`, "-c:v", "mpeg4", film]);
  if (opt("--srt")) copyFileSync(opt("--srt"), join(dir, "Long Test (2020).en.srt")); else writeFileSync(join(dir, "Long Test (2020).en.srt"), Array.from({ length: n }, (_, i) => `${i + 1}\n${at(i * 6 + 1)} --> ${at(i * 6 + 5)}\n${said[(i * 7 + (i >> 4)) % said.length](who[i % 5], where[(i * 3) % 5])}\n`).join("\n"));
  await boot(); await rpc("settings.set", { host_port: 48461, peer_port: 48471, translator: model }); say(`translator: ${JSON.stringify(await rpc("ai.diagnose"))}`); const tried = await rpc("ai.test"); say(`test line: ${tried.ms} ms, ${tried.device}`);
  await rpc("conn.host", { username: "layla", display_name: "Layla", password: "moonlight-88" }); await api("room.create", { ask: false, name: "Test" }); const room = (await api("room.list"))[0].id; await rpc("share.add", { room, paths: [film] });
  let last = -1, since = Date.now(), worst = 0, cut = 0, restarted = !args.includes("--restart"), shown = 0;
  for (;;) {
    await wait(500); const j = (await rpc("subs.jobs").catch(() => []))[0]; if (!j) { assert.ok(Date.now() - since < 120000, "no job"); continue; }
    if (j.stage === "failed") throw new Error(j.error); const p = j.progress ?? 0; cut = Math.max(cut, (await rpc("ai.diagnose")).cut);
    if (p !== last) { worst = Math.max(worst, Date.now() - since); since = Date.now(); last = p; if (p - shown > 0.1) { shown = p; say(`${Math.round(p * 100)}%, ${cut} runaway answers stopped`); } }
    if (j.stage === "done") break;
    if (!restarted && p > 0.4 && p < 0.9) { restarted = true; say("killing the app"); const gone = new Promise((r) => k.once("exit", r)); k.kill("SIGKILL"); await gone; await boot(); const back = Date.now(); for (;;) { const x = (await rpc("subs.jobs"))[0]; if (x?.stage?.startsWith("translating")) { assert.ok(x.progress >= p - 0.05, `went back to ${x.progress} from ${p}`); break; } assert.ok(Date.now() - back < 90000, "it didn't go on after the restart"); await wait(200); } say("it went on from where it was"); }
    assert.ok(Date.now() - since < 400000, "no progress for over six minutes");
  }
  const m = (await api("media.list", { room }))[0], ar = m.subs.find((s) => s.lang === "ar"), en = m.subs.find((s) => s.lang === "en"), [a, b] = await Promise.all([ar, en].map(async (s) => (await rpc("subs.cues", { id: s.id })).cues)), same = a.filter((c) => b.some((x) => Math.abs(x.start - c.start) < 0.01)).length;
  console.log(JSON.stringify({ model, lines: b.length, arabic: a.length, keep_their_time: same, untranslated: ar.flagged, seconds: Math.round((Date.now() - t0) / 1000), longest_wait_s: +(worst / 1000).toFixed(1), runaways_stopped: cut })); assert.ok(a.length >= b.length * 0.95 && same >= a.length * 0.95); ok = true; console.log("PASS");
} catch (e) { console.error("FAIL", e.message); process.exitCode = 1; } finally { k?.kill(); await wait(800); if (ok || !args.includes("--keep")) rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); }
