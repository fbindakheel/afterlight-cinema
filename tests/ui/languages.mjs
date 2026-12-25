// Walks every page, settings tab and main dialog in every language: nothing left in English, nothing cut off, nothing outside the window.
// Usage: node tests/ui/languages.mjs <media dir> <screenshot dir> [language ...]
import { createRequire } from "node:module"; import { spawn } from "node:child_process"; import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs"; import { tmpdir } from "node:os"; import { join, resolve } from "node:path"; import assert from "node:assert/strict"; import { draw, start } from "./catalog_mock.mjs";
const root = resolve(import.meta.dirname, "../.."), ui = join(root, "apps/desktop"), { chromium } = createRequire(join(ui, "package.json"))("playwright-core"), shots = resolve(process.argv[3]); mkdirSync(shots, { recursive: true });
const nth = Number(process.env.NTH ?? 0), port = 7421 + nth, dir = mkdtempSync(join(tmpdir(), "all-")), mock = await start(0, { anime: true }), k = spawn(join(root, process.env.BRIDGE ?? "target/debug/afterlight-devbridge"), [port, join(dir, "p"), join(ui, "dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, RUST_LOG: "off", AFTERLIGHT_KITSU: `http://127.0.0.1:${mock.port}/k` } }); await new Promise((r) => k.stdout.once("data", r));
const rpc = async (m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }), v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; }, api = (method, params = {}) => rpc("api", { method, params });
const wait = (n) => new Promise((r) => setTimeout(r, n)), dict = (c) => JSON.parse(readFileSync(join(ui, "src/locales", `${c}.json`), "utf8")), all = readdirSync(join(ui, "src/locales")).map((f) => f.slice(0, -5)), wanted = process.argv.slice(4), langs = ["en", ...(wanted.length ? wanted : all)];
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox"] }), errors = [], bad = [], latin = new Set();

// Runs in the page. What a person would see as broken, with where it is.
const look = ([english, foreign]) => {
  const out = { left: [], cut: [], latin: [] }, seen = (e) => { const s = getComputedStyle(e), r = e.getBoundingClientRect(); return s.visibility !== "hidden" && s.display !== "none" && +s.opacity > 0.05 && r.width > 1 && r.height > 1; };
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = w.nextNode());) { const t = n.data.trim(), e = n.parentElement; if (t.length < 2 || !seen(e)) continue; if (english.includes(t) && !e.closest("[data-as-is]")) out.left.push(t); else if (foreign && /[A-Za-z]{4,}/.test(t) && !/[^\u0000-\u024f\u2000-\u22ff]/.test(t) && !e.closest("[data-as-is]")) out.latin.push(t);
    const g = document.createRange(); g.selectNodeContents(n); const r = g.getBoundingClientRect(); if (!r.width) continue;
    if (r.left < -1 || r.right > innerWidth + 1) { if (!e.closest(".truncate, .strip, .line-clamp-1, .line-clamp-2") && ![...ancestors(e)].some((a) => /auto|scroll/.test(getComputedStyle(a).overflowX))) out.cut.push(`outside the window: “${t.slice(0, 60)}”`); }
    for (const a of ancestors(e)) { const s = getComputedStyle(a); if (s.textOverflow === "ellipsis" || s.webkitLineClamp !== "none" || /auto|scroll/.test(s.overflowX + s.overflowY)) break; const b = a.getBoundingClientRect(), box = a.matches("button, [role=tab], [role=combobox], input"); if ((box || s.overflowX === "hidden") && (r.left < b.left - 1.5 || r.right > b.right + 1.5)) { out.cut.push(`wider than its ${a.tagName.toLowerCase()}: “${t.slice(0, 60)}”`); break; } if (box) break; } }
  for (const e of document.querySelectorAll("[aria-label], [title], [placeholder]")) for (const x of ["aria-label", "title", "placeholder"]) { const t = e.getAttribute(x); if (t && english.includes(t)) out.left.push(`${x}: ${t}`); }
  for (const e of document.querySelectorAll("main, main *, [role=dialog], [role=dialog] *, aside *")) if (/auto|scroll/.test(getComputedStyle(e).overflowY) && !e.matches(".strip") && e.scrollWidth > e.clientWidth + 2 && seen(e)) out.cut.push(`scrolls sideways: “${e.className.slice(0, 60)}”`);
  if (document.documentElement.scrollWidth > innerWidth) out.cut.push("the page scrolls sideways"); return out;
  function* ancestors(e) { for (let a = e; a && a !== document.body; a = a.parentElement) yield a; }
};
try {
  await rpc("settings.set", { host_port: 48421 + nth, peer_port: 48431 + nth }); await rpc("conn.host", { username: "layla", display_name: "Layla", password: "moonlight-88" }); await rpc("settings.set", { ui: { setup: true } });
  const room = (await api("room.create", { ask: false, name: "Thursday Screening", description: "Films with friends" })).id, films = join(dir, "films"); mkdirSync(films); for (const f of readdirSync(process.argv[2]).filter((f) => /\.(mkv|mp4)$/.test(f)).slice(0, 3)) cpSync(join(process.argv[2], f), join(films, f)); await rpc("share.add", { room, paths: readdirSync(films).map((f) => join(films, f)) });
  for (let i = 0; i < 150 && !(await api("media.list", { room })).length; i++) await wait(200); const media = await api("media.list", { room }); assert.ok(media.length, "a film is shared");
  for (const [title, kind] of [["Paper Lanterns", "movie"], ["The Long Tide", "tv"]]) await api("list.add", { title, kind }).catch(() => 0);
  await api("chat.send", { room, text: "Ready when you are" }).catch(() => 0);
  const setLang = async (l) => rpc("settings.set", { ui: { ...(await rpc("settings.get")).ui, lang: l, setup: true } });
  for (const lang of langs) {
    await setLang(lang); const d = lang === "en" ? {} : dict(lang), english = Object.keys(d).filter((x) => typeof d[x] === "string" && d[x] !== x && !Object.values(d).includes(x) && !["Layla", "Afterlight Cinema"].includes(x)); let count = 0;
    for (const size of [{ width: 1366, height: 768 }, { width: 980, height: 620 }]) {
      const p = await (await browser.newContext({ viewport: size, locale: "en-US" })).newPage(); p.setDefaultTimeout(12000); await p.route("https://media.kitsu.app/**", (r) => r.fulfill({ contentType: "image/svg+xml", body: draw(r.request().url()) })); p.on("pageerror", (e) => errors.push(`${lang}: ${e.message}`));
      const check = async (where) => { count++; await wait(260); const r = await p.evaluate(look, [english, /^(ar|ru|ja|ko|zh)$/.test(lang)]); for (const t of r.latin) latin.add(t); for (const t of new Set(r.left)) bad.push(`${lang} ${where}: still English: ${t}`); for (const t of new Set(r.cut)) { bad.push(`${lang} ${size.width} ${where}: ${t}`); } if (lang === "ar" || lang === "en" || process.env.SHOTS) await p.screenshot({ path: join(shots, `${lang}-${size.width}-${where.replace(/\W+/g, "-")}.png`) }); };
      await p.goto(`http://127.0.0.1:${port}/`); const nav = p.getByRole("navigation").first().getByRole("button"); await nav.nth(3).waitFor(); await wait(700);
      assert.equal(await p.evaluate(() => document.documentElement.dir), lang === "ar" ? "rtl" : "ltr"); assert.equal(await p.evaluate(() => document.documentElement.lang), lang);
      const t = (x) => (typeof d[x] === "string" ? d[x] : x), button = (x) => p.getByRole("button", { name: t(x), exact: true }), closed = async () => { await p.keyboard.press("Escape"); await p.getByRole("dialog").waitFor({ state: "detached" }); }, dialog = async (where) => { await p.getByRole("dialog").first().waitFor(); await wait(350); await check(where); await closed(); };
      const names = ["home", "rooms", "downloads", "history", "watchlist", "ratings", "friends", "settings"], n = await p.evaluate(() => document.querySelectorAll("nav ul button").length), page = async (x) => { await p.locator("nav ul button").nth(names.indexOf(x)).click(); await wait(450); };
      for (let i = 0; i < names.length; i++) { await page(names[i]); const tabs = p.locator("main [role=tab]:visible"), l = await tabs.count(); if (!l) await check(names[i]); for (let j = 0; j < l; j++) { await tabs.nth(j).click(); await check(`${names[i]} tab ${j}`); } }
      const sections = p.locator("main nav button"); for (let i = 0; i < (await sections.count()); i++) { await sections.nth(i).click(); await wait(300); await check(`settings ${i}`); }
      await page("home"); await button("Schedule").first().click(); await dialog("schedule"); await page("rooms"); await button("Create room").first().click(); await dialog("create a room"); await button("Join a room").first().click(); await dialog("join a room");
      await page("watchlist"); await button("Suggest something").first().click(); await dialog("suggest"); await page("ratings"); await button("Log watched").first().click(); await dialog("log a watch");
      await page("rooms"); await p.locator("main button", { hasText: "Thursday Screening" }).first().click(); await button("Join voice").waitFor(); const tabs = p.locator("[role=tab]:visible"); for (let i = 0; i < (await tabs.count()); i++) { await tabs.nth(i).click(); await check(`room tab ${i}`); }
      await button("Invite").click(); await dialog("invite"); await button("Room settings").click(); await dialog("room settings");
      const menu = async (x) => { await p.getByRole("button", { name: t("More for {title}").replace("{title}", lang === "ar" ? "\u2068The Salt Road\u2069" : "The Salt Road") }).first().click(); if (x) await p.getByRole("menuitem", { name: t(x), exact: true }).click(); }; await menu(); await check("film menu"); await p.keyboard.press("Escape"); await wait(200); await menu("Subtitles"); await dialog("subtitles"); await menu("Edit details"); await dialog("details");
      await menu("Play for everyone"); await wait(1500); await p.mouse.move(500, 400); await check("player");
      for (const x of ["Subtitles", "Audio", "Speed and picture", "React"]) { await p.mouse.move(510, 400); const b = button(x).last(); if (await b.count()) { await b.click(); await check(`player, ${x}`); await p.keyboard.press("Escape"); await wait(200); } }
      await rpc("play", { action: "stop" }).catch(() => 0);
      await p.close();
    }
    console.log(`• ${lang}: ${count} pages looked at`);
  }
  await setLang(""); if (process.env.LATIN) console.log([...latin].join("\n")); if (bad.length) { console.log(bad.join("\n")); throw new Error(`${bad.length} things to fix`); } assert.deepEqual(errors, []); console.log("PASS");
} catch (e) { console.error("FAIL", e.message, errors); process.exitCode = 1; } finally { await browser.close(); mock.stop(); k.kill("SIGINT"); await wait(300); rmSync(dir, { recursive: true, force: true }); }
