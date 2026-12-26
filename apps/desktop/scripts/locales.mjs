// Finds every text the app can show and compares it with each language file.
//   npm run locales            what is missing, unused or damaged, per language; fails if anything is
//   npm run locales -- list    every text, one JSON line each
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url)), ui = join(here, "../src"), root = join(here, "../../..");
const files = (dir, end) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? files(join(dir, e.name), end) : end.test(e.name) ? [join(dir, e.name)] : []);
const STR = `"((?:[^"\\\\\\n]|\\\\.)*)"`, text = (s) => JSON.parse(`"${s}"`);

/** Texts in the interface: tr("…"), tn(n, "one", "other") and tx("…", {…}, { n, other: "…" }). */
export function shown() {
  const one = new Set(), many = new Set();
  for (const f of files(ui, /\.tsx?$/)) {
    if (/(\.test\.tsx?|i18n\.ts)$/.test(f)) continue;
    const s = readFileSync(f, "utf8");
    for (const m of s.matchAll(new RegExp(`\\btr\\(${STR}`, "g"))) one.add(text(m[1]));
    for (const m of s.matchAll(new RegExp(`\\btn\\((?:[^"]*?), ${STR}, ${STR}`, "g"))) many.add(`${text(m[1])}|${text(m[2])}`);
    for (const m of s.matchAll(new RegExp(`\\btx\\(${STR}`, "g"))) {
      // The plural form of a rich text comes at the end of the same call.
      let i = m.index + 3, deep = 1, quote = "";
      for (; deep && i < s.length; i++) { const c = s[i]; if (quote) { if (c === "\\") i++; else if (c === quote) quote = ""; } else if (c === '"' || c === "`") quote = c; else if (c === "(") deep++; else if (c === ")") deep--; }
      const other = new RegExp(`other: ${STR} \\}\\)$`).exec(s.slice(m.index, i));
      if (other) many.add(`${text(m[1])}|${text(other[1])}`); else one.add(text(m[1]));
    }
  }
  return { one, many };
}

/** Sentences the engine and the host send. They arrive in English and are looked up by their shape. */
export function sent() {
  const out = new Set(), not = /^(\{n\} \{m\}$|You translate|\[|Where were|Listening on|Afterlight Cinema couldn't|SELECT|INSERT|UPDATE|DELETE)|\\u|\n/;
  const add = (raw) => { let n = 0; const s = raw.replace(/\\\n\s*/g, "").replace(/\\"/g, '"').replace(/\{(\w*)(?::[^}]*)?\}/g, (_, k) => `{${k || ++n}}`).trim(); if (!not.test(s)) out.add(s); };
  for (const dir of ["crates/engine/src", "crates/server/src", "apps/desktop/src-tauri/src"]) for (const f of files(join(root, dir), /\.rs$/)) {
    // Said to whoever runs a server by itself, in a console or in Server Hub, never in the app.
    if (/(main|admin|private)\.rs$/.test(f) && dir.startsWith("crates")) continue;
    const s = readFileSync(f, "utf8").split(/#\[cfg\(test\)\]\s*mod /)[0].replace(/^\s*\/\/.*$/gm, "").replace(/(?:tracing::)?(?:info|warn|debug|error|trace)!\([\s\S]*?\);/g, "").replace(/\.expect\("[^"]*"\)/g, "");
    for (const m of s.matchAll(/"((?:[^"\\]|\\[\s\S])*)"/g)) if (/^\s?(\{\w*\})?[A-Z{][^\n]*\s\S[\s\S]*(?:\.|[:.] \{\w*\}|\{said\}\))$/.test(m[1]) && /[a-z]{2} /.test(m[1])) add(m[1]);
    // Notes on single subtitle lines, and what a check of a track found.
    for (const m of s.matchAll(/(?:flag: Some\(|flag = Some\(|get_or_insert\(|issues\.push\()\s*(?:format!\()?\s*"([^"]+)"/g)) add(m[1]);
    // What someone may not do, and which field was wrong, are named inside those sentences.
    if (dir.includes("server")) for (const m of s.matchAll(/(?:denied\(|\|p\| p\.\w+,\s*)"([^"]+)"/g)) add(m[1]);
    if (dir.includes("server")) for (const m of s.matchAll(/\bneed\([^()"]*(?:\([^()]*\))?[^()"]*,\s*\d+,\s*"([^"]+)"/g)) add(m[1]);
  }
  return out;
}
const holes = (s) => [...s.matchAll(/\{(\w+)\}|<\/?b>/g)].map((m) => m[0]).sort().join();

/** Everything wrong with one language, as plain sentences. */
export function faults(code) {
  const d = JSON.parse(readFileSync(join(ui, "locales", `${code}.json`), "utf8")), { one, many } = shown(), rust = sent(), bad = [];
  const forms = new Intl.PluralRules(code).resolvedOptions().pluralCategories;
  for (const k of new Set([...one, ...rust])) { const v = d[k]; if (typeof v !== "string" || !v.trim()) bad.push(`missing: ${k}`); else if (holes(v) !== holes(k)) bad.push(`placeholders differ: ${k} → ${v}`); }
  for (const k of many) {
    const v = d[k], [a, b] = k.split("|");
    if (typeof v !== "object") { bad.push(`missing plural: ${k}`); continue; }
    for (const f of forms) if (!v[f]?.trim()) bad.push(`no "${f}" form: ${k}`);
    // "One friend" may leave the number out; every other form has to carry what English does.
    for (const [f, x] of Object.entries(v)) { const want = holes(b), got = holes(x); if (got !== want && !(["zero", "one", "two"].includes(f) && (got === holes(a) || got === want.replace(/\{n\},?|,\{n\}/, "")))) bad.push(`placeholders differ (${f}): ${k} → ${x}`); if (!forms.includes(f)) bad.push(`"${f}" isn't a form of this language: ${k}`); }
  }
  for (const k of Object.keys(d)) if (!one.has(k) && !many.has(k) && !rust.has(k)) bad.push(`no longer used: ${k}`);
  return bad;
}
export const codes = () => readdirSync(join(ui, "locales")).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5));

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv[2] === "list") { const { one, many } = shown(); for (const k of new Set([...one, ...sent(), ...many])) console.log(JSON.stringify(k)); }
  else { let n = 0; for (const c of codes()) { const b = faults(c); n += b.length; console.log(`${c}: ${b.length ? `${b.length} to fix` : "complete"}`); for (const x of b.slice(0, 40)) console.log(`  ${x}`); } process.exitCode = n ? 1 : 0; }
}
