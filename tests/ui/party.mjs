// Drives three real app instances through a whole watch party in the actual interface.
// Usage: node tests/ui/party.mjs <media dir> <screenshot dir>
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { mkdirSync, readdirSync, rmSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const [media, shots] = [resolve(process.argv[2]), resolve(process.argv[3])]; mkdirSync(shots, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "alc-")), kids = [], bin = join(root, process.env.BRIDGE ?? "target/debug/afterlight-devbridge");
const person = async (name, port) => {
  const k = spawn(bin, [port, join(dir, name), join(root, "apps/desktop/dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"] }); kids.push(k);
  await new Promise((r) => k.stdout.once("data", r));
  await fetch(`http://127.0.0.1:${port}/rpc/settings.set`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ host_port: 48000 + port % 100, peer_port: 48100 + port % 100 }) });
};
const rpc = async (port, m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }); const v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; };
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox", "--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", "--autoplay-policy=no-user-gesture-required", "--disable-features=WebRtcHideLocalIpsWithMdns"] });
const errors = []; let a0;
const page = async (port, size = { width: 1440, height: 900 }) => { const c = await browser.newContext({ viewport: size, permissions: ["microphone", "clipboard-read", "clipboard-write"] }); const p = await c.newPage(); p.on("pageerror", (e) => errors.push(`${port}: ${e.message}`)); p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(`${port}: ${m.text()}`)); await p.goto(`http://127.0.0.1:${port}/`); return p; };
const shot = (p, n) => p.screenshot({ path: join(shots, `${n}.png`) });
const step = (s) => console.log("•", s);
try {
  await Promise.all([person("layla", 7001), person("omar", 7002), person("sara", 7003)]);
  const a = a0 = await page(7001), b = await page(7002), c = await page(7003);
  step("host onboarding"); await a.getByText("Host from this PC").waitFor(); await shot(a, "01-welcome");
  await a.getByText("Host from this PC").click(); await a.getByLabel("Your name").fill("Layla"); await a.getByLabel("Username").fill("layla"); await a.getByLabel("Password").fill("moonlight-88"); await a.getByRole("button", { name: "Start hosting" }).click();
  await a.getByRole("button", { name: "Done" }).waitFor(); await a.waitForTimeout(500); await shot(a, "01b-setup"); await a.getByRole("button", { name: "Done" }).click();
  step("create room"); await a.getByRole("button", { name: "Create room" }).first().click(); await a.getByLabel("Room name").fill("Thursday Screening"); await a.getByLabel("Description (optional)").fill("Bring snacks"); await a.getByRole("dialog").getByRole("button", { name: "Create room" }).click();
  await a.getByText("Drop a movie or a whole season here").waitFor(); await a.waitForTimeout(300); await shot(a, "02-empty-room");
  step("share a folder"); a.once("dialog", (d) => d.accept(media)); await a.getByRole("button", { name: "Share folder" }).click();
  await a.getByRole("heading", { name: "The Salt Road" }).waitFor({ timeout: 60000 }); await a.getByText("Queue all").waitFor({ timeout: 60000 });
  step("invite and join"); const invite = async () => { await a.getByRole("button", { name: "Invite" }).click(); await a.getByRole("button", { name: "Create invitation" }).click(); const l = await a.getByLabel("Invitation link").inputValue(); await a.keyboard.press("Escape"); return l; };
  const join1 = async (p, link, name, user) => { await p.getByText("Join a friend").click(); await p.getByLabel("Invitation, address or room code").fill(link); await p.getByRole("button", { name: "Continue" }).click(); await p.getByLabel("Your name").fill(name); await p.getByLabel("Username").fill(user); await p.getByLabel("Password").fill("starlight-99"); await p.getByRole("button", { name: "Create account and join" }).click(); await p.getByRole("button", { name: "Done" }).click(); await a.getByRole("button", { name: "Let in" }).click(); await p.getByRole("heading", { name: "The Salt Road" }).waitFor({ timeout: 20000 }); };
  const link = await invite(); assert.match(link, /^afterlight:\/\/join\//); await join1(b, link, "Omar", "omar"); await join1(c, link, "سارة", "sara");
  step("chat"); const say = async (p, t) => { await p.getByLabel("Message", { exact: true }).fill(t); await p.keyboard.press("Enter"); await a.getByText(t).first().waitFor(); };
  await say(b, "Popcorn is ready"); await say(c, "وأخيرًا! ليلة الخميس وصلت 🎬"); await say(a, "Salt Road first, then the lanterns, @omar"); await say(b, "deal");
  step("queue a season"); await a.getByText("Queue all").click(); await a.getByRole("tab", { name: /Queue 3/ }).waitFor();
  step("download"); const dl = c.locator("h3", { hasText: "Low Tide" }).locator("xpath=ancestor::div[contains(@class,'group')][1]"); await dl.getByRole("button", { name: "Download original" }).click(); await a.getByText("wants to keep a copy of").first().waitFor({ timeout: 10000 }); await a.getByRole("button", { name: "Allow", exact: true }).first().click(); await dl.getByText("On this PC").waitFor({ timeout: 30000 });
  await shot(a, "03-room");
  step("start"); await a.getByRole("button", { name: "Play The Salt Road for everyone" }).click({ force: true }); for (const p of [b, c]) await p.getByRole("button", { name: "Stream now" }).click();
  for (const p of [a, b, c]) await p.getByText("Everyone's ready").waitFor({ timeout: 30000 });
  await a.waitForTimeout(3500); const pos = async () => { const rooms = await rpc(7001, "api", { method: "room.list" }); return Promise.all([7001, 7002, 7003].map((x) => rpc(x, "player.tracks").then(() => rooms))); }; await pos();
  await a.mouse.move(600, 500); await a.waitForTimeout(200); await shot(a, "04-player");
  step("pause from another person"); await b.mouse.move(500, 400); await b.keyboard.press("Space"); await a.getByRole("button", { name: "Play", exact: true }).waitFor({ timeout: 4000 });
  await b.keyboard.press("ArrowRight"); await b.waitForTimeout(700); await b.keyboard.press("Space"); await a.getByRole("button", { name: "Pause", exact: true }).waitFor({ timeout: 4000 });
  step("voice"); for (const p of [a, b, c]) await p.mouse.move(400 + Math.random() * 50, 300); for (const p of [a, b, c]) { await p.mouse.move(500, 310); await p.getByRole("button", { name: /Join voice/ }).click(); }
  await a.waitForTimeout(5000);
  step("panel, subtitles menu"); await a.mouse.move(610, 420); await a.getByRole("button", { name: "Chat and people" }).click(); await a.getByRole("tab", { name: /People/ }).click(); await a.waitForTimeout(3500); await a.mouse.move(600, 430); await a.getByRole("button", { name: "Subtitles", exact: true }).click(); await a.getByRole("button", { name: "Both", exact: true }).click(); await a.waitForTimeout(500); await shot(a, "05-player-panel");
  const ms = await a.locator("li .num", { hasText: / ms$/ }).count(); assert.equal(ms, 2, "voice should be connected to both friends"); await a.keyboard.press("Escape");
  step("back to room with mini player"); await a.getByRole("tab", { name: "Chat" }).click(); await a.mouse.move(600, 440); await a.getByRole("button", { name: "Back to the room" }).click(); await a.waitForTimeout(400); await shot(a, "06-room-playing");
  await a.locator("button", { hasText: "AR + EN" }).first().click(); await a.waitForTimeout(400); await shot(a, "07-subtitles"); await a.getByRole("button", { name: /^Options for/ }).first().click(); await a.getByRole("menuitem", { name: "Edit lines" }).click(); await a.waitForTimeout(600); await shot(a, "08-editor"); await a.keyboard.press("Escape");
  await a.getByRole("button", { name: "Room settings" }).click(); await a.waitForTimeout(300); await shot(a, "09-room-settings"); await a.keyboard.press("Escape");
  step("watchlist"); await a.getByRole("button", { name: "Watchlist" }).click(); const room = (await rpc(7001, "api", { method: "room.list" }))[0].id;
  for (const [i, w] of [["Glass Harbor", "movie", "Drama", 2018, 118], ["Nine Winters", "tv", "Thriller", 2022, 48], ["Moth Season", "anime", "Fantasy", 2023, 24], ["قافلة الصباح", "movie", "Adventure", 2016, 132]].entries()) { const r = await rpc([7001, 7002, 7003, 7003][i], "api", { method: "watch.add", params: { room, title: w[0], kind: w[1], genre: w[2], year: w[3], minutes: w[4], note: "" } }); if (i === 2) for (const x of [7001, 7002]) await rpc(x, "api", { method: "watch.vote", params: { id: r.id } }); }
  await a.getByText("Glass Harbor").waitFor(); await a.getByRole("button", { name: /Pick from 4/ }).click(); await a.waitForTimeout(400); await shot(a, "10-watchlist");
  await a.setViewportSize({ width: 1440, height: 900 }); for (const [n, f] of [["Home", "11-home"], ["Downloads", "12-downloads"], ["Watch History", "13-history"], ["Friends", "14-friends"]]) { const p = n === "Downloads" ? c : a; if (p === c) { await c.mouse.move(500, 380); await c.getByRole("button", { name: "Back to the room" }).click(); } await p.getByRole("button", { name: n, exact: true }).click(); await p.waitForTimeout(700); await shot(p, f); }
  await a.getByRole("button", { name: "Settings", exact: true }).click(); for (const [n, f] of [["Profile", "15-profile"], ["Appearance and keys", "16-appearance"], ["Subtitles", "17-set-subtitles"], ["Voice", "18-set-voice"], ["Transfers and performance", "19-transfers"], ["Hosting", "20-hosting"]]) { await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: n }).click(); await a.waitForTimeout(350); await shot(a, f); }
  assert.deepEqual(errors, [], "no page errors"); console.log("PASS");
} catch (e) { console.error("FAIL", e.message.slice(0, 1200)); let i = 0; for (const c of browser.contexts()) for (const p of c.pages()) await p.screenshot({ path: join(shots, `fail-${i++}.png`) }); console.error(errors); try { const r = (await rpc(7001, 'api', { method: 'room.list' }))[0]; const g = await rpc(7001, 'api', { method: 'room.get', params: { room: r.id } }); console.error(g.members.map((m) => [m.user.username, m.ready, m.in_room, m.progress]), g.playback, (await a0.locator('header').innerText())); } catch (x) { console.error(x.message); } process.exitCode = 1; }
finally { await browser.close(); kids.forEach((k) => k.kill("SIGINT")); rmSync(dir, { recursive: true, force: true }); }
