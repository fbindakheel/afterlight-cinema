import { useState, type ReactNode } from "react";
import { ChartNoAxesColumn, Plus } from "lucide-react";
import { span } from "../lib/format";
import { useRating, useStats, words } from "../lib/ratings";
import { PosterCard, Strip } from "../components/art";
import { Button, Empty, Pick, Section, cx } from "../components/ui";

export interface Point { name: string; long?: string; n: number }
/** One measure, one hue. The tallest column is labelled; the rest answer to hover, focus and the table below. */
export function Columns({ data, unit, height = 170 }: { data: Point[]; unit: [string, string] | ((n: number) => string); height?: number }) {
  const [on, setOn] = useState<number | null>(null), top = Math.max(1, ...data.map((d) => d.n)), best = data.findIndex((d) => d.n === top), say = (d: Point) => typeof unit === "function" ? unit(d.n) : `${d.n} ${d.n === 1 ? unit[0] : unit[1]}`;
  return <figure className="m-0"><div className="relative flex border-b border-white/18" style={{ height }} onPointerLeave={() => setOn(null)}>{data.map((d, i) => <button type="button" key={d.name} aria-label={`${d.long ?? d.name}: ${say(d)}`} onPointerEnter={() => setOn(i)} onFocus={() => setOn(i)} onBlur={() => setOn(null)} className="relative flex min-w-0 flex-1 flex-col items-center justify-end outline-offset-[-2px]">
    {(on === i || (on === null && i === best && d.n > 0)) && <span className="num pointer-events-none mb-1.5 text-xs whitespace-nowrap text-ink">{on === i || typeof unit === "function" ? say(d) : d.n}</span>}<span className={cx("w-[62%] max-w-6 rounded-t-[4px] transition-[height,opacity] duration-300 ease-out", on !== null && on !== i && "opacity-45")} style={{ height: d.n ? `max(3px, ${(d.n / top) * 82}%)` : 0, background: "var(--series-1)" }} /></button>)}</div>
    <div className="flex pt-2">{data.map((d, i) => <span key={d.name} className={cx("num min-w-0 flex-1 truncate text-center text-xs", on === i ? "text-ink" : "text-faint")}>{d.name}</span>)}</div>
    <figcaption className="h-5 pt-1 text-center text-xs text-soft">{on !== null && data[on]!.long}</figcaption></figure>;
}
export function Rows({ data, total, say }: { data: Point[]; total: number; say?: (d: Point) => string }) {
  const top = Math.max(1, ...data.map((d) => d.n));
  return <ul className="space-y-2.5">{data.map((d) => <li key={d.name} title={say ? say(d) : `${Math.round((d.n / total) * 100)}% of what you've watched`} className="group grid grid-cols-[116px_1fr_36px] items-center gap-3 text-sm"><span className="truncate text-soft group-hover:text-ink">{d.name}</span><span className="h-3.5"><span className="block h-full rounded-r-[4px]" style={{ width: `${(d.n / top) * 100}%`, background: "var(--series-1)" }} /></span><span className="num text-right">{d.n}</span></li>)}</ul>;
}
/** Three kinds share one bar; each is named and counted beside its color, so color is never the only clue. */
function Split({ parts }: { parts: { name: string; n: number; c: string }[] }) {
  const all = parts.reduce((a, p) => a + p.n, 0) || 1;
  return <><div className="flex h-6 gap-0.5" role="img" aria-label={parts.map((p) => `${p.name} ${p.n}`).join(", ")}>{parts.filter((p) => p.n).map((p) => <span key={p.name} title={`${p.name}: ${p.n}`} className="first:rounded-l-[4px] last:rounded-r-[4px]" style={{ flex: `${p.n} 0 6px`, background: p.c }} />)}</div><ul className="mt-5 space-y-3">{parts.map((p) => <li key={p.name} className="flex items-center gap-3 text-sm"><span className="size-3 rounded-[3px]" style={{ background: p.c }} /><span className="flex-1 text-soft">{p.name}</span><span className="num">{p.n}</span><span className="num w-10 text-right text-faint">{Math.round((p.n / all) * 100)}%</span></li>)}</ul></>;
}
export const Panel = ({ title, note, action, children, className }: { title: string; note?: string; action?: ReactNode; children: ReactNode; className?: string }) => <section className={cx("min-w-0 border-t border-line pt-5", className)}><div className="mb-6 flex min-h-9 items-start gap-4"><div className="flex-1"><h2 className="text-base font-medium">{title}</h2>{note && <p className="mt-0.5 text-xs text-faint">{note}</p>}</div>{action}</div>{children}</section>;

