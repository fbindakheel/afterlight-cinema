import { createElement, Fragment, type ReactNode } from "react";
import { create } from "zustand";

/** One phrase, or its plural forms. English is the key itself, so anything not translated yet reads in English. */
type Entry = string | Partial<Record<Intl.LDMLPluralRule, string>>;
type Dict = Record<string, Entry>;
type Vars = Record<string, string | number>;

/** To add a language: put `locales/<code>.json` beside the others and add its own name here. `npm run locales` lists what is missing. */
export const languages = [
  { id: "en", name: "English" }, { id: "ar", name: "العربية" }, { id: "es", name: "Español" }, { id: "fr", name: "Français" }, { id: "de", name: "Deutsch" }, { id: "tr", name: "Türkçe" },
  { id: "ja", name: "日本語" }, { id: "ko", name: "한국어" }, { id: "zh", name: "简体中文" }, { id: "pt", name: "Português" }, { id: "ru", name: "Русский" },
];
const files = import.meta.glob<{ default: Dict }>("../locales/*.json");
let dict: Dict = {}, tag = "en", rules = new Intl.PluralRules("en"), digits = new Intl.NumberFormat("en"), shapes: [RegExp, string, string[]][] = [];
export const useLang = create<{ lang: string; rtl: boolean }>(() => ({ lang: "en", rtl: false }));

/** The first language Windows prefers that the app speaks. */
export function systemLang(list: readonly string[] = navigator.languages ?? [navigator.language]) {
  for (const l of list) { const id = l.toLowerCase().split("-")[0]!; if (languages.some((x) => x.id === id)) return id; }
  return "en";
}
/** For dates and numbers: the person's own region when it speaks this language. Digits stay 0-9 so times line up. */
export const locale = () => tag;
export async function setLang(want: string | undefined) {
  const lang = want && languages.some((l) => l.id === want) ? want : systemLang();
  let next: Dict = {};
  if (lang !== "en") try { next = (await files[`../locales/${lang}.json`]!()).default; } catch { /* Stays in English rather than failing to open. */ }
  dict = next; shapes = [];
  tag = (navigator.languages ?? []).find((l) => l.toLowerCase().split("-")[0] === lang) ?? (lang === "zh" ? "zh-CN" : lang);
  if (lang === "ar") tag += "-u-nu-latn";
  rules = new Intl.PluralRules(lang); digits = new Intl.NumberFormat(tag);
  const rtl = lang === "ar", h = document.documentElement; h.lang = lang; h.dir = rtl ? "rtl" : "ltr";
  if (useLang.getState().lang !== lang) useLang.setState({ lang, rtl });
}
const fill = (s: string, v?: Vars) => v ? s.replace(/\{(\w+)\}/g, (all, k: string) => { const x = v[k]; return x === undefined ? all : typeof x === "number" ? digits.format(x) : x; }) : s;
/** Numbers are written the reader's way; pass a year or a code as text. */
export const num = (n: number, places = 0) => new Intl.NumberFormat(tag, { minimumFractionDigits: places, maximumFractionDigits: places }).format(n);
export const t = (s: string, v?: Vars): string => { const e = dict[s]; return fill(typeof e === "string" ? e : s, v); };
/** `{n}` is the count. The key in a language file is both English forms, joined with "|". */
export function tn(n: number, one: string, other: string, v?: Vars): string {
  const e = dict[`${one}|${other}`], s = e && typeof e === "object" ? e[rules.select(n)] ?? e.other : undefined;
  return fill(s ?? (n === 1 ? one : other), { n, ...v });
}
/** A phrase with something live inside it: `<b>` for emphasis, `{name}` for a link or a value. */
export function tx(s: string, v: Record<string, ReactNode>, plural?: { n: number; other: string }): ReactNode {
  const raw = plural ? tn(plural.n, s, plural.other) : t(s);
  const parts = (x: string): ReactNode[] => x.split(/(\{\w+\})/).map((p, i) => { const k = /^\{(\w+)\}$/.exec(p)?.[1]; return k && k in v ? createElement(Fragment, { key: i }, typeof v[k] === "number" ? digits.format(v[k]) : v[k]) : p; });
  return raw.split(/(<b>.*?<\/b>)/).map((p, i) => { const b = /^<b>(.*)<\/b>$/.exec(p)?.[1]; return b !== undefined ? createElement("b", { key: i, className: "font-semibold text-ink" }, ...parts(b)) : createElement(Fragment, { key: i }, ...parts(p)); });
}
/** Messages from the engine and the host arrive in English. Known ones are translated, with their names and numbers kept. */
export function said(s: string): string {
  if (typeof dict[s] === "string") return dict[s];
  if (!shapes.length) for (const [k, e] of Object.entries(dict)) if (typeof e === "string" && k.includes("{") && k.length > 8) {
    const names: string[] = []; shapes.push([new RegExp(`^${k.split(/\{(\w+)\}/).map((p, i) => i % 2 ? (names.push(p), "(.+?)") : p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("")}$`, "s"), e, names]);
  }
  for (const [re, e, names] of shapes) { const m = re.exec(s); if (m) return fill(e, Object.fromEntries(names.map((n, i) => [n, m[i + 1]!]))); }
  return s;
}
export const listOf = (a: string[]) => new Intl.ListFormat(tag, { type: "conjunction" }).format(a);
