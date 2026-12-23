// Shares, matches, corrects and replaces subtitles between separate app instances, each with its own
// real player, and reads back the line every player is showing.
// Usage: node tests/ui/subtitles.mjs <folder from make_speech_film.py> <screenshot dir>
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const [src, shots] = [resolve(process.argv[2]), resolve(process.argv[3])]; mkdirSync(shots, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "alc-")), kids = {}, errors = [], wait = (ms) => new Promise((r) => setTimeout(r, ms)), step = (s) => console.log("•", s);
const film = join(dir, "film"); mkdirSync(film); copyFileSync(join(src, "Harbor.Light.2019.720p.mkv"), join(film, "Harbor.Light.2019.720p.mkv"));
const truth = readFileSync(join(src, "truth.txt"), "utf8").trim().split("\n").map(Number);
const rpc = async (port, m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }); const v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; };
const api = (port, method, params = {}) => rpc(port, "api", { method, params });
const boot = async (name, port) => { const k = spawn(join(root, "target/debug/afterlight-devbridge"), [port, join(dir, name), join(root, "apps/desktop/dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"] }); kids[name] = k; await new Promise((r) => k.stdout.once("data", r)); await rpc(port, "settings.set", { host_port: 48000 + port % 100, peer_port: 48100 + port % 100 }); };
const stop = (name) => new Promise((r) => { kids[name].once("exit", r); kids[name].kill("SIGINT"); });
const until = async (what, f, ms = 30000) => { const end = Date.now() + ms; let last; for (;;) { try { last = await f(); if (last) return last; } catch (e) { last = e.message; } if (Date.now() > end) throw new Error(`${what}: ${JSON.stringify(last)}`); await wait(150); } };
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? "/usr/bin/google-chrome", args: ["--no-sandbox", "--autoplay-policy=no-user-gesture-required"] });
const ctx = {}; const page = async (name, port, size = { width: 1440, height: 900 }) => { const c = ctx[name] ??= await browser.newContext({ viewport: size }); const p = await c.newPage(); p.on("pageerror", (e) => errors.push(`${name}: ${e.message}`)); p.on("console", (m) => m.type() === "error" && !/Failed to load resource|ERR_/.test(m.text()) && errors.push(`${name}: ${m.text()}`)); await p.goto(`http://127.0.0.1:${port}/`); return p; };
const shot = (p, n) => p.screenshot({ path: join(shots, `${n}.png`) });
const line = async (port) => (await rpc(port, "player.tracks")).line, clean = (s) => (s ?? "").replace(/[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, "").trim();
let a, b, c, d, room, media;
try {
  await Promise.all([boot("layla", 7401), boot("omar", 7402), boot("sara", 7403), boot("adam", 7404)]);
  a = await page("layla", 7401); b = await page("omar", 7402); c = await page("sara", 7403, { width: 1100, height: 700 });
  step("host, room, film, two friends");
  await a.getByText("Host from this PC").click(); await a.getByLabel("Your name").fill("Layla"); await a.getByLabel("Username").fill("layla"); await a.getByLabel("Password").fill("moonlight-88"); await a.getByRole("button", { name: "Start hosting" }).click(); await a.getByRole("button", { name: "Done" }).click();
  await a.getByRole("button", { name: "Create room" }).first().click(); await a.getByLabel("Room name").fill("Harbor Night"); await a.getByRole("dialog").getByRole("button", { name: "Create room" }).click();
  await a.getByText("Drop a movie or a whole season here").waitFor(); room = (await api(7401, "room.list"))[0].id;
  await a.evaluate((f) => window.dispatchEvent(new CustomEvent("test-drop", { detail: [f] })), film);
  await a.getByRole("heading", { name: "Harbor Light" }).waitFor({ timeout: 60000 }); media = (await until("film ready", async () => (await api(7401, "media.list", { room }))[0], 60000)).id;
  const invite = async () => { await a.getByRole("button", { name: "Invite" }).click(); await a.getByRole("button", { name: "Create invitation" }).click(); const l = await a.getByLabel("Invitation link").inputValue(); await a.keyboard.press("Escape"); return l; };
  const join1 = async (p, link, name, user) => { await p.getByText("Join a friend").click(); await p.getByLabel("Invitation link or room code").fill(link); await p.getByRole("button", { name: "Continue" }).click(); await p.getByLabel("Your name").fill(name); await p.getByLabel("Username").fill(user); await p.getByLabel("Password").fill("lantern-boat-7"); await p.getByRole("button", { name: /Join|Create account/ }).last().click(); await p.getByRole("button", { name: "Done" }).click(); await p.getByRole("heading", { name: "Harbor Light", level: 3 }).waitFor({ timeout: 30000 }); };
  const link = await invite(); await join1(b, link, "Omar", "omar"); await join1(c, link, "سارة", "sara");
  await a.getByRole("button", { name: "Play Harbor Light for everyone" }).click({ force: true });
  for (const p of [a, b, c]) await p.getByText("Everyone's ready").waitFor({ timeout: 40000 });
  await a.waitForTimeout(1500); await a.keyboard.press("Space");
  const pick = [7, 28, 42, 63, 84], langs = { en: ["Where were you", "I waited", "The lamp went out", "Then we leave", "You always say", "This time"], ar: ["أين كنت", "انتظرتك", "انطفأ المصباح", "إذن نرحل", "أنت تقول", "هذه المرة"] };
  const seek = async (t) => { await api(7401, "play", { room, action: "seek", position: t }); };
  /** Every given player must show line i of the film within its real time, and nothing just before it. */
  const showing = async (ports, lang, note, only = pick) => { for (const i of only) { await seek(truth[i] + 0.45); for (const port of ports) await until(`${note}: line ${i} on ${port}`, async () => { const l = await line(port); return Math.abs(l.at - truth[i] - 0.45) < 0.2 && clean(l.text).startsWith(langs[lang][i % 6]) && clean(l.text).endsWith(String(i)) ? true : (() => { throw new Error(JSON.stringify(l)); })(); }, 9000); } };
  const subs = () => api(7401, "media.get", { id: media }).then((m) => m.subs), menu = async (p) => { await p.mouse.move(420 + Math.random() * 80, 300); await p.mouse.move(430, 310); await p.getByRole("button", { name: "Subtitles", exact: true }).click(); };
  const dropOn = (p, f) => p.evaluate((x) => window.dispatchEvent(new CustomEvent("test-drop", { detail: [x] })), join(src, f)), sw = (p, n, on) => p.getByRole("switch", { name: n }).evaluate((e, v) => { if ((e.getAttribute("aria-checked") === "true") !== v) e.click(); }, on);

  step("drop a late Arabic file in an old encoding: shared, matched, on every screen");
  await dropOn(a, "late5.ar.srt"); const dlg = a.getByRole("dialog"); await dlg.getByText("أنت تقول هذا دائمًا").waitFor(); await a.waitForTimeout(300); await shot(a, "01-import"); await dlg.getByRole("button", { name: "Add subtitles" }).click();
  await until("shared", async () => (await subs()).length === 1); await menu(a); await a.waitForTimeout(500); await shot(a, "02-matching");
  const t1 = await until("matched", async () => (await subs()).find((s) => s.pieces.length), 60000); assert.ok(Math.abs(t1.pieces[0].offset + 5) < 0.12, `offset ${t1.pieces[0].offset}`); assert.ok(t1.confidence >= 75);
  await a.waitForTimeout(700); await shot(a, "03-matched"); await a.keyboard.press("Escape"); await showing([7401, 7402, 7403], "ar", "after matching");
  step("one person turns them off, another moves them; nobody else notices");
  await c.mouse.move(300, 300); await c.keyboard.press("KeyS"); await b.mouse.move(300, 300); for (let i = 0; i < 3; i++) { await b.keyboard.press("KeyX"); await b.waitForTimeout(120); }
  await until("omar's delay", async () => Math.abs((await line(7402)).delay - 0.3) < 0.001); await until("sara is off", async () => !(await rpc(7403, "player.tracks")).tracks.some((t) => t.type === "sub" && t.selected)); assert.equal((await line(7401)).delay ?? 0, 0); await showing([7401], "ar", "layla unaffected", pick.slice(0, 2));
  step("a second language, only for Omar, then shared");
  await b.keyboard.press("KeyZ"); await b.keyboard.press("KeyZ"); await b.keyboard.press("KeyZ");
  await dropOn(b, "early10.en.srt"); await sw(b, "Share with everyone in the room", false); await b.waitForTimeout(200); await b.getByRole("dialog").getByRole("button", { name: "Add subtitles" }).click();
  await until("omar's own track matched", async () => (await rpc(7402, "subs.local", { hash: (await api(7401, "media.get", { id: media })).hash }))[0]?.pieces.length, 60000); assert.equal((await subs()).length, 1, "the room doesn't get private tracks");
  await showing([7402], "en", "omar sees his own", pick.slice(0, 2)); await showing([7401], "ar", "layla keeps Arabic", pick.slice(0, 1));
  await menu(b); await b.waitForTimeout(400); await shot(b, "04-private"); await b.getByRole("button", { name: "Options for English subtitles" }).click(); await b.getByRole("menuitem", { name: "Share with the room" }).click();
  const en = await until("shared english", async () => (await subs()).find((s) => s.lang === "en")); assert.ok(Math.abs(en.pieces[0].offset - 10) < 0.12, "timing travels with it"); await b.waitForTimeout(500); await shot(b, "05-shared"); await b.keyboard.press("Escape");
  await menu(c); await c.waitForTimeout(400); await shot(c, "06-small-window"); await c.locator("[data-track]", { hasText: "English" }).getByRole("radio").click(); await c.keyboard.press("Escape"); await showing([7403, 7402], "en", "sara picks it", pick.slice(1, 3));
  step("the whole room's timing, by hand");
  await menu(a); await a.getByRole("button", { name: "Timing" }).click(); await a.waitForTimeout(300); await a.getByRole("button", { name: "For everyone", exact: true }).click(); await a.getByRole("button", { name: "500 ms later" }).click(); await a.getByRole("button", { name: "100 ms later" }).click(); await until("room shift", async () => Math.abs((await subs()).find((s) => s.lang === "ar").shift - 0.6) < 0.001);
  await a.waitForTimeout(500); await shot(a, "07-timing"); await a.getByLabel("Exact delay in milliseconds").fill("-250"); await a.getByRole("button", { name: "Set", exact: true }).click(); await until("exact", async () => Math.abs((await subs()).find((s) => s.lang === "ar").shift + 0.25) < 0.001); await a.getByRole("button", { name: "Reset" }).click(); await until("reset", async () => (await subs()).find((s) => s.lang === "ar").shift === 0);
  step("undo the match, then restore it"); await a.getByRole("button", { name: "Undo the match" }).click(); await until("undone", async () => !(await subs()).find((s) => s.lang === "ar").pieces.length); await seek(truth[30] + 5.45); await until("late again", async () => clean((await line(7401)).text).startsWith(langs.ar[0]) && Math.abs((await line(7401)).at - truth[30] - 5.45) < 0.2, 9000);
  await a.getByRole("button", { name: "Match", exact: true }).click(); await until("again", async () => (await subs()).find((s) => s.lang === "ar").pieces.length, 30000); await a.keyboard.press("Escape"); await showing([7401], "ar", "matched again", pick.slice(0, 1));
  step("replace a track while it plays"); await api(7401, "play", { room, action: "play" }); await dropOn(b, "recap.en.srt"); await sw(b, "Share with everyone in the room", true); await b.getByRole("combobox", { name: "Add it as" }).or(b.getByRole("button", { name: "Add it as" })).first().click(); await b.getByRole("option", { name: /Replacement/ }).click(); await b.waitForTimeout(200); await shot(b, "08-replace"); await b.getByRole("dialog").getByRole("button", { name: "Add subtitles" }).click();
  const r2 = await until("replaced", async () => (await subs()).find((s) => s.id === en.id && s.rev > en.rev && s.pieces.length > 1), 60000); assert.equal((await subs()).length, 2, "no duplicate"); console.log("  parts:", JSON.stringify(r2.pieces)); await api(7401, "play", { room, action: "pause" }); await a.waitForTimeout(400); await showing([7402, 7403], "en", "after replacing");
  step("someone joins late"); await a.mouse.move(600, 440); await a.getByRole("button", { name: "Back to the room" }).click(); d = await page("adam", 7404); await join1(d, await invite(), "Adam", "adam"); await d.getByRole("button", { name: /^(Watch|Open player)$/ }).first().click().catch(() => {}); await until("adam is watching", async () => (await line(7404))?.at != null, 40000); await showing([7404], "ar", "late joiner", pick.slice(1, 3));
  step("a wrong file, a broken one, a hostile one");
  await dropOn(b, "another-film.en.srt"); await b.waitForTimeout(300); await b.getByRole("dialog").getByRole("button", { name: "Add subtitles" }).click(); await b.getByText("don't clearly fit this film").waitFor({ timeout: 60000 }); const wrong = (await subs()).at(-1); assert.deepEqual([wrong.pieces, wrong.shift], [[], 0], "left alone"); await menu(b); await b.waitForTimeout(400); await shot(b, "09-unsure");
  await b.locator("[data-track]", { hasText: "another-film" }).getByRole("button", { name: /Options/ }).click(); await b.getByRole("menuitem", { name: "Remove for everyone" }).click(); await until("removed", async () => (await subs()).length === 2); await b.keyboard.press("Escape");
  await dropOn(b, "broken.srt"); await b.getByRole("dialog").locator(".text-bad").waitFor(); await b.waitForTimeout(200); await shot(b, "10-broken"); await b.keyboard.press("Escape");
  await dropOn(b, "hostile.srt"); await b.getByRole("dialog").getByText("Hello").waitFor(); assert.equal(await b.getByRole("dialog").locator("img, script").count(), 0, "file text stays text"); await b.keyboard.press("Escape");
  step("another old encoding"); const fr = await rpc(7402, "subs.peek", { path: join(src, "french.srt") }); assert.equal(fr.lang, "fr"); assert.match(fr.sample.join(" "), /[éàê]/);
  step("the friend's app restarts"); await menu(b); await b.locator("[data-track]", { hasText: "English" }).getByRole("radio").click(); await b.keyboard.press("Escape"); await showing([7402], "en", "before"); await b.keyboard.press("KeyX"); await b.waitForTimeout(400); await b.close(); await stop("omar"); await boot("omar", 7402); b = await page("omar", 7402); await b.getByText("Harbor Night").first().click(); await b.getByRole("button", { name: /^(Watch|Open player)$/ }).first().click().catch(() => {}); await until("omar is back", async () => (await line(7402))?.at != null, 40000); await until("own delay kept", async () => Math.abs((await line(7402)).delay - 0.1) < 0.001); await b.mouse.move(300, 300); await b.keyboard.press("KeyZ"); await showing([7402], "en", "choice kept after a restart", pick.slice(0, 2));
  step("the host restarts"); await a.close(); await stop("layla"); await wait(800); await boot("layla", 7401); a = await page("layla", 7401); const again = await until("tracks kept", async () => { const s = await subs(); return s.length === 2 && s; }); assert.ok(again.every((s) => s.pieces.length), "timing kept"); await until("friends reconnect", async () => (await api(7403, "media.get", { id: media })).subs.length === 2, 60000);
  assert.deepEqual(errors, []); console.log("PASS");
} catch (e) { console.error("FAIL", e.stack.slice(0, 1800), errors.slice(0, 5)); let i = 0; for (const x of browser.contexts()) for (const p of x.pages()) await p.screenshot({ path: join(shots, `fail-${i++}.png`) }).catch(() => {}); process.exitCode = 1; } finally { await browser.close(); for (const k of Object.values(kids)) k.kill("SIGINT"); await wait(500); rmSync(dir, { recursive: true, force: true }); }