export function Statistics() {
  const [year, setYear] = useState<number | null>(null), { data: s, isPending, error } = useStats(year);
  if (isPending) return <div className="grid gap-10 lg:grid-cols-3">{Array.from({ length: 6 }, (_, i) => <div key={i} className="skeleton h-64" />)}</div>;
  if (error || !s) return <Empty icon={ChartNoAxesColumn} title="Statistics couldn't be loaded" note={(error as Error)?.message ?? ""} />;
  if (!s.watched) return <Empty icon={ChartNoAxesColumn} title="Your statistics start with the first title" note="Everything here is counted from what you log: how you rate, which genres you return to, and when you watch."><Button tone="solid" icon={Plus} onClick={() => useRating.setState({ log: true, prefill: "" })}>Log watched</Button></Empty>;
  const big = (v: string, l: string, n?: string) => <div className="min-w-0"><dd className="num truncate text-[clamp(26px,2.1vw,38px)] leading-none font-semibold tracking-tight">{v}</dd><dt className="mt-2 text-sm text-soft">{l}</dt>{n && <dd className="mt-0.5 text-xs text-faint">{n}</dd>}</div>, mon = (i: number, style: "short" | "long") => new Date(2024, i, 1).toLocaleDateString(undefined, { month: style });
  return <div className="[--series-1:#8878f0]"><dl className="mb-12 grid grid-cols-2 gap-x-8 gap-y-9 lg:grid-cols-4">{big(String(s.watched), "titles watched")}{big(String(s.rated), "titles rated")}{big(s.average?.toFixed(1) ?? "–", "average rating", s.average ? words[Math.round(s.average)] : "Nothing rated yet")}{big(String(s.masterpieces), "masterpieces", "Rated 10 of 10")}{big(s.genre ?? "–", "favorite genre", "The one you watch most")}{big(s.decade ? `${s.decade}s` : "–", "most watched decade")}
      {big(s.film_minutes ? span(s.film_minutes * 60) : "–", "of films, estimated", `From their lengths and how often you watched them${s.films_without_length ? `. ${s.films_without_length} without a known length` : ""}`)}{big(s.tracked_seconds >= 60 ? span(s.tracked_seconds) : "–", "played in Afterlight", "Measured during playback")}</dl>
    <div className="grid gap-x-14 gap-y-12 lg:grid-cols-2 2xl:grid-cols-3">
      <Panel title="How you rate" note={`${s.rated} ${s.rated === 1 ? "rating" : "ratings"}, from 1 to 10`}><Columns unit={["title", "titles"]} data={s.spread.map((n, i) => ({ name: String(i + 1), long: words[i + 1], n }))} /></Panel>
      <Panel title="When you watch" note={s.undated ? `${s.undated} ${s.undated === 1 ? "watch has" : "watches have"} no date and ${s.undated === 1 ? "isn't" : "aren't"} shown` : "By date watched"} action={s.years.length > 0 && <Pick label="Year" className="min-w-24" value={String(s.year)} onChange={(y) => setYear(Number(y))} options={[...s.years].reverse().map((y) => ({ id: String(y.year), label: String(y.year) }))} />}>{s.year ? <Columns unit={["watch", "watches"]} data={s.months.map((n, i) => ({ name: mon(i, "short"), long: `${mon(i, "long")} ${s.year}`, n }))} /> : <p className="text-sm text-faint">Add dates to what you've watched to see this.</p>}</Panel>
      <Panel title="Movies, shows and anime"><Split parts={[{ name: "Movies", n: s.movies, c: "#8878f0" }, { name: "TV shows", n: s.tv, c: "#d07a2c" }, { name: "Anime", n: s.anime, c: "#1f9d8a" }]} /></Panel>
      <Panel title="Genres" note="A title can count toward more than one">{s.genres.length ? <Rows total={s.watched} data={s.genres.map((g) => ({ name: g.name, n: g.count }))} /> : <p className="text-sm text-faint">None of your titles list a genre.</p>}</Panel>
      <Panel title="Release decades"><Columns unit={["title", "titles"]} data={s.decades.map((d) => ({ name: `${d.decade}s`, n: d.count }))} /></Panel>
      {s.years.length > 0 && <Panel title="Year by year"><Columns unit={["watch", "watches"]} data={s.years.slice(-12).map((y) => ({ name: String(y.year), n: y.count }))} /></Panel>}</div>
    {s.best.length > 0 && <div className="mt-14"><Section title="Your highest rated"><Strip>{s.best.map((c) => <PosterCard key={c.key} card={c} />)}</Strip></Section></div>}</div>;
}
