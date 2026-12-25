// An open app that nobody touches asks its engine for almost nothing. A page and an event that keep waking each other show up here.
// Usage: node tests/ui/idle.mjs
import { createRequire } from "node:module"; import { spawn } from "node:child_process"; import { mkdtempSync } from "node:fs"; import { tmpdir } from "node:os"; import { join, resolve } from "node:path"; import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const k = spawn(join(root, process.env.BRIDGE ?? "target/debug/afterlight-devbridge"), ["7391", mkdtempSync(join(tmpdir(), "ali-")), join(root, "apps/desktop/dist")], { stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, RUST_LOG: "error" } }); await new Promise((r) => k.stdout.once("data", r));
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox"] }), rpc = async (m, p = {}) => (await fetch(`http://127.0.0.1:7391/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) })).json();
try {
  await rpc("conn.host", { username: "layla", display_name: "Layla", password: "moonlight-88" }); await rpc("api", { method: "room.create", params: { ask: false, name: "Thursday Screening" } }); await rpc("settings.set", { ui: { setup: true } });
  const page = await browser.newPage(), side = (n) => page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: n, exact: true }); page.setDefaultTimeout(15000); let n = {};
  page.on("request", (r) => { if (!r.url().includes("/rpc/")) return; const m = r.url().endsWith("/api") ? JSON.parse(r.postData()).method : r.url().split("/").pop(); n[m] = (n[m] ?? 0) + 1; });
  await page.goto("http://127.0.0.1:7391/");
  for (const where of ["Home", "Settings", "Ratings"]) { await side(where).click(); await page.waitForTimeout(2500); n = {}; await page.waitForTimeout(5000); console.log("•", where, JSON.stringify(n)); assert.ok(Object.values(n).every((x) => x <= 5), `${where} keeps asking`); }
  console.log("PASS");
} catch (e) { console.error("FAIL", e.message); process.exitCode = 1; } finally { await browser.close(); k.kill(); }
