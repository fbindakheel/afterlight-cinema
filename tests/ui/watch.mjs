// Four people, four ways to watch, in the actual interface: choosing, waiting, allowing, starting, switching, and a film alone afterwards.
// Usage: node tests/ui/watch.mjs <media dir> <screenshot dir>
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, rmSync, mkdtempSync } from "node:fs";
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
const page = async (port, size = { width: 1440, height: 900 }) => { const c = await browser.newContext({ viewport: size, permissions: ["microphone", "clipboard-read", "clipboard-write"] }); const p = await c.newPage(); p.on("pageerror", (e) => errors.push(`${port}: ${e.message}`)); p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(`${port}: ${m.text()}`)); if (port === 7012) await p.addInitScript(() => { const now = Date.now.bind(Date); Date.now = () => now() - 5000; }); await p.goto(`http://127.0.0.1:${port}/`); return p; };
const shot = (p, n) => p.screenshot({ path: join(shots, `${n}.png`) });
const step = (s) => console.log("•", s);
try {
  await Promise.all([person("layla", 7011), person("omar", 7012), person("sara", 7013), person("ali", 7014)]);
  const a = a0 = await page(7011), b = await page(7012), c = await page(7013), d = await page(7014), all = [a, b, c, d];
  await a.getByText("Host from this PC").click(); await a.getByLabel("Your name").fill("Layla"); await a.getByLabel("Username").fill("layla"); await a.getByLabel("Password").fill("moonlight-88"); await a.getByRole("button", { name: "Start hosting" }).click(); await a.getByRole("button", { name: "Done" }).click();
  const room = (await rpc(7011, "api", { method: "room.create", params: { ask: false, name: "Thursday Screening" } })).id;
  const { link } = await rpc(7011, "invite.link", { room, hours: 24 });
  for (const [p, name, user] of [[b, "Omar", "omar"], [c, "سارة", "sara"], [d, "Ali", "ali"]]) { await p.getByText("Join a friend").click(); await p.getByLabel("Invitation, address or room code").fill(link); await p.getByRole("button", { name: "Continue" }).click(); await p.getByLabel("Your name").fill(name); await p.getByLabel("Username").fill(user); await p.getByLabel("Password").fill("starlight-99"); await p.getByRole("button", { name: "Create account and join" }).click(); await p.getByRole("button", { name: "Done" }).click(); await p.getByText("Drop a movie or a whole season here").waitFor({ timeout: 20000 }); }
  await a.getByRole("button", { name: /My Rooms/ }).click(); await a.locator("main").getByText("Thursday Screening").first().click();
  const film = join(media, "The.Salt.Road.2021.1080p.mkv"), own = join(dir, "salt road, my copy.mkv"); copyFileSync(film, own);
  await rpc(7011, "share.add", { room, paths: [film, join(media, "Low.Tide.2019.720p.mp4")] });
  for (const p of all) { await p.getByRole("heading", { name: "The Salt Road" }).waitFor({ timeout: 60000 }); await p.getByRole("heading", { name: "Low Tide" }).waitFor({ timeout: 60000 }); }
  await rpc(7013, "settings.set", { down_limit_kbps: 600 });

  step("everyone is asked, nobody is sent anywhere without choosing"); await a.getByRole("button", { name: "Play The Salt Road for everyone" }).click({ force: true });
  for (const p of [b, c, d]) await p.getByRole("heading", { name: "Choose how to watch" }).waitFor({ timeout: 10000 });
  await a.getByText(/Starts when everyone is ready/).waitFor(); assert.equal(await a.getByRole("heading", { name: "Choose how to watch" }).count(), 0, "the host already has the film");
  await b.getByText(/The film needs about/).waitFor({ timeout: 15000 }); await b.waitForTimeout(400); await shot(b, "01-choose");
  await b.setViewportSize({ width: 980, height: 620 }); await b.waitForTimeout(300); await shot(b, "02-choose-smallest-window"); assert.ok(await b.getByRole("button", { name: "Choose a file" }).isVisible()); await b.setViewportSize({ width: 1440, height: 900 });
  step("stream"); await b.getByRole("button", { name: "Stream now" }).click(); await b.getByText(/Starts when everyone is ready/).waitFor();
  step("own copy, first the wrong one"); d.once("dialog", (x) => x.accept(join(media, "Low.Tide.2019.720p.mp4"))); await d.getByRole("button", { name: "Choose a file" }).click(); await d.getByText(/another cut, another episode or another film|doesn't match/).waitFor({ timeout: 20000 }); await shot(d, "03-wrong-file");
  d.once("dialog", (x) => x.accept(own)); await d.getByRole("button", { name: "Choose a file" }).click(); await d.getByText(/Starts when everyone is ready/).waitFor({ timeout: 20000 });
  step("download needs the host's yes"); await c.getByRole("button", { name: "Download and watch" }).click(); await a.getByText("wants to keep a copy of").last().waitFor({ timeout: 10000 }); await c.getByText("Waiting for the host to allow a download").last().waitFor(); await a.waitForTimeout(500); await shot(a, "04-lobby-asked");
  await a.getByRole("button", { name: "Allow", exact: true }).last().click(); await a.getByText(/Downloading [1-9]\d?%/).last().waitFor({ timeout: 30000 }); await a.waitForTimeout(2500); await shot(a, "05-lobby-downloading"); await shot(c, "06-lobby-from-the-downloader");
  await a.getByText("Waiting for 1").waitFor();
  step("starts together by itself"); await rpc(7013, "settings.set", { down_limit_kbps: 0 }); await Promise.all(all.map((p) => p.getByText("Starting together").waitFor({ timeout: 40000 }))); await shot(a, "07-countdown");
  // Omar's browser clock is five seconds slow, which used to leave his countdown on screen over a film that had begun.
  const looks = []; for (let i = 0; i < 60; i++) { looks.push(await Promise.all(all.map((p, k) => Promise.all([p.evaluate(() => document.querySelector("[role=timer]")?.textContent ?? ""), rpc(7011 + k, "player.tracks").then((x) => x.line.at ?? 0)])))); if (looks.at(-1).every(([n, at]) => !n && at > 0.3)) break; await a.waitForTimeout(100); }
  const early = looks.filter((l) => l.some(([n]) => +n > 1) && l.some(([, at]) => at > 0.15)); assert.deepEqual(early, [], "no film moves while anyone still counts"); assert.ok(looks.every((l) => { const n = l.map(([x]) => +x); return Math.max(...n) - Math.min(...n) <= 1; }), JSON.stringify(looks)); assert.ok(looks.at(-1).every(([n]) => !n), "every countdown ended");
  console.log("  countdowns:", looks.map((l) => l.map(([n]) => n || "-").join("")).join(" "));
  for (const p of all) { await p.mouse.move(500, 400); await p.getByRole("button", { name: "Pause", exact: true }).waitFor({ timeout: 15000 }); }
  await a.waitForTimeout(3000); const at = await Promise.all([7011, 7012, 7013, 7014].map(async (p) => (await rpc(p, "player.tracks")).line.at)); console.log("  places:", at.map((x) => x.toFixed(2)).join(" ")); assert.ok(Math.max(...at) - Math.min(...at) < 0.4);
  step("who watches how"); await a.mouse.move(520, 410); await a.getByRole("button", { name: /ready$|Everyone's ready/ }).click(); await a.getByText(/Streaming/).first().waitFor(); await a.getByText(/Own copy/).first().waitFor(); await a.waitForTimeout(300); await shot(a, "08-player-people"); await a.keyboard.press("Escape");
  step("switch from streaming to a file, in place"); await b.mouse.move(520, 410); await b.getByRole("button", { name: "How I'm watching" }).click(); await b.getByText("Straight from the host").waitFor(); await shot(b, "09-how"); await b.getByRole("button", { name: "Change how I watch" }).click(); await b.getByRole("button", { name: "Keep watching as now" }).waitFor(); await b.waitForTimeout(500); await shot(b, "10-change");
  b.once("dialog", (x) => x.accept(own)); await b.getByRole("button", { name: /Choose (a|another) file/ }).click(); await b.getByRole("heading", { name: "Choose how to watch" }).waitFor({ state: "detached", timeout: 20000 }); await b.waitForTimeout(2500); const [x, y] = await Promise.all([7011, 7012].map(async (p) => (await rpc(p, "player.tracks")).line.at)); assert.ok(Math.abs(x - y) < 0.4, `${x} ${y}`); assert.equal((await rpc(7012, "watch.state")).how, "local");
  step("settings and pages"); await a.mouse.move(520, 420); await a.getByRole("button", { name: "Back to the room" }).click(); await a.getByRole("button", { name: "Room settings" }).click(); await a.getByRole("switch", { name: "Ask me before each download" }).scrollIntoViewIfNeeded(); await a.waitForTimeout(300); await shot(a, "11-room-rules"); await a.keyboard.press("Escape");
  await a.getByRole("button", { name: "Settings", exact: true }).click(); for (const [n, f] of [["Hosting", "12-hosting"], ["Transfers and performance", "13-transfers"]]) { await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: n }).click(); await a.waitForTimeout(n === "Hosting" ? 4500 : 400); await shot(a, f); }
  await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: "Hosting" }).click(); await a.getByRole("button", { name: "Show me how" }).click(); await a.waitForTimeout(300); await shot(a, "14-tailscale-guide"); await a.keyboard.press("Escape");
  await b.mouse.move(520, 430); await b.getByRole("button", { name: "Back to the room" }).click(); await b.getByRole("button", { name: "Settings", exact: true }).click(); await b.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: "Hosting" }).click(); await b.getByRole("button", { name: "Test", exact: true }).click(); await b.getByText(/reaches you at/).waitFor({ timeout: 20000 }); await shot(b, "15-connection-test");
  step("the kept film alone, with the host gone"); await c.mouse.move(520, 430); await c.getByRole("button", { name: "Back to the room" }).click(); kids[0].kill("SIGINT"); await c.getByRole("button", { name: "Downloads", exact: true }).click(); await c.getByRole("button", { name: /^(Watch|Continue)$/ }).waitFor({ timeout: 10000 }); await c.waitForTimeout(500); await shot(c, "16-library");
  await c.getByRole("button", { name: /^(Watch|Continue)$/ }).click(); await c.mouse.move(520, 410); await c.getByRole("button", { name: "Pause", exact: true }).waitFor({ timeout: 10000 }); await c.waitForTimeout(1200); await shot(c, "17-alone"); await c.keyboard.press("Space"); await c.getByRole("button", { name: "Play", exact: true }).waitFor({ timeout: 4000 }); await c.keyboard.press("Escape"); await c.getByRole("heading", { name: "Downloads" }).waitFor();
  assert.deepEqual(errors, [], "no page errors"); console.log("PASS");
} catch (e) { console.error("FAIL", e.message.slice(0, 1200)); let i = 0; for (const c of browser.contexts()) for (const p of c.pages()) await p.screenshot({ path: join(shots, `fail-${i++}.png`) }); console.error(errors); try { const r = (await rpc(7011, 'api', { method: 'room.list' }))[0]; const g = await rpc(7011, 'api', { method: 'room.get', params: { room: r.id } }); console.error(g.members.map((m) => [m.user.username, m.ready, m.in_room, m.progress]), g.playback, (await a0.locator('header').innerText())); } catch (x) { console.error(x.message); } process.exitCode = 1; }
finally { await browser.close(); kids.forEach((k) => k.kill("SIGINT")); rmSync(dir, { recursive: true, force: true }); }
