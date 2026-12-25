import { useState } from "react";
import { LogOut, Search, Star, Users } from "lucide-react";
import { api } from "../lib/bridge";
import { episode, span } from "../lib/format";
import { openTitle, rate, useGroupStats, useSitting, useSittings, words, type GroupFilter, type Kind, type Shared, type Sitting, genreName } from "../lib/ratings";
import { act, qc, useConn } from "../lib/state";
import type { Card, User } from "../lib/types";
import { More, Poster } from "../components/art";
import { useDebounced } from "../components/rating";
import { Avatar, Button, Dialog, Empty, Input, Pick, Section, Tip, cx } from "../components/ui";
import { Columns, Panel } from "./stats";
import { locale, num, tn, tr, tx } from "../lib/i18n";

const nameOf = (s: { card: Card | null; name: string }) => s.card?.title ?? s.name;
const date = (at: number, o: Intl.DateTimeFormatOptions) => new Date(at).toLocaleString(locale(), o);
type People = Map<string, User>;
const plate = (s: { card: Card | null; name: string }) => s.card ?? { poster: null, title: s.name, year: null };

/** One person's score beside their face. A missing score says nothing about why. */
function Score({ u, n }: { u: User; n: number | null }) {
  return <Tip text={n ? tr("{name} rated it {n}, {word}", { name: u.display_name, n, word: tr(words[n]!) }) : tr("{name}: no rating to show", { name: u.display_name })}><span className="flex items-center gap-1.5"><Avatar user={u} size={24} /><span className={cx("num w-5 text-sm", n ? "font-semibold" : "text-faint")}>{n ?? "–"}</span></span></Tip>;
}
function Line({ s, who, open }: { s: Sitting; who: People; open: () => void }) {
  return <li><button onClick={open} className="flex w-full items-center gap-5 border-b border-line/70 py-3 text-start hover:bg-white/4"><span className="w-16 shrink-0 text-center"><span className="num block text-xl leading-tight font-semibold">{date(s.started, { day: "numeric" })}</span><span className="block text-xs text-soft">{date(s.started, { weekday: "short" })}</span></span>
    <Poster card={plate(s)} size="w92" className="w-10 rounded-[3px] text-[7px]" /><span className="min-w-0 flex-1"><span dir="auto" className="block truncate font-medium">{nameOf(s)}</span><span className="num block truncate text-xs text-soft">{[episode(s), s.rough ? tr("Before version 0.5, so times are approximate") : date(s.started, { hour: "numeric", minute: "2-digit" }), s.seconds ? tr("{time} watched", { time: span(s.seconds) }) : "", s.room].filter(Boolean).join(" · ")}</span></span>
    <span className="hidden gap-4 md:flex">{s.people.slice(0, 5).map((p) => who.get(p.user) && <Score key={p.user} u={who.get(p.user)!} n={p.rating} />)}{s.people.length > 5 && <span className="num self-center text-xs text-faint">+{s.people.length - 5}</span>}</span><span className="num w-14 text-end text-xl font-semibold">{s.average === null ? "" : num(s.average, 1)}</span></button></li>;
}
function Ranked({ list, who, by }: { list: Shared[]; who: People; by: "average" | "gap" }) {
  return <ul>{list.map((x) => <li key={nameOf(x)} className="flex items-center gap-4 border-b border-line/70 py-2.5"><Poster card={plate(x)} size="w92" className="w-8 rounded-[3px] text-[7px]" /><button dir="auto" disabled={!x.card} className="min-w-0 flex-1 truncate text-start text-sm enabled:hover:underline" onClick={() => x.card && openTitle(x.card)}>{nameOf(x)}{x.times > 1 && <span className="num text-xs text-faint"> ×{x.times}</span>}</button><span className="flex gap-3">{x.ratings.slice(0, 4).map((r) => who.get(r.user) && <Score key={r.user} u={who.get(r.user)!} n={r.rating} />)}</span><span className="num w-10 text-end text-lg font-semibold">{by === "average" ? num(x.average!, 1) : x.gap}</span></li>)}</ul>;
}
function Evening({ id, close, open }: { id: string; close: () => void; open: (id: string) => void }) {
  const { data, error } = useSitting(id), { data: conn } = useConn(), me = conn?.current?.user, [sure, setSure] = useState(false), s = data?.play, who: People = new Map(data?.people.map((u) => [u.id, u]));
  const mine = s?.people.find((p) => p.user === me), rated = s?.people.filter((p) => p.rating) ?? [], gap = rated.length > 1 ? Math.max(...rated.map((p) => p.rating!)) - Math.min(...rated.map((p) => p.rating!)) : 0;
  const leave = async () => { if (await act(() => api("group.leave", { id }), tr("You're no longer in that record."))) { close(); void qc.invalidateQueries({ queryKey: ["lib"] }); } };
  return <Dialog open wide onClose={close} title={s ? nameOf(s) : tr("Watched together")} note={s && [episode(s), date(s.started, { weekday: "long", day: "numeric", month: "long", year: "numeric" }), s.room].filter(Boolean).join(" · ")}>
    {error ? <p className="py-6 text-sm text-soft">{(error as Error).message}</p> : !s ? <div className="skeleton h-40" /> : <div className="flex gap-7"><Poster card={plate(s)} size="w342" className="hidden w-40 shrink-0 self-start rounded-md sm:block" /><div className="min-w-0 flex-1">
      <p className="num mb-4 text-sm text-soft">{s.average !== null ? tx("The group gave it <b>{n}</b>.", { n: num(s.average, 1) }) : tr("Nobody here has shared a rating of it.")} {gap > 1 && tn(gap, "You were {n} point apart.", "You were {n} points apart.")}</p>
      <ul className="border-t border-line">{s.people.map((p) => { const u = who.get(p.user); return u && <li key={p.user} className="flex gap-3.5 border-b border-line py-3"><Avatar user={u} size={34} /><div className="min-w-0 flex-1"><div className="text-sm font-medium"><bdi>{u.display_name}</bdi></div><div className="num text-xs text-faint">{[tr("{time} watched", { time: span(p.seconds) }), p.completed ? tr("to the end") : "", (p.times ?? 0) > 1 ? tn(p.times!, "seen {n} time", "seen {n} times") : ""].filter(Boolean).join(" · ")}</div>{p.review && <p dir="auto" className="selectable mt-1.5 text-sm whitespace-pre-line text-soft">{p.review}</p>}</div><span className="num text-2xl font-semibold">{p.rating ?? <span className="text-sm font-normal text-faint">–</span>}</span></li>; })}</ul>
      {!!data!.others.length && <div className="mt-6"><h3 className="mb-1 text-sm text-soft">{tr("Other times you watched this together")}</h3><ul>{data!.others.slice(0, 12).map((o) => <li key={o.id}><button onClick={() => open(o.id)} className="num flex w-full gap-3 rounded-sm py-1.5 text-start text-sm hover:underline"><span className="flex-1">{date(o.started, { day: "numeric", month: "long", year: "numeric" })}</span><span className="text-soft">{episode(o)}</span><span className="text-faint">{o.seconds ? span(o.seconds) : ""}</span></button></li>)}</ul></div>}
      <div className="mt-6 flex flex-wrap gap-2">{s.card && <><Button icon={Star} tone={mine?.rating ? "line" : "solid"} onClick={() => { close(); rate(s.card!); }}>{mine?.rating ? tr("Change your rating") : tr("Rate it")}</Button><Button onClick={() => { close(); openTitle(s.card!); }}>{tr("Open its page")}</Button></>}<Button tone={sure ? "danger" : "plain"} icon={LogOut} onClick={() => sure ? void leave() : setSure(true)}>{sure ? tr("Remove me for good") : tr("Take me out of this record")}</Button></div>
      {sure && <p className="mt-2 text-xs text-faint">{tr("Friends will no longer see that you were there. Your own watch history and ratings stay.")}</p>}</div></div>}</Dialog>;
}

