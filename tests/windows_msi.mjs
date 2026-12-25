// The MSI on real Windows: for someone without administrator rights, repaired, upgraded, not downgraded,
// in place of the setup program and replaced by it, for everyone on the PC, and removed.
// Usage: node tests/windows_msi.mjs <release dir> <the same MSI with a higher number> <output dir>
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, ".."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const [rel, later, out] = process.argv.slice(2).map((x) => resolve(x)); mkdirSync(out, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms)), step = (s) => console.log("ok ", s), ps = (s) => execFileSync("powershell", ["-NoProfile", "-Command", s], { encoding: "utf8" }).trim();
const until = async (what, f, ms = 60000) => { const end = Date.now() + ms; let last; for (;;) { try { last = await f(); if (last) return last; } catch (e) { last = e.message; } if (Date.now() > end) throw new Error(`${what}: ${JSON.stringify(last)?.slice(0, 400)}`); await wait(400); } };
const V = JSON.parse(readFileSync(join(root, "apps/desktop/package.json"))).version, plain = V.split("-")[0];
// Where another account can read them too.
const box = "C:\\msi-test"; mkdirSync(box, { recursive: true }); const msi = join(box, "this.msi"), next = join(box, "next.msi"), setup = join(box, "setup.exe");
cpSync(join(rel, readdirSync(rel).find((x) => x.endsWith(".msi"))), msi); cpSync(later, next); cpSync(join(rel, readdirSync(rel).find((x) => x.endsWith("-setup.exe"))), setup);
let n = 0; const run = (args, ok = [0]) => { const log = join(out, `msi-${++n}.log`), code = Number(ps(`(Start-Process msiexec -Wait -PassThru -ArgumentList '${args} /qn /norestart /l*v "${log}"').ExitCode`)); assert.ok(ok.includes(code), `msiexec ${args}: ${code}`); return code; };
const listed = () => JSON.parse(ps(`ConvertTo-Json -Compress @(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -EA SilentlyContinue | ? DisplayName -like 'Afterlight*' | % { @{ id = $_.PSChildName; v = $_.DisplayVersion; by = $_.Publisher; msi = [bool]$_.WindowsInstaller; all = $_.PSParentPath -like '*LOCAL_MACHINE*' } })`) || "[]").map((x) => x.value ?? x).flat();
// Whose copy it is, and its icon, are known to Windows Installer. Where it lists a personal copy depends on who installed it.
const asked = () => JSON.parse(ps(`function Get-It($o, $n, $a) { $o.GetType().InvokeMember($n, 'GetProperty', $null, $o, $a) }; $i = New-Object -ComObject WindowsInstaller.Installer; ConvertTo-Json -Compress @(@(Get-It $i 'ProductsEx' @('', '', 7)) | % { $_ } | ? { (Get-It $_ 'InstallProperty' @('ProductName')) -like 'Afterlight*' } | % { @{ id = [string](Get-It $_ 'ProductCode' $null); all = (Get-It $_ 'Context' $null) -eq 4; icon = [string](Get-It $_ 'InstallProperty' @('ProductIcon')) } })`) || "[]").map((x) => x.value ?? x).flat();
const programs = () => { const l = listed(); if (!l.some((x) => x.msi)) return l; const a = asked(); return l.map((x) => (x.msi ? { ...x, ...a.find((y) => y.id === x.id) } : x)); };
const links = () => ps(`Get-ChildItem -Recurse -EA SilentlyContinue ([Environment]::GetFolderPath('Programs')),([Environment]::GetFolderPath('Desktop')),([Environment]::GetFolderPath('CommonPrograms')),([Environment]::GetFolderPath('CommonDesktopDirectory')) -Filter 'Afterlight*.lnk' | % { (New-Object -ComObject WScript.Shell).CreateShortcut($_.FullName).TargetPath + '|' + $_.FullName }`).split(/\r?\n/).filter(Boolean);
const opens = () => ps(`(Get-ItemProperty 'Registry::HKEY_CLASSES_ROOT\\afterlight\\shell\\open\\command' -EA SilentlyContinue).'(default)'`).toLowerCase(), same = (x, y) => assert.equal(x.toLowerCase(), y.toLowerCase());
const mine = join(process.env.LOCALAPPDATA, "Programs", "Afterlight Cinema", "afterlight-cinema.exe"), theirs = join(process.env.LOCALAPPDATA, "Afterlight Cinema", "afterlight-cinema.exe"), all = join(process.env.ProgramFiles, "Afterlight Cinema", "afterlight-cinema.exe"), data = join(process.env.LOCALAPPDATA, "app.afterlight.cinema"), keep = join(data, "data", "keep-me.txt");
/** One copy, of the right kind, with its shortcuts and links. */
const only = (exe, { v = plain, msi = true, all = false, desktop = true } = {}) => {
  const p = programs(); assert.equal(p.length, 1, `one entry in Windows Settings: ${JSON.stringify(p)}`); assert.equal(p[0].v, v); assert.equal(p[0].msi, msi); assert.equal(p[0].all, all); if (msi) { assert.equal(p[0].by, "Afterlight Cinema"); assert.ok(p[0].icon, "an icon"); }
  assert.ok(existsSync(exe), exe); const l = links(); assert.equal(l.length, desktop ? 2 : 1, l.join(" and ")); assert.ok(l.some((x) => /Start Menu/.test(x))); assert.ok(l.every((x) => x.toLowerCase().startsWith(exe.toLowerCase())), l.join(" and ")); same(opens(), `"${exe}" "%1"`); assert.equal(readFileSync(keep, "utf8"), "rooms");
};
const none = async () => { const rest = () => [...programs(), ...links(), opens(), ...[mine, theirs, all].map((x) => join(x, "..")).filter((x) => existsSync(x))].filter(Boolean); await until("nothing is left", () => !rest().length).catch(() => { throw new Error(`left behind: ${JSON.stringify(rest())}`); }); assert.equal(readFileSync(keep, "utf8"), "rooms"); };
async function opened(exe) {
  const app = spawn(exe); let browser; const page = await until("the window opens", async () => { browser = await chromium.connectOverCDP("http://127.0.0.1:9333"); return browser.contexts()[0]?.pages().find((p) => !p.url().startsWith("devtools")); }); await page.getByText("Host from this PC").first().waitFor({ timeout: 30000 });
  const s = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("rpc", { method: "update.state", params: {} })); const gone = new Promise((r) => app.once("exit", r)); ps("(Get-Process afterlight-cinema).CloseMainWindow()"); await gone; await browser.close().catch(() => {}); await wait(1500); return s;
}
try {
  assert.equal(programs().length, 0, "a clean PC"); mkdirSync(join(data, "data"), { recursive: true }); writeFileSync(keep, "rooms");
  // Someone without administrator rights
  const pass = `Aa1!${Math.random().toString(36).slice(2)}${Date.now()}`; ps(`$p=ConvertTo-SecureString '${pass}' -AsPlainText -Force; New-LocalUser viewer -Password $p | Out-Null; Add-LocalGroupMember Users viewer -EA SilentlyContinue`);
  // Windows Server, which the build machine runs, refuses every MSI to such accounts. Windows 10 and 11 allow them; this sets it as there.
  execFileSync("reg", ["add", "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\Installer", "/v", "DisableMsi", "/t", "REG_DWORD", "/d", "0", "/f"]);
  // Windows doesn't hand over another account's exit code, so a small script writes it down.
  const code = join(box, "code.txt"), script = join(box, "run.cmd"), note = join(box, "viewer.log"); execFileSync("icacls", [box, "/grant", "*S-1-5-32-545:(OI)(CI)M"]);
  const asViewer = async (args) => {
    rmSync(code, { force: true }); rmSync(note, { force: true }); writeFileSync(script, `start "" /wait msiexec ${args} /l*v ${note}\r\n(echo %errorlevel%)> ${code}\r\n`);
    const said = ps(`$c=New-Object PSCredential('viewer',(ConvertTo-SecureString '${pass}' -AsPlainText -Force)); Start-Process cmd -Credential $c -LoadUserProfile -WorkingDirectory C:\\ -ArgumentList '/c ${script}' 2>&1 | Out-String`);
    try { return Number(await until("the other account's result", () => existsSync(code) && readFileSync(code, "utf8").trim(), 180000)); } catch (e) { throw new Error(`${e.message} ${said}`); } finally { if (existsSync(note)) cpSync(note, join(out, `msi-${++n}.log`)); }
  };
  const seat = "C:\\Users\\viewer\\AppData\\Local\\Programs\\Afterlight Cinema\\afterlight-cinema.exe", there = () => ps(`Test-Path '${seat}'`) === "True"; assert.equal(await asViewer(`/i ${msi} /qn /norestart`), 0); assert.ok(there(), "installed in their own folder"); assert.ok(!existsSync(all)); assert.equal(await asViewer(`/x ${msi} /qn /norestart`), 0); assert.ok(!there()); step("a standard account installs and removes it without an administrator");
  // For this user
  run(`/i "${msi}"`); only(mine); assert.ok(existsSync(join(mine, "..", "licenses", "Libraries.txt"))); step(`installed ${plain} for this user, with shortcuts, icon, publisher and links`);
  const s = await opened(mine); assert.equal(s.kind, "msi"); assert.equal(s.now, V); step("it opens, and knows it came from the MSI");
  rmSync(join(mine, "..", "uv.exe")); run(`/f "${msi}"`); assert.ok(existsSync(join(mine, "..", "uv.exe"))); only(mine); run(`/i "${msi}"`); only(mine); step("it can be repaired, and installing it again changes nothing");
  rmSync(links().find((x) => /Desktop/.test(x)).split("|")[1]); run(`/i "${next}"`); only(mine, { v: "99.0.0", desktop: false }); step("an upgrade replaces it, and a desktop shortcut that was removed stays removed");
  run(`/i "${msi}"`, [1603]); only(mine, { v: "99.0.0", desktop: false }); step("an older one is refused, and changes nothing"); run(`/x "${next}"`); await none(); step("removing it leaves nothing but rooms and settings");
  run(`/i "${msi}" DESKTOPSHORTCUT=0`); only(mine, { desktop: false }); run(`/x "${msi}"`); await none(); step("no desktop shortcut when asked not to");
  // In place of the setup program, and back
  const bySetup = () => Number(ps(`(Start-Process '${setup}' -Wait -PassThru -ArgumentList '/S').ExitCode`)); assert.equal(bySetup(), 0); only(theirs, { v: V, msi: false }); run(`/i "${msi}"`); await until("the setup copy goes", () => !existsSync(theirs) && programs().length === 1); await wait(1500); only(mine); step("it takes the place of a copy from the setup program");
  assert.equal(bySetup(), 0); assert.ok(!existsSync(mine)); only(theirs, { v: V, msi: false }); step("and the setup program takes the place of the MSI's"); ps(`Start-Process -Wait '${join(theirs, "..", "uninstall.exe")}' -ArgumentList '/S'`); await none();
  // For everyone
  run(`/i "${msi}" ALLUSERS=1`); only(all, { all: true }); step("for everyone, in Program Files"); run(`/i "${msi}" MSIINSTALLPERUSER=1 ALLUSERS=2`, [0, 1603, 1638]); only(all, { all: true }); run(`/i "${next}"`, [1603]); only(all, { all: true }); assert.notEqual(bySetup(), 0); only(all, { all: true }); step("no second copy beside it, from either installer");
  run(`/i "${next}" ALLUSERS=1`); only(all, { v: "99.0.0", all: true }); run(`/x "${next}"`); await none(); run(`/i "${msi}"`); run(`/i "${next}" ALLUSERS=1`, [1603]); only(mine); run(`/x "${msi}"`); await none(); step("upgraded and removed for everyone, and refused beside a personal copy");
  console.log("PASS"); process.exit(0);
} catch (e) {
  console.error("FAIL", e.stack?.slice(0, 1500)); try { console.error(JSON.stringify(programs()), links(), opens()); } catch {}
  try { const l = readdirSync(out).filter((x) => x.endsWith(".log")).sort((x, y) => parseInt(x.slice(4)) - parseInt(y.slice(4))).pop(), t = readFileSync(join(out, l), "utf16le").split(/\r?\n/), i = t.findIndex((x) => /return value 3/i.test(x)); console.error(l, (i < 0 ? t.slice(-60) : t.slice(Math.max(0, i - 40), i + 5)).join("\n")); } catch {} process.exit(1);
}
