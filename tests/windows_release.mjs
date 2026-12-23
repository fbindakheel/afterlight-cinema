// Takes the released files through a whole life on real Windows: install, upgrade over an older version,
// a party with a second person, subtitles, ratings, the portable copy, and uninstalling.
// Usage: node tests/windows_release.mjs <release dir> <old installer or -> <friend's program> <speech film dir> <output dir>
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, ".."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const [rel, old, friend, speech, out] = process.argv.slice(2).map((x) => (x === "-" ? "" : resolve(x))); mkdirSync(out, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms)), report = {}, step = (s) => console.log("ok ", s);
const ps = (s) => execFileSync("powershell", ["-NoProfile", "-Command", s], { encoding: "utf8" }).trim();
const until = async (what, f, ms = 60000) => { const end = Date.now() + ms; let last; for (;;) { try { last = await f(); if (last) return last; } catch (e) { last = e.message; } if (Date.now() > end) throw new Error(`${what}: ${JSON.stringify(last)?.slice(0, 400)}`); await wait(300); } };
const file = (end) => join(rel, readdirSync(rel).find((x) => x.endsWith(end)));
const home = join(process.env.LOCALAPPDATA, "Afterlight Cinema"), exe = join(home, "afterlight-cinema.exe"), data = join(process.env.LOCALAPPDATA, "app.afterlight.cinema");
const reg = (hive) => ps(`(Get-ItemProperty '${hive}:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','${hive}:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -EA SilentlyContinue | ? DisplayName -like 'Afterlight*').DisplayVersion`);
const shortcuts = () => ps(`Get-ChildItem -Recurse -EA SilentlyContinue ([Environment]::GetFolderPath('Programs')),([Environment]::GetFolderPath('Desktop')) -Filter 'Afterlight*.lnk' | % FullName`).split(/\r?\n/).filter(Boolean);
const install = (f) => ps(`$p=Start-Process -Wait -PassThru -FilePath '${f}' -ArgumentList '/S'; if ($p.ExitCode -ne 0) { throw "exit $($p.ExitCode)" }`);
let app, browser, page;
async function open(path, env = {}) {
  app = spawn(path, { env: { ...process.env, ...env } }); browser = undefined;
  await until("the window opens", async () => { browser = await chromium.connectOverCDP("http://127.0.0.1:9333"); page = browser.contexts()[0]?.pages().find((p) => !p.url().startsWith("devtools")); return page; });
  page.setDefaultTimeout(30000); await page.getByText(/Host from this PC|My Rooms/).first().waitFor();
}
async function close() { const gone = new Promise((r) => app.once("exit", r)); ps("(Get-Process afterlight-cinema).CloseMainWindow()"); await Promise.race([gone, wait(15000).then(() => { throw new Error("the app didn't close by itself"); })]); await browser.close().catch(() => {}); await wait(1500); }
const rpc = (method, params = {}) => page.evaluate(([m, p]) => window.__TAURI_INTERNALS__.invoke("rpc", { method: m, params: p }), [method, params]), api = (method, params = {}) => rpc("api", { method, params });
const FP = 7555, theirs = async (m, p = {}) => { const r = await fetch(`http://127.0.0.1:${FP}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }), v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; }, theirApi = (method, params = {}) => theirs("api", { method, params });
const signUp = async () => { await page.getByText("Host from this PC").click(); await page.getByLabel("Your name").fill("Layla"); await page.getByLabel("Username").fill("layla"); await page.getByLabel("Password").fill("moonlight-88"); await page.getByRole("button", { name: "Start hosting" }).click(); await page.getByRole("button", { name: "Done" }).click(); await page.getByRole("button", { name: "Create room" }).first().click(); await page.getByLabel("Room name").fill("Thursday Screening"); await page.getByRole("dialog").getByRole("button", { name: "Create room" }).click(); await page.getByText("Drop a movie or a whole season here").waitFor(); return (await api("room.list"))[0].id; };
const share = async (room, path, n) => { await rpc("share.add", { room, paths: [path] }); return until("shared", async () => { const l = await api("media.list", { room }); return l.length === n && l; }); };
const seen = async (room) => ({ rooms: (await api("room.list")).map((r) => r.name), media: (await api("media.list", { room })).map((m) => [m.hash, m.title, m.subs.map((s) => s.lang).sort()]), chat: (await api("chat.list", { room })).map((m) => m.text), who: (await rpc("conn.status")).current?.username });
let k;
try {
  // The files themselves
  const sums = Object.fromEntries(readFileSync(file("SHA256SUMS.txt"), "utf8").trim().split(/\r?\n/).map((l) => l.split(/\s+\*?/).slice(0, 2).reverse()));
  for (const [n, s] of Object.entries(sums)) assert.equal(createHash("sha256").update(readFileSync(join(rel, n))).digest("hex"), s, n); step(`checksums match for ${Object.keys(sums).join(", ")}`);
  const setup = file("-setup.exe"), man = readFileSync(setup).toString("latin1").match(/requestedExecutionLevel[^>]*level="(\w+)"/)?.[1]; assert.equal(man, "asInvoker", "asks for no administrator rights"); step("the installer asks for no administrator rights");
  const V = JSON.parse(readFileSync(join(root, "apps/desktop/package.json"))).version; assert.ok(!existsSync(home) && !existsSync(data), "a clean PC");
  // An older version with things in it, then the new one over it
  let room, before;
  if (old) {
    install(old); await open(exe); room = await signUp(); await share(room, join(root, "tests/fixtures/The.Salt.Road.2021.mkv"), 1); await api("chat.send", { room, text: "Popcorn is ready" }); await api("chat.send", { room, text: "ليلة سعيدة" });
    await until("subtitles", async () => (await seen(room)).media[0][2].length === 2); before = await seen(room); report.upgraded_from = reg("HKCU"); await close(); step(`version ${report.upgraded_from} holds an account, a room, a film with subtitles and messages`);
  }
  install(setup); assert.equal(reg("HKCU"), V); assert.equal(reg("HKLM"), "", "nothing installed for the whole machine"); const links = shortcuts(); assert.ok(links.some((l) => /Start Menu/.test(l)), "Start menu shortcut"); report.shortcuts = links.map((l) => l.replace(/^.*\\(Start Menu|Desktop)/, "$1")); step(`installed ${V} for this user only, with ${report.shortcuts.join(" and ")}`);
  for (const f of ["LGPL-3.0.txt", "GPL-3.0.txt", "LGPL-2.1.txt", "FFmpeg and libmpv.txt", "Libraries.txt"]) assert.ok(existsSync(join(home, "licenses", f)), f); step("license texts are installed");
  if (old) { ps(`Invoke-Item '${links.find((l) => /Start Menu/.test(l))}'`); await until("starts from the Start menu", () => ps("(Get-Process afterlight-cinema -EA SilentlyContinue).Id")); await wait(4000); ps("(Get-Process afterlight-cinema).CloseMainWindow()"); await until("closes", () => ps("@(Get-Process afterlight-cinema -EA SilentlyContinue).Count") === "0"); await wait(1500); step("starts from the Start menu shortcut"); }
  await open(exe);
  if (old) { await until("signed in by itself", async () => (await rpc("conn.status")).current?.up); assert.deepEqual(await seen(room), before); await page.getByText("Thursday Screening").first().click(); await page.getByRole("heading", { name: "The Salt Road" }).first().waitFor(); step("after the upgrade: same account, room, film, subtitles and messages"); } else room = await signUp();
  // Someone else, with their own copy of the engine and their own player
  k = spawn(friend, [String(FP), mkdtempSync(join(tmpdir(), "alc-")), "none"], { env: { ...process.env, AFTERLIGHT_RESOURCES: home }, stdio: ["ignore", "pipe", "inherit"] }); await new Promise((r, x) => { k.stdout.once("data", r); k.once("exit", () => x(new Error("the friend's program stopped"))); });
  await page.getByRole("button", { name: "Invite" }).click(); await page.getByRole("button", { name: "Create invitation" }).click(); const link = await page.getByLabel("Invitation link").inputValue(); await page.keyboard.press("Escape");
  assert.equal((await theirs("conn.join", { link })).needs, "account"); await theirs("conn.join", { link, username: "omar", display_name: "Omar", password: "lantern-boat-7" }); assert.deepEqual((await theirApi("room.list")).map((r) => r.name), ["Thursday Screening"]); step("a friend joins with the invitation link");
  const film = join(speech, "Harbor.Light.2019.720p.mkv"), media = (await share(room, film, (await api("media.list", { room })).length + 1)).find((m) => m.title.startsWith("Harbor")), truth = readFileSync(join(speech, "truth.txt"), "utf8").trim().split(/\r?\n/).map(Number);
  await theirs("watch.open", { room }); await page.getByRole("button", { name: "Play Harbor Light for everyone" }).click({ force: true }); await page.getByText("Everyone's ready").waitFor({ timeout: 60000 }); await wait(4000);
  const at = async () => Promise.all([rpc("player.tracks"), theirs("player.tracks")]).then((x) => x.map((y) => y.line.at)); const gaps = []; for (let i = 0; i < 12; i++) { const [x, y] = await at(); gaps.push(Math.abs(x - y)); await wait(250); } gaps.sort((x, y) => x - y); report.apart_ms = { median: Math.round(gaps[6] * 1000), worst: Math.round(gaps[11] * 1000) }; assert.ok(gaps[6] < 0.25, `players ${gaps[6]} s apart`); step(`the film streams to them and plays together ${JSON.stringify(report.apart_ms)}`);
  await theirApi("play", { room, action: "pause" }); await page.mouse.move(400, 300); await page.getByRole("button", { name: "Play", exact: true }).waitFor(); step("their pause reaches everyone");
  // Subtitles
  const s = await rpc("subs.import", { media: media.id, path: join(speech, "late5.ar.srt"), share: true, lang: "ar", replace: null }); await rpc("subs.sync", { id: s.id, media: media.id }); const t = await until("matched", async () => (await theirApi("media.get", { id: media.id })).subs.find((x) => x.id === s.id && x.pieces.length), 120000); report.subtitle_offset = t.pieces[0].offset; assert.ok(Math.abs(t.pieces[0].offset + 5) < 0.15, JSON.stringify(t));
  await theirs("player.subs", { primary: { id: t.id, rev: t.rev, pieces: t.pieces, shift: t.shift }, secondary: null }); await page.mouse.move(420, 320); await page.getByRole("button", { name: "Subtitles", exact: true }).click(); await page.locator("[data-track]", { hasText: "Arabic" }).getByRole("radio").click(); await page.keyboard.press("Escape");
  await api("play", { room, action: "seek", position: truth[7] + 0.45 }); const line = await until("the same line on both", async () => { const [x, y] = (await Promise.all([rpc("player.tracks"), theirs("player.tracks")])).map((z) => z.line); return Math.abs(x.at - truth[7] - 0.45) < 0.2 && x.text?.includes("انتظرتك") && x.text === y.text && x.text; }, 20000); assert.ok(line); step(`subtitles 5 s late were matched, shared, and show the right line to both`);
  // Ratings
  const c = await api("cat.add", { title: "Grandpa's Holiday Reel", kind: "movie", series: false, year: 1998, runtime: null, genres: [] }); await api("lib.save", { key: c.key, rating: 9, watched: true }); const me = (await rpc("conn.status")).current.user, l = await theirApi("lib.list", { user: me }); assert.equal(l.items[0]?.entry.rating, 9); await api("lib.save", { key: c.key, visibility: "private" }); assert.equal((await theirApi("lib.list", { user: me })).total, 0); step("a rating reaches friends, and a private one doesn't");
  const mine = () => api("lib.list").then((x) => x.items.map((i) => [i.card.title, i.entry.rating, i.entry.visibility])); const kept = await mine(); assert.deepEqual(kept, [["Grandpa's Holiday Reel", 9, "private"]]);
  const now = await seen(room); k.kill(); await close(); await open(exe); await until("signed in again", async () => (await rpc("conn.status")).current?.up); assert.deepEqual(await seen(room), now); assert.deepEqual(await mine(), kept); await close(); step("everything is still there after a restart");
  // Uninstalling, then the portable copy on its own
  ps(`Start-Process -Wait '${join(home, "uninstall.exe")}' -ArgumentList '/S'`); await until("removed", () => !existsSync(exe) && reg("HKCU") === "" && !shortcuts().length); assert.ok(existsSync(join(data, "data")), "rooms and settings are kept"); step("uninstalls completely, and keeps rooms and settings unless asked");
  const dir = join(mkdtempSync(join(tmpdir(), "alc-")), "My portable apps"); mkdirSync(dir); ps(`Expand-Archive '${file("-portable.zip")}' '${dir}'`); const p = join(dir, readdirSync(dir)[0]); await open(join(p, "afterlight-cinema.exe")); await until("portable signed in", async () => (await rpc("conn.status")).current?.up); assert.deepEqual(await seen(room), now); await page.getByText("Thursday Screening").first().click(); await page.getByRole("button", { name: "Play Harbor Light for everyone" }).or(page.getByRole("button", { name: "Open player" })).first().click({ force: true }); await until("portable plays", async () => (await rpc("player.tracks")).line?.at != null); await close(); step("the portable copy runs from a folder with spaces, plays, and finds the same rooms");
  writeFileSync(join(out, "release.json"), JSON.stringify(report, null, 2)); console.log("PASS", JSON.stringify(report)); process.exit(0);
} catch (e) { console.error("FAIL", e.stack?.slice(0, 1500)); try { await page?.screenshot({ path: join(out, "release-failure.png") }); console.error((await page.locator("body").innerText()).slice(0, 700)); } catch {} try { console.error(ps(`Get-ChildItem -Recurse '${data}' -Filter afterlight*.log* | % { Get-Content $_.FullName -Tail 25 }`)); } catch {} k?.kill(); app?.kill(); process.exit(1); }
