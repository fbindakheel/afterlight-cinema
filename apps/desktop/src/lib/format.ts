import type { Media, Role, SubMeta } from "./types";
import { locale, num, tn, tr, useLang } from "./i18n";
const units = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"], short = ["B", "KB", "MB", "GB", "TB"];
export const bytes = (n: number) => { let i = 0; while (n >= 1000 && i < 4) { n /= 1000; i++; } const places = n >= 100 || i === 0 ? 0 : 1; return useLang.getState().lang === "en" ? `${num(n, places)} ${short[i]}` : new Intl.NumberFormat(locale(), { style: "unit", unit: units[i], minimumFractionDigits: places, maximumFractionDigits: places }).format(n); };
/** The short name of a unit on its own, for beside a field. */
export const unitName = (unit: "gigabyte" | "megabit-per-second") => useLang.getState().lang === "en" ? { gigabyte: "GB", "megabit-per-second": "Mbps" }[unit] : new Intl.NumberFormat(locale(), { style: "unit", unit }).formatToParts(2).filter((p) => p.type === "unit").map((p) => p.value).join(" ").trim();
export const speedText = (n: number) => tr("{size}/s", { size: bytes(n) });
export const clock = (s: number) => { s = Math.max(0, Math.floor(s || 0)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = String(s % 60).padStart(2, "0"); return h ? `${h}:${String(m).padStart(2, "0")}:${x}` : `${m}:${x}`; };
export const span = (s: number) => { const m = Math.round(s / 60); return m < 1 ? tr("{n} s", { n: Math.round(s) }) : m < 60 ? tr("{n} min", { n: m }) : m % 60 ? tr("{h} h {m} min", { h: Math.floor(m / 60), m: m % 60 }) : tr("{h} h", { h: Math.floor(m / 60) }); };
export const episode = (m: { season: number | null; episode: number | null }) => m.season != null && m.episode != null ? tr("S{season} E{episode}", { season: String(m.season), episode: String(m.episode) }) : m.episode != null ? tr("Episode {number}", { number: String(m.episode) }) : "";
export const fullTitle = (m: { title: string; season: number | null; episode: number | null }) => [m.title, episode(m)].filter(Boolean).join(" · ");
export const resolution = (m: Media) => { const { width: w, height: h } = m.info; return !w ? "" : w >= 3200 ? "4K" : w >= 2300 ? "1440p" : w >= 1800 ? "1080p" : w >= 1200 ? "720p" : `${h}p`; };
/** Names of languages come from the system, in the language of the app. */
export const langName = (l: string | null | undefined) => { if (!l || l === "und") return tr("Unknown"); try { return new Intl.DisplayNames(locale(), { type: "language" }).of(l) ?? l.toUpperCase(); } catch { return l.toUpperCase(); } };
export const ago = (t: number, now = Date.now()) => { const s = (now - t) / 1000; return s < 60 ? tr("just now") : s < 3600 ? tr("{n} min ago", { n: Math.floor(s / 60) }) : s < 86400 ? tr("{n} h ago", { n: Math.floor(s / 3600) }) : s < 604800 ? tn(Math.floor(s / 86400), "{n} day ago", "{n} days ago") : new Date(t).toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" }); };
export const when = (t: number) => new Date(t).toLocaleString(locale(), { weekday: "short", day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
const rank: Record<Role, number> = { member: 0, moderator: 1, owner: 2 };
export const can = (mine: Role, need: Role) => rank[mine] >= rank[need];
/** Prefer human-made tracks; machine-made ones fill the gaps. */
const order = ["edited", "embedded", "sidecar", "imported", "translated", "asr"];
/** Still being made: it covers a part of the film and grows while people watch. */
export const growing = (s: SubMeta) => s.part != null;
export const bestSub = (m: Media, lang: string) => m.subs.filter((s) => s.lang === lang).sort((a, b) => (order.indexOf(a.origin) - order.indexOf(b.origin)) || Number(growing(a)) - Number(growing(b)))[0];
export const originName: Record<string, string> = { embedded: tr("From the file"), sidecar: tr("Subtitle file"), asr: tr("Generated from speech"), translated: tr("Machine translation"), edited: tr("Corrected by hand"), imported: tr("Imported") };
