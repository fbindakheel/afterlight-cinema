import { useQuery } from "@tanstack/react-query";
import { Check, Download, Ear, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { openLink, rpc } from "../lib/bridge";
import { act, useApp } from "../lib/state";
import { episode, langName } from "../lib/format";
import { Button, Dialog, Input, Row, Section, cx } from "../components/ui";
import type { Media, Room } from "../lib/types";
import { langs, useImport } from "./subtitles";
import { listOf, tn, tr } from "../lib/i18n";

interface Hit { from: "open" | "subdl"; id: string; lang: string; release: string; format: string; hearing: boolean; machine: boolean; trusted: boolean; foreign: boolean; downloads: number; fps: number | null; fit: "exact" | "likely" | "maybe" }
const service = { open: "OpenSubtitles", subdl: "SubDL" };
const fits = { exact: [tr("Made for this file"), "text-good"], likely: [tr("Likely fits"), "text-soft"], maybe: [tr("May need timing"), "text-faint"] } as const;
const useKeys = () => useQuery({ queryKey: ["settings", "find"], queryFn: () => rpc<{ open: boolean; subdl: boolean }>("subs.find.state") });
/** The film somebody is looking for subtitles for. */
export const useFind = create<{ room: string; media: string } | { room: null }>(() => ({ room: null }));

export function FindDialog({ room, list }: { room: Room; list: Media[] }) {
  const w = useFind(), m = w.room === room.id ? list.find((x) => x.id === w.media) : undefined, close = () => useFind.setState({ room: null }, true);
  if (!m) return null;
  return <Dialog open wide onClose={close} title={tr("Find subtitles online")} note={<span dir="auto">{[m.title, episode(m), !m.episode && m.year].filter(Boolean).join(", ")}</span>}><Finder key={m.id} m={m} room={room} close={close} /></Dialog>;
}
function Finder({ m, room, close }: { m: Media; room: Room; close: () => void }) {
  const { prefs: p, setPrefs, go } = useApp(), { data: keys } = useKeys(), [title, setTitle] = useState(m.title), [asked, setAsked] = useState({ title: m.title, n: 0 }), [getting, setGetting] = useState("");
  const on = p.findLangs, ready = !!keys && (keys.open || keys.subdl);
  const { data, error, isFetching } = useQuery({ queryKey: ["find", m.id, asked, on], enabled: ready && on.length > 0, retry: false, staleTime: 600_000, queryFn: () => rpc<{ notes: string[]; list: Hit[] }>("subs.find", { media: m.id, langs: on, title: asked.title }) });
  if (keys && !ready) return <div className="space-y-4 text-sm"><p className="text-soft">{tr("Afterlight can search OpenSubtitles and SubDL. Both are free, and each needs a key from your own free account there. One of them is enough.")}</p><Button tone="solid" onClick={() => { close(); useApp.setState({ watching: false }); go({ p: "settings", tab: "subtitles" }); }}>{tr("Add a key in Settings")}</Button></div>;
  const get = async (h: Hit) => { setGetting(h.id); const r = await act(() => rpc<{ path: string; lang: string }>("subs.find.get", { from: h.from, id: h.id, media: m.id })); setGetting(""); if (!r) return; close(); useImport.setState({ room: room.id, media: m.id, path: r.path, lang: r.lang }, true); };
  return <div className="space-y-4">
    <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); setAsked({ title: title.trim() || m.title, n: asked.n + 1 }); }}><Input aria-label={tr("Title to search for")} value={title} onChange={(e) => setTitle(e.target.value)} /><Button type="submit" icon={Search} disabled={!ready || isFetching}>{tr("Search")}</Button></form>
    <div role="group" aria-label={tr("Languages")} className="flex flex-wrap gap-1.5">{langs.filter((l) => l !== "und").map((l) => { const yes = on.includes(l); return <button key={l} aria-pressed={yes} disabled={!yes && on.length >= 6} onClick={() => setPrefs({ findLangs: yes ? on.filter((x) => x !== l) : [...on, l] })} className={cx("h-7 rounded-full px-3 text-xs ring-1 ring-inset disabled:opacity-35", yes ? "bg-glow/20 text-ink ring-glow/60" : "text-soft ring-white/12 enabled:hover:text-ink")}>{langName(l)}</button>; })}</div>
    <div aria-live="polite" className="min-h-40">{!on.length ? <p className="text-sm text-soft">{tr("Choose at least one language.")}</p> : error ? <p role="alert" className="text-sm text-bad">{(error as Error).message}</p> : isFetching || !data ? <div className="space-y-2"><div className="skeleton h-14" /><div className="skeleton h-14" /><div className="skeleton h-14" /></div> : <>
      {data.notes.map((n) => <p key={n} role="alert" className="mb-3 text-sm text-live">{n}</p>)}
      {!data.list.length ? (data.notes.length ? null : <p className="text-sm text-soft">{tr("Nothing found. Try the original title, a shorter one, or another language.")}</p>) : <ul aria-label={tr("Found subtitles")} className="-mx-2 max-h-[46vh] overflow-y-auto">{data.list.map((h) => { const [fit, tone] = fits[h.fit]; return <li key={h.from + h.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-white/4"><div className="min-w-0 flex-1"><div className="flex items-center gap-2 text-sm"><span className="shrink-0 font-medium">{langName(h.lang)}</span><span dir="auto" title={h.release} className="truncate text-soft">{h.release}</span></div>
        <div className="mt-0.5 flex flex-wrap items-center gap-x-3 text-xs text-faint"><span className={cx("inline-flex items-center gap-1", tone)}>{h.fit === "exact" && <Check size={12} />}{fit}</span><span>{service[h.from]}</span><span dir="ltr">{h.format.toUpperCase()}</span>{h.downloads > 0 && <span className="num">{tn(h.downloads, "{n} download", "{n} downloads")}</span>}{h.trusted && <span>{tr("Trusted uploader")}</span>}{h.hearing && <span className="inline-flex items-center gap-1"><Ear size={12} />{tr("With sound descriptions")}</span>}{h.machine && <span className="text-live">{tr("Machine translation")}</span>}{h.foreign && <span className="text-live">{tr("Foreign lines only")}</span>}</div></div>
        <Button size="sm" icon={Download} disabled={!!getting} aria-label={tr("Get {language}, {release}", { language: langName(h.lang), release: h.release })} onClick={() => void get(h)}>{getting === h.id ? tr("Getting it") : tr("Get")}</Button></li>; })}</ul>}</>}</div>
    <p className="text-xs text-faint">{keys?.open ? tr("Searching sends the title, year, episode and languages to {sites}, and a checksum of the file if it's on this PC. You see the lines before anything is added.", { sites: keys.subdl ? listOf(["OpenSubtitles", "SubDL"]) : "OpenSubtitles" }) : tr("Searching sends the title, year, episode and languages to {sites}. You see the lines before anything is added.", { sites: "SubDL" })}</p></div>;
}

