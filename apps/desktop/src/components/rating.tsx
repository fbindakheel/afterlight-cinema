import { useEffect, useRef, useState } from "react";
import { CalendarPlus, Heart, PencilLine, Search, Trash2, X } from "lucide-react";
import { api } from "../lib/bridge";
import { act, qc, useApp, useFinished } from "../lib/state";
import { dayText, kindName, localDay, openTitle, save, useMediaTitle, useRating, useSearch, useTitle, words, type Patch } from "../lib/ratings";
import type { Card } from "../lib/types";
import { MyScore, Poster } from "./art";
import { Button, Dialog, Field, IconButton, Input, Pick, Switch, cx, shrink } from "./ui";

/** Ten steps that light up as they rise. Arrow keys, digits (0 is ten) and the mouse all work. */
export function Scale({ value, onPick, busy, size = "lg" }: { value: number | null; onPick: (n: number) => void; busy?: boolean; size?: "lg" | "sm" }) {
  const [over, setOver] = useState<number | null>(null), refs = useRef<(HTMLButtonElement | null)[]>([]), n = over ?? value ?? 0, sm = size === "sm";
  const key = (e: React.KeyboardEvent) => {
    const d = /^\d$/.test(e.key) ? Number(e.key) || 10 : null, step = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key];
    const to = d ?? (e.key === "Home" ? 1 : e.key === "End" ? 10 : step ? Math.min(10, Math.max(1, (value ?? (step > 0 ? 0 : 11)) + step)) : null);
    if (to) { e.preventDefault(); e.stopPropagation(); onPick(to); refs.current[to]?.focus(); }
  };
  return <div className={cx("flex items-end", sm ? "gap-4" : "gap-6")}><div role="radiogroup" tabIndex={-1} aria-label="Your rating from 1 to 10" onKeyDown={key} onPointerLeave={() => setOver(null)} className={cx("flex flex-1 items-end", sm ? "h-12" : "h-[76px]")}>
    {Array.from({ length: 10 }, (_, i) => i + 1).map((i) => <button key={i} type="button" role="radio" ref={(e) => { refs.current[i] = e; }} aria-checked={value === i} aria-label={`${i}, ${words[i]}`} disabled={busy} tabIndex={value === i || (!value && i === 1) ? 0 : -1} onPointerEnter={() => setOver(i)} onFocus={() => setOver(null)} onClick={() => onPick(i)} className="group/k flex h-full min-w-0 flex-1 items-end rounded-sm px-[2.5px]">
      <span className={cx("grid w-full place-items-end justify-center rounded-[4px] transition-[background-color,height] duration-150 ease-out", i <= n ? (over !== null && over !== value ? "bg-glow/75" : "bg-glow") : "bg-white/10 group-hover/k:bg-white/20")} style={{ height: `${(sm ? 40 : 34) + i * (sm ? 5 : 6) + (i === n ? 6 : 0)}%` }}><span className={cx("num pb-1 font-semibold", sm ? "text-[11px]" : "text-xs", i <= n ? "text-glow-ink" : "text-soft")}>{i}</span></span></button>)}</div>
    <div aria-live="polite" className={sm ? "w-24" : "w-32"}><div className={cx("num leading-none font-semibold tracking-tight", sm ? "text-2xl" : "text-5xl", !n && "text-faint")}>{n || "–"}</div><div className={cx("mt-1 whitespace-nowrap", sm ? "text-xs" : "text-sm", n ? "text-soft" : "text-faint")}>{n ? words[n] : "Not rated"}</div></div></div>;
}
export const seenBy = [{ id: "friends", label: "Friends" }, { id: "private", label: "Only me" }, { id: "public", label: "Everyone on this host" }];

