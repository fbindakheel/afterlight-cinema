// Drives the installed app on real Windows: sign up, share, play, and look at the actual screen.
// Usage: node tests/windows_app.mjs <afterlight-cinema.exe> <output dir>
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";
const root = resolve(import.meta.dirname, ".."), { chromium } = createRequire(join(root, "apps/desktop/package.json"))("playwright-core");
const [exe, out] = [resolve(process.argv[2]), resolve(process.argv[3])]; mkdirSync(out, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms)), step = (s) => console.log("ok ", s);
const ps = (script) => execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
// Captures what a person would see, and samples a grid from the middle of the picture.
const look = (name) => JSON.parse(ps(`Add-Type -AssemblyName System.Drawing,System.Windows.Forms; $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; $g=[Drawing.Graphics]::FromImage($i); $g.CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${join(out, name)}.png'); $o=@(); foreach($y in 0.3,0.4,0.5,0.6){ foreach($x in 0.2,0.35,0.5,0.65){ $p=$i.GetPixel([int]($b.Width*$x),[int]($b.Height*$y)); $o+=,@($p.R,$p.G,$p.B) } }; ConvertTo-Json -Compress $o`));
const tree = () => JSON.parse(ps(`$a=Get-CimInstance Win32_Process; $ids=@((Get-Process afterlight-cinema).Id); do { $n=$ids.Count; $ids+=@($a | ? { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | % ProcessId) } while ($ids.Count -ne $n); $p=$ids | % { Get-Process -Id $_ -EA SilentlyContinue }; ConvertTo-Json -Compress @{ count=@($p).Count; privateMB=[int](($p | Measure-Object PrivateMemorySize64 -Sum).Sum/1MB); workingMB=[int](($p | Measure-Object WorkingSet64 -Sum).Sum/1MB); cpu=($p | Measure-Object CPU -Sum).Sum; own=[int]((Get-Process afterlight-cinema).PrivateMemorySize64/1MB) }`));
const profile = mkdtempSync(join(tmpdir(), "alc-"));
// If anything shows through the player, it will be this colour.
const behind = spawn("powershell", ["-NoProfile", "-Command", "Add-Type -AssemblyName System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.WindowState='Maximized'; $f.FormBorderStyle='None'; $f.BackColor='Magenta'; [Windows.Forms.Application]::Run($f)"]);
await wait(5000);
const report = {}, started = Date.now();
const app = spawn(exe, { env: { ...process.env, AFTERLIGHT_PROFILE: profile, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9333" } });
let browser;
try {
  for (let i = 0; !browser; i++) { try { browser = await chromium.connectOverCDP("http://127.0.0.1:9333"); } catch (e) { if (i > 120) throw e; await wait(250); } }
  let page; for (let i = 0; !page && i < 80; i++) { page = browser.contexts()[0]?.pages().find((p) => !p.url().startsWith('devtools')); if (!page) await wait(250); }
  page.setDefaultTimeout(30000);
  await page.getByText("Host from this PC").waitFor(); report.first_start_ms = Date.now() - started; step(`opens in ${report.first_start_ms} ms`);
  await page.getByText("Host from this PC").click(); await page.getByLabel("Your name").fill("Layla"); await page.getByLabel("Username").fill("layla"); await page.getByLabel("Password").fill("moonlight-88"); await page.getByRole("button", { name: "Start hosting" }).click(); await page.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Create room" }).first().click(); await page.getByLabel("Room name").fill("Thursday Screening"); await page.getByRole("dialog").getByRole("button", { name: "Create room" }).click();
  await page.getByText("Drop a movie or a whole season here").waitFor(); step("hosts and creates a room");
  await wait(15000); const a = tree(); await wait(20000); const b = tree(); report.idle = { processes: b.count, private_mb: b.privateMB, working_mb: b.workingMB, own_process_mb: b.own, cpu_percent_of_one_core: +(((b.cpu - a.cpu) / 20) * 100).toFixed(2) }; step(`idle ${JSON.stringify(report.idle)}`);
  const room = (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("rpc", { method: "api", params: { method: "room.list", params: {} } })))[0].id;
  await page.evaluate(([room, f]) => window.__TAURI_INTERNALS__.invoke("rpc", { method: "share.add", params: { room, paths: [f] } }), [room, join(root, "tests/fixtures/The.Salt.Road.2021.mkv")]);
  await page.getByText("AR + EN").waitFor(); step("shares a film and finds both subtitle tracks"); look("room");
  await page.getByRole("button", { name: /for everyone/ }).click({ force: true }); await page.getByText("Everyone's ready").waitFor(); await wait(6000);
  const film = look("player"); console.log("    pixels", JSON.stringify(film));
  const magenta = film.filter(([r, g, b]) => r > 200 && g < 60 && b > 200).length, flat = new Set(film.map((p) => p.join())).size;
  assert.equal(magenta, 0, "the desktop shows through the player");
  assert.ok(flat > 5 && film.some((p) => Math.max(...p) > 60), "no picture is visible");
  step("the film is really on screen, and nothing behind the app shows through");
  report.hwdec = await page.evaluate(() => new Promise((r) => { const t = setInterval(() => {}, 1e6); clearInterval(t); r(null); }));
  const c = tree(); report.playing = { private_mb: c.privateMB, working_mb: c.workingMB, own_process_mb: c.own }; step(`playing ${JSON.stringify(report.playing)}`);
  await page.mouse.move(400, 300); await page.keyboard.press("KeyF"); await wait(3000); const full = look("fullscreen"); assert.equal(full.filter(([r, g, b]) => r > 200 && g < 60 && b > 200).length, 0); assert.ok(new Set(full.map((p) => p.join())).size > 5); step("full screen");
  await page.keyboard.press("Escape"); await wait(1500);
  await page.mouse.move(420, 320); await page.getByRole("button", { name: "Subtitles", exact: true }).click(); await page.getByRole("button", { name: "Arabic and English" }).click(); await page.keyboard.press("Escape"); await wait(4500); look("dual-subtitles");
  await page.mouse.move(430, 330); await page.getByRole("button", { name: "Back to the room" }).click(); await wait(1000); look("room-playing"); step("back to the room");
  delete report.hwdec; writeFileSync(join(out, "report.json"), JSON.stringify(report, null, 2)); console.log("PASS", JSON.stringify(report));
} catch (e) { console.error("FAIL", e.message);
  // Screenshots aren't always at hand, so describe the state in words too.
  console.error("app exit code:", app.exitCode, app.signalCode); try { console.error(ps("Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe' or Name='afterlight-cinema.exe'\" | % { $_.Name + ' ' + $_.CommandLine.Substring(0,[Math]::Min(700,$_.CommandLine.Length)) }; Get-Process | ? MainWindowTitle | % { $_.ProcessName + ' | ' + $_.MainWindowTitle }")); } catch {}
  try { console.error(ps(`Get-ChildItem -Recurse '${profile}' -Filter *.log* | % { Get-Content $_.FullName -Tail 40 }`)); } catch {} try { look("failure"); } catch {} process.exitCode = 1; } finally { await browser?.close().catch(() => {}); app.kill(); behind.kill(); setTimeout(() => process.exit(), 1500); }
