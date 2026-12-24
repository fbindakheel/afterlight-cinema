import type { Media, Role, SubMeta } from "./types";
export const bytes = (n: number) => { const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0; while (n >= 1000 && i < 4) { n /= 1000; i++; } return `${n >= 100 || i === 0 ? Math.round(n) : n.toFixed(1)} ${u[i]}`; };
export const clock = (s: number) => { s = Math.max(0, Math.floor(s || 0)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = String(s % 60).padStart(2, "0"); return h ? `${h}:${String(m).padStart(2, "0")}:${x}` : `${m}:${x}`; };
export const span = (s: number) => { const m = Math.round(s / 60); return m < 1 ? `${Math.round(s)} s` : m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`; };
export const episode = (m: { season: number | null; episode: number | null }) => m.season != null && m.episode != null ? `S${m.season} E${m.episode}` : m.episode != null ? `Episode ${m.episode}` : "";
export const fullTitle = (m: { title: string; season: number | null; episode: number | null }) => [m.title, episode(m)].filter(Boolean).join(" · ");
export const resolution = (m: Media) => { const { width: w, height: h } = m.info; return !w ? "" : w >= 3200 ? "4K" : w >= 2300 ? "1440p" : w >= 1800 ? "1080p" : w >= 1200 ? "720p" : `${h}p`; };
const names: Record<string, string> = { ar: "Arabic", en: "English", ja: "Japanese", ko: "Korean", zh: "Chinese", fr: "French", es: "Spanish", de: "German", it: "Italian", pt: "Portuguese", ru: "Russian", tr: "Turkish", hi: "Hindi", ur: "Urdu", fa: "Persian", id: "Indonesian", und: "Unknown" };
export const langName = (l: string | null | undefined) => (l ? names[l] ?? l.toUpperCase() : "Unknown");
export const ago = (t: number, now = Date.now()) => { const s = (now - t) / 1000; return s < 60 ? "just now" : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? `${Math.floor(s / 3600)} h ago` : s < 604800 ? `${Math.floor(s / 86400)} d ago` : new Date(t).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }); };
export const when = (t: number) => new Date(t).toLocaleString(undefined, { weekday: "short", day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
const rank: Record<Role, number> = { member: 0, moderator: 1, owner: 2 };
export const can = (mine: Role, need: Role) => rank[mine] >= rank[need];
/** Prefer human-made tracks; machine-made ones fill the gaps. */
const order = ["edited", "embedded", "sidecar", "imported", "translated", "asr"];
/** Still being made: it covers a part of the film and grows while people watch. */
export const growing = (s: SubMeta) => s.part != null;
export const bestSub = (m: Media, lang: string) => m.subs.filter((s) => s.lang === lang).sort((a, b) => (order.indexOf(a.origin) - order.indexOf(b.origin)) || Number(growing(a)) - Number(growing(b)))[0];
export const originName: Record<string, string> = { embedded: "From the file", sidecar: "Subtitle file", asr: "Generated from speech", translated: "Machine translation", edited: "Corrected by hand", imported: "Imported" };