function RateDialog({ card, media }: { card: Card; media: string | null }) {
  const close = () => useRating.setState({ card: null, media: null }), { data: t } = useTitle(card.key), m = t?.card.mine ?? card.mine;
  const [n, setN] = useState<number | null>(m?.rating ?? null), [fav, setFav] = useState(!!m?.favorite), [text, setText] = useState(m?.review ?? ""), [writing, setW] = useState(!!m?.review), [vis, setVis] = useState(m?.visibility ?? ""), [again, setAgain] = useState(!!media && !!m?.watched), [day, setDay] = useState(localDay()), [dated, setDated] = useState(true), [sure, setSure] = useState(false), [busy, setBusy] = useState(false);
  const first = !m?.watched, go = async (p: Patch, done: string) => { setBusy(true); const r = await save(card, p, done); setBusy(false); if (r) { if (media) void api("cat.asked", { media }); close(); } };
  const submit = () => void go({ ...(n !== (m?.rating ?? null) ? { rating: n } : {}), ...(first ? { watched: true, day: dated ? day : null } : again ? { again: true, day: dated ? day : null } : {}), favorite: fav, review: writing ? text : "", ...(vis ? { visibility: vis } : {}) }, n ? `Rated ${n}, ${words[n]}.` : "Saved.");
  return <Dialog open onClose={close} title={first ? "Log and rate" : "Your rating"}><form onSubmit={(e) => { e.preventDefault(); submit(); }}>
    <div className="mb-6 flex items-center gap-4"><Poster card={card} size="w185" className="w-14 rounded-sm" /><div className="min-w-0"><div dir="auto" className="line-clamp-2 text-base font-medium">{card.title}</div><div className="num mt-0.5 text-sm text-soft">{[card.year, kindName(card)].filter(Boolean).join(" · ")}</div></div></div>
    <Scale value={n} onPick={setN} busy={busy} />
    <div className="mt-6 divide-y divide-line border-y border-line text-sm">
      {!first && !!t?.watches.length && <div className="py-3"><div className="mb-1.5 text-soft">{t.watches.length === 1 ? "Watched once" : `Watched ${t.watches.length} times`}</div><ul className="flex flex-wrap gap-1.5">{t.watches.map((w) => <li key={w.id} className="num flex h-7 items-center rounded-sm bg-white/7 pl-2.5 text-xs">{w.day ? dayText(w.day) : "No date"}{t.watches.length > 1 ? <button type="button" aria-label={`Remove ${w.day ?? "undated"} watch`} className="ml-1 grid size-7 place-items-center text-faint hover:text-ink" onClick={() => void act(() => api("lib.unwatch", { id: w.id })).then(() => qc.invalidateQueries({ queryKey: ["cat", "title", card.key] }))}><X size={13} /></button> : <span className="w-2.5" />}</li>)}</ul></div>}
      {!first && <div className="flex min-h-12 items-center gap-3 py-2"><CalendarPlus size={16} className="text-soft" /><span className="flex-1">Watched it again</span><Switch label="Watched it again" on={again} set={setAgain} /></div>}
      {(first || again) && <div className="flex min-h-12 items-center gap-3 py-2"><span className="flex-1">Date watched</span>{dated ? <span className="w-40"><Input type="date" aria-label="Date watched" dir="ltr" max={localDay()} value={day} onChange={(e) => setDay(e.target.value)} required /></span> : <span className="text-faint">No date</span>}<Button size="sm" tone="plain" onClick={() => setDated(!dated)}>{dated ? "I don't remember" : "Add a date"}</Button></div>}
      <div className="flex min-h-12 items-center gap-3 py-2"><Heart size={16} className={fav ? "text-glow" : "text-soft"} fill={fav ? "currentColor" : "none"} /><span className="flex-1">Favorite</span><Switch label="Favorite" on={fav} set={setFav} /></div>
      <div className="flex min-h-12 items-center gap-3 py-2"><span className="flex-1">Who can see this</span><Pick label="Who can see this" value={vis || m?.visibility || ""} onChange={setVis} options={[...(vis || m ? [] : [{ id: "", label: "My usual setting" }]), ...seenBy]} /></div>
      <div className="py-2">{writing ? <Field label="Short review"><textarea dir="auto" autoFocus={!m?.review} maxLength={2000} rows={4} value={text} onChange={(e) => setText(e.target.value)} className="w-full resize-none rounded-md bg-white/6 px-3 py-2 text-sm ring-1 ring-white/10 outline-none ring-inset focus:ring-2 focus:ring-glow" /></Field> : <button type="button" className="flex h-8 items-center gap-3 text-soft hover:text-ink" onClick={() => setW(true)}><PencilLine size={16} />Write a short review</button>}</div></div>
    <div className="mt-5 flex items-center gap-2"><Button type="submit" tone="solid" disabled={busy}>Save</Button><Button onClick={close}>Cancel</Button><span className="flex-1" />{m?.rating && <Button tone="plain" disabled={busy} onClick={() => void go({ rating: null }, "Rating removed. It's still marked as watched.")}>Remove rating</Button>}{!first && <Button tone={sure ? "danger" : "plain"} disabled={busy} icon={sure ? Trash2 : undefined} onClick={() => sure ? void go({ watched: false }, "Marked as not watched.") : setSure(true)}>{sure ? "Remove dates and rating" : "Not watched"}</Button>}</div></form></Dialog>;
}

