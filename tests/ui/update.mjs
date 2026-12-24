// Updates in the actual interface, against a stand-in for GitHub: found, read, refused when altered, downloaded, postponed.
// Usage: node tests/ui/update.mjs <screenshot dir>
import { createRequire } from "node:module";
import { execFileSync, spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, "../.."), app = join(root, "apps/desktop"), { chromium } = createRequire(join(app, "package.json"))("playwright-core");
const shots = resolve(process.argv[2]); mkdirSync(shots, { recursive: true });
const dir = mkdtempSync(join(tmpdir(), "alc-")), name = "Afterlight-Cinema-9.1.0-setup.exe", file = join(dir, name), body = Buffer.alloc(3_000_000, "afterlight");
// The very tool the release workflow signs with.
const signer = (...a) => execFileSync(process.execPath, [join(app, "node_modules/@tauri-apps/cli/tauri.js"), "signer", ...a], { stdio: "pipe" });
writeFileSync(file, body); signer("generate", "--ci", "-p", "", "-w", join(dir, "k")); signer("sign", "-f", join(dir, "k"), "-p", "", "--app-version", "9.1.0", file);
const sig = readFileSync(`${file}.sig`); let sent = Buffer.from(body); sent[5] ^= 1;
const notes = "## Watching\n- **Smaller pictures** for slow connections, see [the guide](https://example.com)\n- <img src=x onerror=alert(1)> stays text\n\nThanks to everyone.";
const web = createServer((q, r) => { if (q.url === "/list") { r.setHeader("content-type", "application/json"); r.end(JSON.stringify([{ tag_name: "v9.1.0", prerelease: false, draft: false, body: notes, published_at: "2027-01-10T12:00:00Z", assets: [{ name, size: body.length }, { name: `${name}.sig`, size: sig.length }] }])); } else if (q.url.endsWith(".sig")) r.end(sig); else r.end(sent); });
await new Promise((r) => web.listen(7099, "127.0.0.1", r));
const k = spawn(join(root, process.env.BRIDGE ?? "target/debug/afterlight-devbridge"), [7031, join(dir, "p"), join(app, "dist")], { cwd: root, stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, AFTERLIGHT_TEST_UPDATES: "http://127.0.0.1:7099", AFTERLIGHT_TEST_KEY: readFileSync(join(dir, "k.pub"), "utf8") } });
await new Promise((r) => k.stdout.once("data", r));
await fetch("http://127.0.0.1:7031/rpc/settings.set", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ host_port: 48431, peer_port: 48531 }) });
const browser = await chromium.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox"] }), errors = [], step = (s) => console.log("•", s);
const a = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage(); a.on("pageerror", (e) => errors.push(e.message));
try {
  await a.goto("http://127.0.0.1:7031/"); await a.getByText("Host from this PC").click(); await a.getByLabel("Your name").fill("Layla"); await a.getByLabel("Username").fill("layla"); await a.getByLabel("Password").fill("moonlight-88"); await a.getByRole("button", { name: "Start hosting" }).click(); await a.getByRole("button", { name: "Done" }).click();
  await a.getByRole("button", { name: "Settings", exact: true }).click(); await a.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: "About" }).click();
  step("a new version is found and described"); await a.getByRole("button", { name: "Check now" }).click(); await a.getByText("Version 9.1.0", { exact: true }).waitFor(); await a.getByText("<img src=x onerror=alert(1)> stays text").waitFor(); await a.getByRole("button", { name: "Version 9.1.0 is out" }).waitFor(); await a.screenshot({ path: join(shots, "01-found.png") });
  step("an altered download is refused"); await a.getByRole("button", { name: "Download", exact: true }).click(); await a.getByRole("alert").getByText("isn't signed by Afterlight's owner").waitFor({ timeout: 5000 }); await a.screenshot({ path: join(shots, "02-refused.png") });
  step("the right one waits for a good moment"); sent = body; await a.getByRole("button", { name: "Download", exact: true }).click(); await a.getByText("its signature is right").waitFor(); await a.getByRole("button", { name: "When I close Afterlight" }).click(); await a.getByText("installed when you close Afterlight").waitFor(); await a.screenshot({ path: join(shots, "03-ready.png") });
  await a.getByRole("button", { name: "Don't install on closing" }).click(); await a.getByRole("button", { name: "Restart and update" }).waitFor();
  assert.deepEqual(errors, []); console.log("PASS");
} catch (e) { console.error("FAIL", e.message.slice(0, 1000), errors, JSON.stringify(await (await fetch("http://127.0.0.1:7031/rpc/update.state", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" })).json())); await a.screenshot({ path: join(shots, "fail.png") }); process.exitCode = 1; }
finally { await browser.close(); web.close(); k.kill("SIGINT"); rmSync(dir, { recursive: true, force: true }); }