/** The person's own keys. They go in and never come back out. */
export function FindSettings() {
  const { data: keys } = useKeys();
  return <Section title={tr("Finding subtitles online")}><p className="max-w-[70ch] pb-2 text-sm text-soft">{tr("Optional. Nothing is sent until you search. Keys are kept by Windows on this PC and never reach your friends.")}</p>
    <Key id="open" set={keys?.open} note={tr("Finds subtitles made for your exact file. Create a free account, then an API key under API consumers. Free downloads are limited per day.")} page="https://www.opensubtitles.com/en/consumers" />
    <Key id="subdl" set={keys?.subdl} note={tr("Good for Arabic. Create a free account and copy the API key from your panel.")} page="https://subdl.com/panel/api" /></Section>;
}
function Key({ id, set, note, page }: { id: "open" | "subdl"; set?: boolean; note: string; page: string }) {
  const name = service[id], [v, setV] = useState(""), [busy, setBusy] = useState(false), put = async (key: string | null) => { setBusy(true); if (await act(() => rpc("subs.find.key", { from: id, key }), key ? tr("{name} is ready.", { name }) : tr("Key removed."))) setV(""); setBusy(false); };
  useEffect(() => { setV(""); }, [set]);
  return <Row title={name} note={<>{note} <button className="underline hover:text-glow" onClick={() => void openLink(page)}>{tr("Open {name}", { name })}</button></>}><form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); void put(v); }}><Input type="password" autoComplete="off" dir="ltr" className="w-52" aria-label={tr("{name} key", { name })} placeholder={set ? tr("A key is saved") : tr("Paste your key")} value={v} onChange={(e) => setV(e.target.value)} /><Button type="submit" disabled={!v.trim() || busy}>{busy ? tr("Checking") : tr("Save")}</Button>{set && <Button tone="plain" disabled={busy} aria-label={tr("Remove the {name} key", { name })} onClick={() => void put(null)}>{tr("Remove")}</Button>}</form></Row>;
}