export function useDebounced<T>(v: T, ms = 300) { const [d, set] = useState(v); useEffect(() => { const t = setTimeout(() => set(v), ms); return () => clearTimeout(t); }, [v, ms]); return d; }
/** Finds one title: for logging, or to correct what a shared file was matched with. */
export function Finder({ start = "", onPick, options }: { start?: string; onPick: (c: Card) => void; options?: Card[] }) {
  const [q, setQ] = useState(start), term = useDebounced(q.trim()), { data, isFetching, error } = useSearch(term, ""), [manual, setM] = useState(false);
  const list = term.length > 1 ? data?.pages.flatMap((p) => p.items) ?? [] : options ?? [], notes = data?.pages[0]?.notes ?? [];
  if (manual) return <Manual title={q} onDone={onPick} onBack={() => setM(false)} />;
  return <><div className="relative"><Search size={16} className="absolute top-3 left-3 text-faint" /><Input autoFocus aria-label="Search for a title" placeholder="Title, in any language" className="h-10 pl-9" value={q} onChange={(e) => setQ(e.target.value)} /></div>
    <ul className="mt-3 h-80 overflow-y-auto" aria-busy={isFetching}>{list.slice(0, 40).map((c) => <li key={c.key}><button className="flex w-full items-center gap-3.5 rounded-md p-2 text-left hover:bg-white/7" onClick={() => onPick(c)}><Poster card={c} size="w92" className="w-10 rounded-[3px] text-[8px]" /><span className="min-w-0 flex-1"><span dir="auto" className="block truncate text-sm font-medium">{c.title}</span><span dir="auto" className="num block truncate text-xs text-soft">{[c.year, kindName(c), c.original !== c.title && c.original].filter(Boolean).join(" · ")}</span></span>{c.mine?.rating && <MyScore n={c.mine.rating} />}</button></li>)}
      {!list.length && <li className="px-2 py-3 text-sm text-faint">{term.length < 2 ? "Type at least two letters." : isFetching ? "Searching" : error ? (error as Error).message : "Nothing found under that name."}</li>}{list.length > 0 && notes.map((n) => <li key={n} className="px-2 pt-3 text-xs text-faint">{n}</li>)}</ul>
    <button className="mt-3 text-sm text-soft hover:text-ink" onClick={() => setM(true)}>Can't find it? Add it by hand</button></>;
}
function Manual({ title, onDone, onBack }: { title: string; onDone: (c: Card) => void; onBack: () => void }) {
  const [v, set] = useState({ title, kind: "movie", film: false, year: "", minutes: "", genre: "", poster: null as string | null });
  return <form className="space-y-4" onSubmit={async (e) => { e.preventDefault(); const c = await act(() => api<Card>("cat.add", { title: v.title, kind: v.kind, series: v.kind === "tv" || (v.kind === "anime" && !v.film), year: v.year ? Number(v.year) : null, runtime: v.minutes ? Number(v.minutes) : null, genres: v.genre.split(",").map((g) => g.trim()).filter(Boolean), poster: v.poster })); if (c) onDone(c); }}>
    <Field label="Title"><Input autoFocus required maxLength={200} value={v.title} onChange={(e) => set({ ...v, title: e.target.value })} /></Field><div className="grid grid-cols-3 gap-3"><Field label="Type"><Pick label="Type" className="w-full min-w-0" value={v.kind} onChange={(kind) => set({ ...v, kind })} options={[{ id: "movie", label: "Movie" }, { id: "tv", label: "TV show" }, { id: "anime", label: "Anime" }]} /></Field><Field label="Year"><Input type="number" min={1870} max={2100} value={v.year} onChange={(e) => set({ ...v, year: e.target.value })} /></Field><Field label="Minutes"><Input type="number" min={1} max={2000} value={v.minutes} onChange={(e) => set({ ...v, minutes: e.target.value })} /></Field></div>
    {v.kind === "anime" && <div className="flex items-center text-sm"><span className="flex-1">It's a single film</span><Switch label="It's a single film" on={v.film} set={(film) => set({ ...v, film })} /></div>}<Field label="Genres, separated by commas"><Input value={v.genre} onChange={(e) => set({ ...v, genre: e.target.value })} /></Field>
    <Field label="Poster (optional)"><input type="file" accept="image/*" className="text-xs text-soft file:mr-3 file:h-8 file:rounded-md file:border-0 file:bg-white/10 file:px-3 file:text-ink" onChange={async (e) => { const f = e.target.files?.[0]; if (f) set({ ...v, poster: await shrink(f, 400, 600) }); }} /></Field>
    <p className="text-xs text-faint">Only you see a title you add, unless you share a rating of it.</p><div className="flex gap-2"><Button type="submit" tone="solid">Add title</Button><Button onClick={onBack}>Back to search</Button></div></form>;
}

/** Asks about a film after it ends, once, and only when nothing is playing on screen. */
function Finished({ media }: { media: string }) {
  const done = () => { void api("cat.asked", { media }).catch(() => {}); useFinished.setState((s) => ({ queue: s.queue.filter((q) => q.media !== media) })); };
  const { data, error } = useMediaTitle(media), [fix, setFix] = useState(false), [busy, setBusy] = useState(false), c = data?.card, m = c?.mine;
  // A series already rated isn't asked about again after every episode.
  const skip = !!error || data?.asked || (c?.series && m?.rating); useEffect(() => { if (skip) done(); }, [skip]); // eslint-disable-line
  if (!data || skip) return null;
  const link = async (x: Card) => { if (await act(() => api("cat.link", { media, key: x.key }))) { await qc.invalidateQueries({ queryKey: ["cat", "media", media] }); setFix(false); } };
  const put = async (p: Patch, text: string) => { setBusy(true); const r = await save(c!, p, text); setBusy(false); if (r) done(); };
  return <><section aria-label="Rate what you watched" className="pop fixed right-6 bottom-6 z-40 w-[430px] rounded-lg bg-raised p-5 shadow-2xl ring-1 ring-line">
    <div className="mb-4 flex items-start gap-3.5">{c && <Poster card={c} size="w185" className="w-12 rounded-[3px] text-[8px]" />}<div className="min-w-0 flex-1"><div className="text-xs text-soft">{c ? (m?.watched ? "You've seen this before" : "You finished") : "You finished something. Which title was it?"}</div>{c && <><button dir="auto" className="line-clamp-2 text-left text-base font-medium hover:underline" onClick={() => openTitle(c)}>{c.title}{c.year && <span className="num font-normal text-soft"> {c.year}</span>}</button><button className="mt-0.5 text-xs text-faint underline hover:text-ink" onClick={() => setFix(true)}>Not the right title</button></>}</div><IconButton icon={X} label="Not now" size={16} className="-mt-1.5 -mr-2 size-8" onClick={done} /></div>
    {c ? <><Scale size="sm" busy={busy} value={m?.rating ?? null} onPick={(n) => void put({ rating: n, ...(m?.watched ? { again: true } : { watched: true }), day: localDay() }, `Rated ${n}, ${words[n]}.`)} /><div className="mt-4 flex gap-2"><Button size="sm" disabled={busy} onClick={() => void put(m?.watched ? { again: true, day: localDay() } : { watched: true, day: localDay() }, m?.watched ? "Logged another watch." : "Marked as watched.")}>{m?.watched ? "Log it again" : "Just mark as watched"}</Button><Button size="sm" tone="plain" onClick={() => { useRating.setState({ card: c, media }); done(); }}>Add a review</Button></div></> : <div className="flex gap-2"><Button tone="solid" onClick={() => setFix(true)}>Choose the title</Button><Button tone="plain" onClick={done}>Not now</Button></div>}</section>
    <Dialog open={fix} onClose={() => setFix(false)} title="Which title was it?" note="Your choice also sets the artwork for this file in the room.">{fix && <Finder options={data.options} onPick={(x) => void link(x)} />}</Dialog></>;
}

export function RatingWindows() {
  const { card, media, log, prefill } = useRating(), watching = useApp((s) => s.watching), next = useFinished((s) => s.queue[0]);
  return <>{card && <RateDialog key={card.key} card={card} media={media} />}<Dialog open={log} onClose={() => useRating.setState({ log: false })} title="What did you watch?">{log && <Finder start={prefill} onPick={(c) => useRating.setState({ card: c, log: false, media: null })} />}</Dialog>{next && !watching && !card && !log && <Finished key={next.media} media={next.media} />}</>;
}
