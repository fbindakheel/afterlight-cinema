// Joins a room server by typing its address, in the actual interface: the owner sets it up, a friend joins, an impostor is noticed.
// Usage: node tests/ui/address.mjs <screenshot dir>
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { createHmac } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const shots = resolve(process.argv[2]); mkdirSync(shots, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "alc-")), kids = [], at = "127.0.0.1:48681", step = (s) => console.log("•", s);
const server = async (data) => {
  const k = spawn(join(root, "target/debug/afterlight-server"), [], { cwd: dir, env: { ...process.env, AFTERLIGHT_LISTEN: at, AFTERLIGHT_DATA: join(dir, data), AFTERLIGHT_SETUP_STDOUT: "1" }, stdio: ["ignore", "pipe", "inherit"] }); kids.push(k);
  let out = ""; k.stdout.on("data", (d) => { out += d; });
  for (let i = 0; i < 100 && !/fingerprint: \w{64}/.test(out); i++) await new Promise((r) => setTimeout(r, 100));
  return { k, stop: () => new Promise((r) => { k.on("close", r); k.kill("SIGTERM"); }), fp: /fingerprint: (\w{64})/.exec(out)[1], code: /setup code.*: (\S{19})/.exec(out)?.[1] };
};
const rpc = async (port, m, p = {}) => { const r = await fetch(`http://127.0.0.1:${port}/rpc/${m}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(p) }); const v = await r.json(); if (!r.ok) throw new Error(`${m}: ${v.error}`); return v; };
const totp = (key) => { const b = [...key].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join(""), t = Buffer.alloc(8); t.writeBigInt64BE(BigInt(Math.floor(Date.now() / 30000))); const h = createHmac("sha1", Buffer.from(b.match(/.{8}/g).map((x) => parseInt(x, 2)))).update(t).digest(); return String((h.readUInt32BE(h[19] & 15) & 0x7fffffff) % 1e6).padStart(6, "0"); };
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox"] }), errors = [], pages = [];
const person = async (name, port) => {
  const k = spawn(join(root, "target/debug/afterlight-devbridge"), [port, join(dir, name), join(root, "apps/desktop/dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"] }); kids.push(k); await new Promise((r) => k.stdout.once("data", r));
  await rpc(port, "settings.set", { host_port: 48600 + port % 100, peer_port: 48700 + port % 100, ui: { setup: true } });
  const c = await browser.newContext({ viewport: { width: 1280, height: 820 }, permissions: ["clipboard-read", "clipboard-write"] }), p = await c.newPage(); p.setDefaultTimeout(12000); p.on("pageerror", (e) => errors.push(e.message)); pages.push(p); await p.goto(`http://127.0.0.1:${port}/`); return p;
};
const shot = (p, n) => p.waitForTimeout(350).then(() => p.screenshot({ path: join(shots, `${n}.png`) }));
const type = async (p, text) => { await p.getByLabel("Invitation, address or room code").fill(text); await p.getByRole("button", { name: "Continue" }).click(); };
const account = async (p, name) => { await p.getByLabel("Your name").fill(name); await p.getByLabel("Username").fill(name.toLowerCase()); await p.getByLabel("Password").last().fill("starlight-over-99"); };
const groups = (fp) => fp.toUpperCase().match(/.{4}/g).slice(0, 2);
try {
  const s = await server("one"), a = await person("a", 7341), b = await person("b", 7342);
  step("nothing at an address, said plainly"); await a.getByText("Join a friend").click(); await type(a, "127.0.0.1:9"); await a.getByText("no room is open on that port").first().waitFor(); await shot(a, "a01-off");
  step("the owner compares the fingerprint"); await type(a, at); await a.getByText(`Is it the right one?`).waitFor(); const seen = (await a.locator("main, body").first().innerText()).toUpperCase(); for (const g of groups(s.fp)) assert(seen.includes(g), "the fingerprint is shown"); await shot(a, "a02-fingerprint");
  step("and sets it up with the code"); await a.getByRole("button", { name: "It's the same" }).click(); await a.getByLabel("Room or setup code").fill(s.code); await account(a, "Layla"); await shot(a, "a03-account"); await a.getByRole("button", { name: "Create account and join" }).click();
  step("two-step sign-in comes first"); await a.getByText("Protect the owner's account").waitFor(); await shot(a, "a04-two"); await a.getByLabel("Your password").fill("starlight-over-99"); await a.getByRole("button", { name: "Continue" }).click();
  const key = async () => (await a.locator("body").innerText()).replace(/ /g, "").match(/\b[A-Z2-7]{32}\b/)?.[0]; let k; for (let i = 0; i < 50 && !(k = await key()); i++) await a.waitForTimeout(100); assert(k, "the key is shown");
  await a.locator("form input").last().fill(totp(k)); await a.getByRole("button", { name: "Continue" }).click(); await a.getByText("Your recovery codes").waitFor(); await a.getByRole("button", { name: "I've saved them" }).click(); await a.getByRole("button", { name: "Create room" }).first().waitFor();
  step("the owner's invitation says everything"); await a.getByRole("button", { name: "Create room" }).first().click(); await a.getByLabel("Room name").fill("Thursday"); await a.getByRole("dialog").getByRole("button", { name: "Create room" }).click();
  await a.getByRole("button", { name: "Invite", exact: true }).click(); await a.getByRole("button", { name: "Create invitation" }).click(); await a.getByRole("button", { name: "Copy everything" }).click(); await shot(a, "a05-invite"); const text = await a.evaluate(() => navigator.clipboard.readText());
  assert(text.includes(at) && text.includes("Thursday") && text.includes("afterlight://join/"), text); assert(!text.includes(s.code) && !text.includes("starlight"), "no secrets in an invitation");
  step("a friend pastes that text"); await b.getByText("Join a friend").click(); await type(b, text); await account(b, "Omar"); await b.getByRole("button", { name: "Create account and join" }).click(); await a.keyboard.press("Escape"); await a.getByRole("button", { name: "Let in" }).click(); await b.getByText("Thursday").first().waitFor();
  step("another server takes the address"); await s.stop(); const t = await server("two"); await b.getByText("A different server now answers at").waitFor({ timeout: 60000 }); await shot(b, "a06-impostor"); assert.equal((await rpc(7342, "conn.status")).current.other, true); await t.stop();
  step("the real one is back"); await server("one"); await b.getByText("A different server now answers at").waitFor({ state: "hidden", timeout: 60000 });
  step("one click back after signing out"); await rpc(7342, "conn.signout").catch(() => {}); await b.reload(); await b.waitForTimeout(800); await shot(b, "a07-back");
  assert.deepEqual(errors, []); console.log("PASS");
} catch (e) { console.error("FAIL", e.message.slice(0, 900), errors); for (const [i, p] of pages.entries()) await p.screenshot({ path: join(shots, `fail-${i}.png`) }); process.exitCode = 1; }
await browser.close(); for (const k of kids) k.kill(); await new Promise((r) => setTimeout(r, 500)); rmSync(dir, { recursive: true, force: true });
