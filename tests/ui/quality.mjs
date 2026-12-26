// Smaller pictures for slow connections, in the actual interface: automatic, by hand, what the host sees, and subtitles that stay.
// Usage: node tests/ui/quality.mjs <screenshot dir>
import { createRequire } from "node:module";
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const shots = resolve(process.argv[2]); mkdirSync(shots, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "alc-")), kids = [], bin = join(root, process.env.BRIDGE ?? "target/debug/afterlight-devbridge"), srt = join(dir, "s.srt"), film = join(dir, "Long.Shore.2020.720p.mkv");
const at = (s) => `00:0${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")},000`;
writeFileSync(srt, Array.from({ length: 60 }, (_, i) => `${i + 1}\n${at(i * 2)} --> ${at(i * 2 + 2)}\nLine ${i}\n`).join("\n"));
execFileSync("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=24:d=150", "-f", "lavfi", "-i", "sine=f=220:d=150", "-i", srt, "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast", "-g", "48", "-b:v", "8M", "-minrate", "8M", "-maxrate", "8M", "-bufsize", "8M", "-x264-params", "nal-hrd=cbr", "-c:a", "aac", "-c:s", "srt", "-metadata:s:s:0", "language=eng", film]);
const person = async (name, port) => {
  const k = spawn(bin, [port, join(dir, name), join(root, "apps/desktop/dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"] }); kids.push(k);
  await new Promise((r) => k.stdout.once("data", r)); await rpc(port, "settings.set", { host_port: 48200 + port % 100, peer_port: 48300 + port % 100 });
};
const rpc = async (port, m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }); const v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; };
const until = async (what, f, s = 40) => { const end = Date.now() + s * 1000; for (;;) { const v = await f(); if (v) return v; if (Date.now() > end) throw new Error(`timed out: ${what}`); await new Promise((r) => setTimeout(r, 250)); } };
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox"] }), errors = [];
const page = async (port) => { const p = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage(); p.on("pageerror", (e) => errors.push(`${port}: ${e.message}`)); p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(`${port}: ${m.text()}`)); await p.goto(`http://127.0.0.1:${port}/`); return p; };
const shot = (p, n) => p.screenshot({ path: join(shots, `${n}.png`) }), step = (s) => console.log("•", s);
try {
  await Promise.all([person("layla", 7021), person("omar", 7022)]); const a = await page(7021), b = await page(7022);
  await a.getByText("Host from this PC").click(); await a.getByLabel("Your name").fill("Layla"); await a.getByLabel("Username").fill("layla"); await a.getByLabel("Password").fill("moonlight-88"); await a.getByRole("button", { name: "Start hosting" }).click(); await a.getByRole("button", { name: "Done" }).click();
  const room = (await rpc(7021, "api", { method: "room.create", params: { ask: false, name: "Friday" } })).id, { link } = await rpc(7021, "invite.link", { room, hours: 24 });
  await b.getByText("Join a friend").click(); await b.getByLabel("Invitation, address or room code").fill(link); await b.getByRole("button", { name: "Continue" }).click(); await b.getByLabel("Your name").fill("Omar"); await b.getByLabel("Username").fill("omar"); await b.getByLabel("Password").fill("starlight-99"); await b.getByRole("button", { name: "Create account and join" }).click(); await b.getByRole("combobox", { name: "Your subtitles" }).click(); await b.getByRole("option", { name: "English", exact: true }).click(); await b.getByRole("button", { name: "Done" }).click();
  await a.getByRole("button", { name: /My Rooms/ }).click(); await a.locator("main").getByText("Friday").first().click(); await rpc(7021, "share.add", { room, paths: [film] });
  for (const p of [a, b]) await p.getByRole("heading", { name: "Long Shore" }).waitFor({ timeout: 60000 });
  await rpc(7022, "settings.set", { down_limit_kbps: 2000 });
  step("a slow line gets a smaller picture without being asked"); await a.getByRole("button", { name: "Play Long Shore for everyone" }).click({ force: true }); await b.getByRole("button", { name: "Stream now" }).click();
  await until("both play", async () => { const [x, y] = await Promise.all([7021, 7022].map((p) => rpc(p, "player.tracks").catch(() => null))); return x?.line?.at > 1 && y?.line?.at > 1; });
  const small = await until("a smaller picture", async () => (await rpc(7022, "watch.state")).quality); assert.ok(small < 720, `${small}`);
  await until("its subtitles", async () => /Line \d+/.test((await rpc(7022, "player.tracks")).line.text ?? ""), 15).catch(async (e) => { for (const p of [7021, 7022]) console.error(JSON.stringify(await rpc(p, "player.tracks")), JSON.stringify(await rpc(p, "watch.state"))); throw e; });
  const t = await Promise.all([7021, 7022].map(async (p) => (await rpc(p, "player.tracks")).line)); assert.ok(Math.abs(t[0].at - t[1].at) < 0.4, JSON.stringify(t)); assert.equal(t[1].text, `Line ${Math.floor(t[1].at / 2)}`, "subtitles are in time with the smaller picture");
  await b.mouse.move(520, 410); await b.getByRole("button", { name: "How I'm watching" }).click(); await b.getByRole("radio", { name: /^Automatic/ }).waitFor(); await b.waitForTimeout(400); await shot(b, "01-quality");
  assert.equal(await b.getByRole("radio", { name: /^Automatic/ }).getAttribute("aria-checked"), "true"); assert.equal(await b.getByRole("radio", { name: /1080p/ }).count(), 0, "never larger than the film");
  await b.locator("footer").getByText("2:30", { exact: true }).waitFor({ timeout: 3000 });
  step("the host sees it"); await a.mouse.move(520, 410); await a.getByRole("button", { name: /ready$|Everyone's ready/ }).click(); await a.getByText(/Streaming · \d+p/).waitFor(); await shot(a, "02-people"); await a.keyboard.press("Escape"); await a.mouse.move(520, 420); await a.getByRole("button", { name: "Back to the room" }).click(); await a.getByRole("button", { name: "Settings", exact: true }).click();
  await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: "Hosting" }).click(); await a.getByRole("heading", { name: "Smaller versions being made" }).waitFor({ timeout: 10000 }); await a.waitForTimeout(3500); await shot(a, "03-dashboard"); await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: "Transfers and performance" }).click(); await a.waitForTimeout(300); await shot(a, "04-transfers");
  step("another size, by hand, without a break"); await b.getByRole("radio", { name: /^480p/ }).click(); await b.getByText("without a break").waitFor(); await until("480p", async () => (await rpc(7022, "watch.state")).quality === 480);
  step("the original, on request"); await rpc(7022, "settings.set", { down_limit_kbps: 0 }); await b.getByRole("radio", { name: /^Original/ }).click(); await until("the original", async () => { const s = await rpc(7022, "watch.state"); return s.quality == null && s.stage === "ready"; });
  await until("in time again", async () => { const [x, y] = await Promise.all([7021, 7022].map(async (p) => (await rpc(p, "player.tracks")).line)); return Math.abs(x.at - y.at) < 0.3 && y.text; }); await b.waitForTimeout(500); await shot(b, "05-original");
  assert.deepEqual(errors, [], "no page errors"); console.log("PASS");
} catch (e) { console.error("FAIL", e.message.slice(0, 1200), errors); let i = 0; for (const c of browser.contexts()) for (const p of c.pages()) await p.screenshot({ path: join(shots, `fail-${i++}.png`) }); process.exitCode = 1; }
finally { await browser.close(); kids.forEach((k) => k.kill("SIGINT")); rmSync(dir, { recursive: true, force: true }); }
