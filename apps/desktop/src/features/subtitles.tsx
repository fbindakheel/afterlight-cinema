import { useQuery } from "@tanstack/react-query";
import { AudioLines, Captions, ChevronLeft, Clock3, EllipsisVertical, FileUp, Lock, RotateCcw, Search, Type, Undo2, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { api, pickFiles, rpc } from "../lib/bridge";
import { act, playerSet, toast, useApp, useMe, useTracks, type Prefs, keyCap } from "../lib/state";
import { bestSub, can, growing, fullTitle, langName, originName } from "../lib/format";
import { Avatar, Bar, Button, Dialog, Field, Input, Menu, Pick, Switch, cx, type Item } from "../components/ui";
import { SubStyleControls } from "./player";
import { useFind } from "./find";
import type { Media, Room, SubMeta } from "../lib/types";
import { num, said, tn, tr } from "../lib/i18n";

export interface SyncJob { id: string; media: string; stage: "queued" | "listening" | "matching" | "done" | "unsure" | "failed"; progress: number; confidence?: number; moved?: number; error?: string; pieces?: SubMeta["pieces"] }
const busy = (j?: SyncJob) => !!j && ["queued", "listening", "matching"].includes(j.stage);
export const isLocal = (id: string) => id.startsWith("local:");
export const useSyncs = () => useQuery({ queryKey: ["subsync"], queryFn: async () => new Map((await rpc<SyncJob[]>("subs.sync.list")).map((j) => [j.id, j])) });
/** Tracks kept on this PC only, for one video. */
export const useLocalSubs = (hash: string | undefined) => useQuery({ queryKey: ["subs.local", hash], enabled: !!hash, queryFn: () => rpc<SubMeta[]>("subs.local", { hash }) });
/** A subtitle file waiting for its questions to be answered. */
export const useImport = create<{ room: string; media: string; path: string; lang?: string } | { path: null }>(() => ({ path: null }));
export const subFile = /\.(srt|ass|ssa|vtt)$/i;
export const importFor = async (room: string, media: string) => { const p = await pickFiles({ subtitles: true }); if (p[0]) useImport.setState({ room, media, path: p[0] }, true); };

const sec = (s: number) => `${s > 0 ? "+" : "−"}${tr("{n} s", { n: num(Math.abs(s), Math.abs(s) < 10 && Math.abs(s * 10) % 1 > 0.01 ? 2 : 1) })}`;
/** What has been done to a track's timing, in a few words. */
export function timingText(t: SubMeta, j?: SyncJob): { text: string; tone: string; note?: string } {
  if (growing(t)) return { text: tr("Being made, {n}% of the film so far", { n: Math.round(t.part! * 100) }), tone: "text-live", note: tr("New lines appear while you watch, the scene you are at first.") };
  if (busy(j)) return { text: j!.stage === "listening" ? tr("Listening to the film, {n}%", { n: Math.round(j!.progress * 100) }) : j!.stage === "queued" ? tr("Waiting to match") : tr("Matching"), tone: "text-live" };
  if (j?.stage === "failed") return { text: tr("Couldn't match"), tone: "text-bad", note: j.error && said(j.error) };
  if (j?.stage === "unsure") return { text: tr("Not sure it fits"), tone: "text-live", note: tr("The lines don't clearly match this film's speech, so nothing was changed. The file may be for another version.") };
  
  if (t.pieces.length) return { text: t.shift ? tr("Matched to the film, then {change}", { change: sec(t.shift) }) : tr("Matched to the film"), tone: "text-good", note: [(t.confidence ?? 0) >= 75 ? tr("Strong match with the speech.") : tr("Fair match with the speech."), t.pieces.length > 1 && tn(t.pieces.length, "Adjusted in {n} part.", "Adjusted in {n} parts.")].filter(Boolean).join(" ") };
  if (t.shift) return { text: tr("Moved {time}", { time: sec(t.shift) }), tone: "text-soft", note: tr("Adjusted by hand") };
  return t.confidence != null ? { text: tr("In time with the film"), tone: "text-good" } : { text: tr("Original timing"), tone: "text-faint" };
}

/** Applies this person's own choice, look and personal delay. Only their player changes. */
export function useSubtitles(m: Media | undefined, loaded: boolean) {
  const p = useApp((s) => s.prefs), set = useApp((s) => s.setPrefs), { data: t } = useTracks(), { data: own } = useLocalSubs(m?.hash);
  const all = [...(m?.subs ?? []), ...(own ?? [])], chosen = m && p.subs !== "off" ? all.find((s) => s.id === p.subPicks[m.hash]) : undefined;
  const ar = m && bestSub(m, "ar"), en = m && bestSub(m, "en"), orig = m?.subs.find((s) => !["ar", "en"].includes(s.lang));
  const [a, b] = chosen ? [chosen, undefined] : p.subs === "ar+en" ? [ar ?? en, ar && en] : p.subs === "ar" ? [ar] : p.subs === "en" ? [en] : p.subs === "original" ? [orig] : [];
  const send = (s: SubMeta | undefined) => s ? { id: s.id, rev: s.rev, pieces: s.pieces, shift: s.shift } : null, want = JSON.stringify([send(a), send(b)]), style = JSON.stringify([p.subStyle, p.subStyle2, p.subMargin]), nudge = a ? p.subNudge[a.id] ?? 0 : 0;
  useEffect(() => { if (!loaded) return; const h = setTimeout(() => { const [primary, secondary] = JSON.parse(want); void act(() => rpc("player.subs", { primary, secondary, style: p.subStyle, second_style: p.subStyle2, margin: p.subMargin })); }, 60); return () => clearTimeout(h); }, [m?.id, loaded, want, b ? style : ""]); // eslint-disable-line
  useEffect(() => { if (loaded) void playerSet("sub-delay", nudge / 1000); }, [m?.id, loaded, nudge]);
  useEffect(() => { if (!loaded) return; const s = p.subStyle, hex = (c: string, x: number) => `#${Math.round(x * 255).toString(16).padStart(2, "0")}${c.slice(1)}`.toUpperCase(); for (const [k, v] of [["sub-font", s.font], ["sub-font-size", s.size * 0.79], ["sub-color", s.color], ["sub-outline-size", s.outline * 1.1], ["sub-border-style", s.background > 0 ? "background-box" : "outline-and-shadow"], ["sub-back-color", hex("#000000", s.background)], ["sub-pos", 100 - (p.subMargin - 48) / 10.8], ["sub-line-spacing", p.subLine]] as const) void rpc("player.set", { key: k, value: v }).catch(() => {}); }, [loaded, m?.id, style, p.subLine]); // eslint-disable-line
  useEffect(() => { if (!loaded || !p.audioLang) return; const x = t?.tracks.find((y) => y.type === "audio" && y.lang === p.audioLang); if (x && !x.selected) void playerSet("aid", x.id); }, [loaded, m?.id, !!t?.tracks.length]); // eslint-disable-line
  return { all, active: a, second: b, chosen: !!chosen, nudge, move: (ms: number) => { if (a) { const n = Math.max(-600_000, Math.min(600_000, nudge + ms)); set({ subNudge: keep(p.subNudge, a.id, n || undefined) }); toast(n ? n > 0 ? tr("Subtitles {n} ms later, for you only.", { n }) : tr("Subtitles {n} ms earlier, for you only.", { n: -n }) : tr("Your subtitle delay is off.")); } } };
}
/** Remembers a couple of hundred choices and forgets the oldest. */
function keep<T>(o: Record<string, T>, k: string, v: T | undefined): Record<string, T> { const e = Object.entries(o).filter(([x]) => x !== k); return Object.fromEntries(v === undefined ? e : [...e.slice(-199), [k, v]]); }
export const choose = (m: Media, t: SubMeta | null) => { const { prefs: p, setPrefs } = useApp.getState(); setPrefs({ subPicks: keep(p.subPicks, m.hash, t?.id), ...(t && p.subs === "off" ? { subs: ["ar", "en"].includes(t.lang) ? (t.lang as Prefs["subs"]) : "original" } : {}) }); };

const setTime = (m: Media, t: SubMeta, v: { pieces?: SubMeta["pieces"]; shift?: number }, done?: string) => act(() => rpc("subs.time", { id: t.id, media: m.id, ...v }), done);
const sync = (m: Media, t: SubMeta) => act(() => rpc("subs.sync", { id: t.id, media: m.id }));
export function useTrackMenu(m: Media, room: Room, on: { edit?: () => void } = {}) {
  const me = useMe(), { data: jobs } = useSyncs(), may = can(room.my_role, room.perms.upload);
  return (t: SubMeta): Item[] => {
    const own = isLocal(t.id), ok = own || may, j = jobs?.get(t.id);
    return [
      busy(j) ? { label: tr("Stop matching"), icon: AudioLines, run: () => void rpc("subs.sync.cancel", { id: t.id }) } : { label: tr("Match to the film"), icon: AudioLines, disabled: !ok || growing(t), run: () => void sync(m, t) },
      ...(j?.stage === "unsure" && j.pieces?.length ? [{ label: tr("Try the uncertain match"), disabled: !ok, run: () => { void setTime(m, t, { pieces: j.pieces!, shift: 0 }); void rpc("subs.sync.clear", { id: t.id }); } }] : []),
      ...(t.pieces.length ? [{ label: tr("Undo the match"), icon: Undo2, disabled: !ok, run: () => void setTime(m, t, { pieces: [] }) }] : []),
      ...(t.pieces.length || t.shift ? [{ label: tr("Restore the original timing"), icon: RotateCcw, disabled: !ok, run: () => void setTime(m, t, { pieces: [], shift: 0 }, tr("Back to the file's own timing.")) }] : []), { label: "", sep: true },
      ...(own ? [{ label: tr("Share with the room"), icon: Users, disabled: !may, run: () => void act(async () => { const r = await rpc<{ id: string }>("subs.share", { id: t.id, media: m.id }); choose(m, { ...t, id: r.id }); }, tr("Everyone in the room has these subtitles now.")) }] : [{ label: tr("Edit lines"), disabled: !may || growing(t), run: () => { on.edit?.(); useApp.setState({ editing: t.id }); } }, { label: tr("Save a copy"), run: () => void act(async () => { const r = await rpc<{ path: string }>("subs.export", { id: t.id, name: fullTitle(m).replace(" · ", " ") }); toast(tr("Saved to {path}", { path: r.path })); }) }]),
      { label: own ? tr("Remove from this PC") : tr("Remove for everyone"), danger: true, disabled: !(own || (may && (t.by === me || room.my_role !== "member" || !t.by))), run: () => void act(() => own ? rpc("subs.local.remove", { id: t.id }) : api("sub.remove", { id: t.id }), tr("Removed.")) },
    ];
  };
}
export function Track({ t, m, room, on, pick, menu }: { t: SubMeta; m: Media; room: Room; on?: boolean; pick?: () => void; menu: Item[] }) {
  const { data: jobs } = useSyncs(), j = jobs?.get(t.id), s = timingText(t, j), by = room.members.find((x) => x.user.id === t.by)?.user, own = isLocal(t.id);
  const body = <><span className="flex items-center gap-2"><span className="font-medium">{langName(t.lang)}</span><span className={cx("inline-flex items-center gap-1 text-xs", own ? "text-live" : "text-faint")}>{own ? <><Lock size={11} />{tr("Only you")}</> : <><Users size={11} />{tr("Room")}</>}</span>{t.flagged > 0 && <span className="text-xs text-live">{tr("{n} to review", { n: t.flagged })}</span>}</span>
    <span dir="auto" className="mt-0.5 block truncate text-xs text-soft">{[originName[t.origin], t.detail].filter(Boolean).join(", ")}</span><span title={s.note} className={cx("mt-0.5 block text-xs", s.tone)}>{s.text}</span>{busy(j) && <Bar value={j!.stage === "matching" ? 1 : j!.progress} className="mt-1.5" />}{(j?.stage === "failed" || j?.stage === "unsure") && <span className="mt-1 block text-xs text-faint">{s.note}</span>}</>;
  return <li data-track={m.id} className={cx("group flex items-start gap-2 rounded-md py-2 pe-1 ps-3 transition-colors duration-100", on ? "bg-glow/16" : pick && "hover:bg-white/6")}>
    {pick ? <button role="radio" aria-checked={!!on} onClick={pick} className="flex min-w-0 flex-1 items-start gap-3 text-start"><span className={cx("mt-1 size-3.5 shrink-0 rounded-full ring-2 ring-inset", on ? "bg-white ring-glow" : "ring-white/30")} /><span className="min-w-0 flex-1">{body}</span></button> : <div className="min-w-0 flex-1">{body}</div>}
    {by && <span title={tr("Added by {name}", { name: by.display_name })} className="mt-1"><Avatar user={by} size={20} /></span>}<Menu items={menu}><button aria-label={tr("Options for {language} subtitles", { language: langName(t.lang) })} className="grid size-8 shrink-0 place-items-center rounded-md text-soft hover:bg-white/10 hover:text-ink"><EllipsisVertical size={16} /></button></Menu></li>;
}

const steps = [-1000, -500, -100, 100, 500, 1000];
/** Two separate corrections: one everybody gets, and one that is only yours. */
function Timing({ m, room, t, nudge }: { m: Media; room: Room; t: SubMeta; nudge: number }) {
  const { prefs: p, setPrefs } = useApp(), may = isLocal(t.id) || can(room.my_role, room.perms.upload), shared = !isLocal(t.id), [all, setAll] = useState(false), { data: jobs } = useSyncs(), j = jobs?.get(t.id), s = timingText(t, j);
  const everyone = (all && may) || !shared, now = Math.round(everyone ? t.shift * 1000 : nudge), [local, setLocal] = useState<number | null>(null), shown = local ?? now, [typed, setTyped] = useState<string | null>(null);
  useEffect(() => { setLocal(null); }, [now]);
  const put = (ms: number) => { const v = Math.max(-600_000, Math.min(600_000, Math.round(ms))); setLocal(v); if (everyone) void setTime(m, t, { shift: v / 1000 }).then((r) => { if (r === undefined) setLocal(null); }); else setPrefs({ subNudge: keep(p.subNudge, t.id, v || undefined) }); };
  return <div><div className="mb-4 flex items-baseline gap-2"><span className="font-medium">{langName(t.lang)}</span><span dir="auto" className="min-w-0 flex-1 truncate text-xs text-faint">{t.detail || originName[t.origin]}</span></div>
    <div className="mb-5 rounded-md bg-white/5 p-3.5"><div className="flex items-center gap-3"><div className="min-w-0 flex-1"><div className={cx("text-sm", s.tone === "text-faint" ? "text-ink" : s.tone)}>{s.text}</div><div className="mt-0.5 text-xs text-faint">{s.note ?? tr("Afterlight listens to the film on your PC and lines the subtitles up with the speech.")}</div></div>{busy(j) ? <Button size="sm" onClick={() => void rpc("subs.sync.cancel", { id: t.id })}>{tr("Cancel")}</Button> : <Button size="sm" tone={t.pieces.length ? "line" : "solid"} icon={AudioLines} disabled={!may || growing(t)} onClick={() => void sync(m, t)}>{t.pieces.length ? tr("Match again") : tr("Match")}</Button>}</div>{busy(j) && <Bar value={j!.stage === "matching" ? 1 : j!.progress} className="mt-3" />}
      {!busy(j) && t.pieces.length > 0 && may && <div className="mt-3 flex gap-2"><Button size="sm" icon={Undo2} onClick={() => void setTime(m, t, { pieces: [] })}>{tr("Undo the match")}</Button></div>}</div>
    {shared && <div role="group" aria-label={tr("Who this changes")} className="mb-4 grid grid-cols-2 gap-1 rounded-md bg-white/6 p-1 text-sm">{([[false, tr("Just for me")], [true, tr("For everyone")]] as const).map(([v, l]) => <button key={l} aria-pressed={all === v} disabled={v && !may} onClick={() => setAll(v)} className={cx("h-8 rounded-sm disabled:opacity-40", all === v ? "bg-white/14 text-ink" : "text-soft enabled:hover:text-ink")}>{l}</button>)}</div>}
    <div className="mb-3 text-center"><div className="num text-3xl font-semibold tracking-tight">{shown > 0 && "+"}{shown < 0 && "−"}{Math.abs(shown)}<span className="ms-1 text-base font-normal text-soft">{tr("ms")}</span></div><div className="text-xs text-faint">{shown === 0 ? tr("No extra delay") : shown > 0 ? tr("Shown later") : tr("Shown earlier")}</div></div>
    <div className="grid grid-cols-6 gap-1">{steps.map((d) => <button key={d} aria-label={(d < 0 ? tr("{n} ms earlier", { n: -d }) : tr("{n} ms later", { n: d }))} onClick={() => put(shown + d)} className="num h-9 rounded-md bg-white/8 text-xs hover:bg-white/16 active:bg-white/10">{d < 0 ? "−" : "+"}{Math.abs(d) === 1000 ? "1 s" : Math.abs(d)}</button>)}</div>
    <form className="mt-3 flex gap-2" onSubmit={(e) => { e.preventDefault(); const n = Number(typed); if (typed?.trim() && Number.isFinite(n)) { put(n); setTyped(null); } }}><Input type="number" step={10} aria-label={tr("Exact delay in milliseconds")} placeholder={tr("Exact delay in ms")} value={typed ?? ""} onChange={(e) => setTyped(e.target.value)} /><Button type="submit" disabled={!typed?.trim()}>{tr("Set")}</Button><Button tone="plain" disabled={!shown} onClick={() => put(0)}>{tr("Reset")}</Button></form>
    {(t.pieces.length > 0 || t.shift !== 0) && may && <button className="mt-4 flex items-center gap-2 text-sm text-soft hover:text-ink" onClick={() => void setTime(m, t, { pieces: [], shift: 0 }, tr("Back to the file's own timing."))}><RotateCcw size={14} />{shared ? tr("Restore the original timing for everyone") : tr("Restore the original timing")}</button>}
    <p className="mt-4 text-xs text-faint">{tr("While watching, {earlier} and {later} move them by 100 ms, just for you.", { earlier: keyCap(p.keys["Subtitles earlier"] ?? ""), later: keyCap(p.keys["Subtitles later"] ?? "") })}</p></div>;
}
export function SubtitlePanel({ m, room, subs }: { m: Media; room: Room; subs: ReturnType<typeof useSubtitles> }) {
  const { prefs: p, setPrefs } = useApp(), [view, setView] = useState<"" | "time" | "look">(""), menu = useTrackMenu(m, room), off = p.subs === "off";
  const has = (l: string) => m.subs.some((s) => s.lang === l), quick: [Prefs["subs"], string, boolean][] = [["ar", tr("Arabic"), has("ar")], ["en", tr("English"), has("en")], ["ar+en", tr("Both"), has("ar") && has("en")]];
  if (view) return <div className="pop"><button onClick={() => setView("")} className="mb-4 flex items-center gap-1 text-sm text-soft hover:text-ink"><ChevronLeft size={15} />{tr("Subtitles")}</button>{view === "look" ? <SubStyleControls /> : subs.active ? <Timing key={subs.active.id} m={m} room={room} t={subs.active} nudge={subs.nudge} /> : <p className="text-sm text-soft">{tr("Choose a track first.")}</p>}</div>;
  return <div className="text-sm"><div className="mb-3.5 flex items-center gap-3"><h2 className="flex-1 text-base font-medium">{tr("Subtitles")}</h2><span className="text-xs text-soft">{off ? tr("Off") : tr("On")}</span><Switch label={tr("Subtitles")} on={!off} set={(on) => setPrefs(on ? { subs: p.subsLast } : { subs: "off", subsLast: p.subs === "off" ? p.subsLast : p.subs })} /></div>
    <div role="group" aria-label={tr("Quick choice")} className="mb-3 grid grid-cols-3 gap-1 rounded-md bg-white/6 p-1">{quick.map(([k, l, ok]) => <button key={k} disabled={!ok} aria-pressed={!off && !subs.chosen && p.subs === k} onClick={() => { choose(m, null); setPrefs({ subs: k }); }} className={cx("h-8 rounded-sm disabled:opacity-35", !off && !subs.chosen && p.subs === k ? "bg-white/14 text-ink" : "text-soft enabled:hover:text-ink")}>{l}</button>)}</div>
    {subs.all.length ? <ul role="radiogroup" aria-label={tr("Tracks")} className="-mx-1 max-h-[34vh] space-y-0.5 overflow-y-auto">{subs.all.map((t) => <Track key={t.id} t={t} m={m} room={room} on={!off && (t.id === subs.active?.id || t.id === subs.second?.id)} pick={() => { if (off) setPrefs({ subs: ["ar", "en"].includes(t.lang) ? (t.lang as Prefs["subs"]) : "original" }); choose(m, t); }} menu={menu(t)} />)}</ul> : <p className="rounded-md bg-white/4 px-3 py-4 text-soft">{tr("No subtitles yet. Import a file, drop one onto the film, or find some online.")}</p>}
    <div className="mt-3.5 grid grid-cols-2 gap-1 border-t border-line pt-3.5">{([[tr("Import"), FileUp, () => void importFor(room.id, m.id), false], [tr("Find online"), Search, () => useFind.setState({ room: room.id, media: m.id }, true), false], [tr("Timing"), Clock3, () => setView("time"), !subs.active], [tr("Look"), Type, () => setView("look"), false]] as const).map(([l, I, run, dis]) => <button key={l} disabled={dis} onClick={run} className="flex h-9 items-center justify-center gap-2 rounded-md text-soft hover:bg-white/8 hover:text-ink disabled:opacity-35"><I size={16} />{l}</button>)}</div></div>;
}

export const langs = ["ar", "en", "ja", "ko", "fr", "es", "de", "it", "pt", "tr", "ru", "zh", "hi", "ur", "fa", "id", "und"];
export function ImportDialog({ room, list }: { room: Room; list: Media[] }) {
  const w = useImport(), { prefs: p, setPrefs } = useApp(), path = w.path, [media, setMedia] = useState(""), [lang, setLang] = useState(""), [share, setShare] = useState(true), [replace, setReplace] = useState(""), [going, setGoing] = useState(false), me = useMe();
  const { data: f, error } = useQuery({ queryKey: ["peek", path], enabled: !!path, gcTime: 0, queryFn: () => rpc<{ lang: string; cues: number; sample: string[]; end: number; name: string }>("subs.peek", { path }) });
  const id = w.path !== null ? w.media : "", told = w.path !== null ? w.lang : ""; useEffect(() => { setMedia(id); setReplace(""); }, [id, path]); useEffect(() => { if (f) setLang(f.lang || told || "und"); }, [f, told]);
  if (w.path === null || w.room !== room.id) return null;
  const close = () => useImport.setState({ path: null }, true), may = can(room.my_role, room.perms.upload), out = share && may, m = list.find((x) => x.id === media), mine = m?.subs.filter((s) => s.lang === lang && s.origin === "imported" && (s.by === me || room.my_role !== "member")) ?? [], long = m && f && f.end > m.info.duration + 60;
  const go = async () => { if (!m || w.path === null) return; setGoing(true); const r = await act(() => rpc<{ id: string }>("subs.import", { media: m.id, path: w.path, share: out, lang, replace: replace || null })); setGoing(false); if (!r) return; choose(m, { id: r.id, lang } as SubMeta); close(); toast(out ? tr("Everyone in the room has these subtitles now.") : tr("Added for you only.")); if (p.syncImports) void act(() => rpc("subs.sync", { id: r.id, media: m.id })); };
  return <Dialog open onClose={close} title={tr("Add subtitles")} note={<span dir="auto">{f?.name ?? w.path.split(/[\\/]/).pop()}</span>}>{error ? <p className="text-sm text-bad">{(error as Error).message}</p> : !f ? <div className="skeleton h-40" /> : <div className="space-y-4">
    {/* A few real lines, so a wrong file or garbled letters are caught before anyone else sees them. */}
    <div dir="auto" className="selectable space-y-1 rounded-md bg-black/45 px-4 py-3 text-center text-sm">{f.sample.map((l, i) => <p key={i} dir="auto" className="whitespace-pre-line">{l}</p>)}<p className="num pt-1 text-xs text-faint">{tn(f.cues, "{n} line", "{n} lines")}</p></div>
    {list.length > 1 && <Field label={tr("For")}><Pick label={tr("For")} className="w-full" value={media} onChange={setMedia} options={list.map((x) => ({ id: x.id, label: fullTitle(x) }))} /></Field>}
    <Field label={tr("Language")}><Pick label={tr("Language")} className="w-full" value={lang} onChange={(l) => { setLang(l); setReplace(""); }} options={langs.map((l) => ({ id: l, label: l === "und" ? tr("Another language") : langName(l) }))} /></Field>
    {out && mine.length > 0 && <Field label={tr("Add it as")}><Pick label={tr("Add it as")} className="w-full" value={replace} onChange={setReplace} options={[{ id: "", label: tr("A new track") }, ...mine.map((s) => ({ id: s.id, label: tr("Replacement for {language}", { language: s.detail || langName(s.lang) }) }))]} /></Field>}
    <div className="divide-y divide-line border-y border-line"><div className="flex min-h-14 items-center gap-4 py-2.5"><div className="flex-1 text-sm">{tr("Share with everyone in the room")}<div className="text-xs text-faint">{may ? tr("They get the file itself, through the host. Nobody has to download it.") : tr("Your role in this room can't add subtitles, so these stay with you.")}</div></div><Switch label={tr("Share with everyone in the room")} on={out} set={setShare} /></div>
      <div className="flex min-h-14 items-center gap-4 py-2.5"><div className="flex-1 text-sm">{tr("Match the timing to the film")}<div className="text-xs text-faint">{tr("Listens to the film on your PC. Your file stays as it is, and you can undo it.")}</div></div><Switch label={tr("Match the timing to the film")} on={p.syncImports} set={(syncImports) => setPrefs({ syncImports })} /></div></div>
    {long && <p className="text-xs text-live">{tr("These subtitles run longer than the film. They may be for another version.")}</p>}
    <Button tone="solid" size="lg" className="w-full" icon={Captions} disabled={going || !m} onClick={() => void go()}>{going ? tr("Adding") : tr("Add subtitles")}</Button></div>}</Dialog>;
}