export function Together({ kind }: { kind: Kind }) {
  const [f, setF] = useState<Omit<GroupFilter, "kind">>({ q: "", genre: "", user: "", year: "" }), [text, setText] = useState(""), q = useDebounced(text.trim()), [open, setOpen] = useState<string | null>(null), filter = { ...f, q, kind }, set = (x: Partial<GroupFilter>) => setF({ ...f, ...x });
  const { data, isPending, error, hasNextPage, isFetchingNextPage, fetchNextPage } = useSittings(filter), { data: st } = useGroupStats(filter), { data: conn } = useConn(), me = conn?.current?.user;
  if (isPending) return <div className="space-y-3">{Array.from({ length: 6 }, (_, i) => <div key={i} className="skeleton h-16" />)}</div>;
  if (error) return <Empty icon={Users} title={tr("Your evenings couldn't be loaded")} note={(error as Error).message} />;
  const head = data.pages[0]!, items = data.pages.flatMap((p) => p.items), who: People = new Map(data.pages.flatMap((p) => p.people).map((u) => [u.id, u]));
  if (!head.all) return <Empty icon={Users} title={tr("Nothing watched together yet")} note={tr("When you and a friend watch in the same room, that evening is kept here with everyone's ratings, as far as each of them shares theirs. Only the people who were there can see it.")} />;
  const years = Array.from({ length: new Date().getFullYear() - new Date(head.first!).getFullYear() + 1 }, (_, i) => String(new Date().getFullYear() - i)), months = new Map<string, Sitting[]>();
  for (const s of items) { const k = date(s.started, { month: "long", year: "numeric" }); months.set(k, [...(months.get(k) ?? []), s]); }
  const both = (u: string) => u === me ? tr("You") : who.get(u)?.display_name ?? "";
  return <div className="[--series-1:#8878f0]">
    <div className="mb-7 flex flex-wrap items-center gap-2"><div className="relative w-72"><Search size={15} className="absolute start-3 top-2.5 text-faint" /><Input aria-label={tr("Search what you watched together")} placeholder={tr("Search what you watched together")} className="ps-9" value={text} onChange={(e) => setText(e.target.value)} /></div>
      <Pick label={tr("With")} value={f.user} onChange={(user) => set({ user })} options={[{ id: "", label: tr("Anyone") }, ...head.people.filter((u) => u.id !== me).map((u) => ({ id: u.id, label: u.display_name }))]} /><Pick label={tr("Year")} value={f.year} onChange={(year) => set({ year })} options={[{ id: "", label: tr("Any year") }, ...years.map((y) => ({ id: y, label: y }))]} /><Pick label={tr("Genre")} value={f.genre} onChange={(genre) => set({ genre })} options={[{ id: "", label: tr("Any genre") }, ...head.genres.map((g) => ({ id: g, label: genreName(g) }))]} />
      {st && <span className="num ms-auto text-sm text-soft">{[tn(st.sessions, "{n} evening", "{n} evenings"), tn(st.titles, "{n} title", "{n} titles"), st.seconds >= 60 ? span(st.seconds) : ""].filter(Boolean).join(" · ")}</span>}</div>
    {!items.length ? <Empty icon={Search} title={tr("Nothing matches")} note={tr("Change the search or filters to see more.")}><Button onClick={() => { setText(""); setF({ q: "", genre: "", user: "", year: "" }); }}>{tr("Clear filters")}</Button></Empty> : <div className="grid gap-x-14 gap-y-10 xl:grid-cols-[minmax(0,1fr)_minmax(0,460px)]"><div>{[...months].map(([m, l]) => <Section key={m} title={m}><ul className="border-t border-line">{l.map((s) => <Line key={s.id} s={s} who={who} open={() => setOpen(s.id)} />)}</ul></Section>)}<More on={!!hasNextPage && !isFetchingNextPage} load={() => void fetchNextPage()} /></div>
      {st && <div className="space-y-10">{!st.best.length && <Panel title={tr("Rated together")}><p className="text-sm text-faint">{tr("Once two of you have rated the same title and share it, your group's favorites show here.")}</p></Panel>}
        {!!st.best.length && <Panel title={tr("Your group's highest rated")} note={tr("Average of the ratings shared with you")}><Ranked list={st.best} who={who} by="average" /></Panel>}
        {!!st.split.length && <Panel title={tr("Where you disagreed")} note={tr("Points between the highest and lowest rating")}><Ranked list={st.split.slice(0, 5)} who={who} by="gap" /></Panel>}
        {!!st.between.length && <Panel title={tr("How close your tastes are")} note={tr("Average difference on titles you watched together and both rated")}><ul>{st.between.slice(0, 12).map((b) => <li key={b.a + b.b} className="flex items-center gap-3 border-b border-line/70 py-2.5 text-sm"><span dir="auto" className="min-w-0 flex-1 truncate">{tr("{a} and {b}", { a: both(b.a), b: both(b.b) })}{b.far && <span className="block truncate text-xs text-faint">{tr("furthest apart on {title}", { title: b.far.name })}</span>}</span><span className="num text-xs text-faint">{tn(b.both, "{n} title", "{n} titles")}</span><span className="num w-10 text-end text-lg font-semibold">{num(b.gap, 1)}</span></li>)}</ul></Panel>}
        {st.spread.some(Boolean) && <Panel title={tr("How the group rates")} note={tr("Each person's rating of a title counts once")}><Columns height={130} unit={(n) => tn(n, "{n} rating", "{n} ratings")} data={st.spread.map((n, i) => ({ name: String(i + 1), long: tr(words[i + 1]!), n }))} /></Panel>}</div>}</div>}
    {open && <Evening key={open} id={open} close={() => setOpen(null)} open={setOpen} />}</div>;
}
