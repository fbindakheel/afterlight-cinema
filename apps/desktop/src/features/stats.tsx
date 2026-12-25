import { useState, type ReactNode } from "react";
import { ChartNoAxesColumn, Plus } from "lucide-react";
import { span } from "../lib/format";
import { useRating, useStats, words, genreName } from "../lib/ratings";
import { PosterCard, Strip } from "../components/art";
import { Button, Empty, Pick, Section, cx } from "../components/ui";
import { locale, num, tn, tr } from "../lib/i18n";

export interface Point { name: string; long?: string; n: number }
/** One measure, one hue. The tallest column is labelled; the rest answer to hover, focus and the table below. */
export function Columns({ data, unit, height = 170 }: { data: Point[]; unit: (n: number) => string; height?: number }) {
  const [on, setOn] = useState<number | null>(null), top = Math.max(1, ...data.map((d) => d.n)), best = data.findIndex((d) => d.n === top), say = (d: Point) => unit(d.n);
  return <figure className="m-0"><div className="relative flex border-b border-white/18" style={{ height }} onPointerLeave={() => setOn(null)}>{data.map((d, i) => <button type="button" key={d.name} aria-label={`${d.long ?? d.name}: ${say(d)}`} onPointerEnter={() => setOn(i)} onFocus={() => setOn(i)} onBlur={() => setOn(null)} className="relative flex min-w-0 flex-1 flex-col items-center justify-end outline-offset-[-2px]">
    {(on === i || (on === null && i === best && d.n > 0)) && <span className="num pointer-events-none mb-1.5 text-xs whitespace-nowrap text-ink">{on === i || !/^[\d.,\s]+ /.test(say(d)) ? say(d) : num(d.n)}</span>}<span className={cx("w-[62%] max-w-6 rounded-t-[4px] transition-[height,opacity] duration-300 ease-out", on !== null && on !== i && "opacity-45")} style={{ height: d.n ? `max(3px, ${(d.n / top) * 82}%)` : 0, background: "var(--series-1)" }} /></button>)}</div>
    <div className="flex pt-2">{data.map((d, i) => <span key={d.name} className={cx("num min-w-0 flex-1 truncate text-center text-xs", on === i ? "text-ink" : "text-faint")}>{d.name}</span>)}</div>
    <figcaption className="h-5 pt-1 text-center text-xs text-soft">{on !== null && data[on]!.long}</figcaption></figure>;
}
export function Rows({ data, total, say }: { data: Point[]; total: number; say?: (d: Point) => string }) {
  const top = Math.max(1, ...data.map((d) => d.n));
  return <ul className="space-y-2.5">{data.map((d) => <li key={d.name} title={say ? say(d) : tr("{n}% of what you've watched", { n: Math.round((d.n / total) * 100) })} className="group grid grid-cols-[116px_1fr_36px] items-center gap-3 text-sm"><span className="truncate text-soft group-hover:text-ink">{d.name}</span><span className="h-3.5"><span className="block h-full rounded-e-[4px]" style={{ width: `${(d.n / top) * 100}%`, background: "var(--series-1)" }} /></span><span className="num text-end">{d.n}</span></li>)}</ul>;
}
/** Three kinds share one bar; each is named and counted beside its color, so color is never the only clue. */
function Split({ parts }: { parts: { name: string; n: number; c: string }[] }) {
  const all = parts.reduce((a, p) => a + p.n, 0) || 1;
  return <><div className="flex h-6 gap-0.5" role="img" aria-label={parts.map((p) => `${p.name} ${p.n}`).join(", ")}>{parts.filter((p) => p.n).map((p) => <span key={p.name} title={`${p.name}: ${p.n}`} className="first:rounded-s-[4px] last:rounded-e-[4px]" style={{ flex: `${p.n} 0 6px`, background: p.c }} />)}</div><ul className="mt-5 space-y-3">{parts.map((p) => <li key={p.name} className="flex items-center gap-3 text-sm"><span className="size-3 rounded-[3px]" style={{ background: p.c }} /><span className="flex-1 text-soft">{p.name}</span><span className="num">{p.n}</span><span className="num w-10 text-end text-faint">{Math.round((p.n / all) * 100)}%</span></li>)}</ul></>;
}
export const Panel = ({ title, note, action, children, className }: { title: string; note?: string; action?: ReactNode; children: ReactNode; className?: string }) => <section className={cx("min-w-0 border-t border-line pt-5", className)}><div className="mb-6 flex min-h-9 items-start gap-4"><div className="flex-1"><h2 className="text-base font-medium">{title}</h2>{note && <p className="mt-0.5 text-xs text-faint">{note}</p>}</div>{action}</div>{children}</section>;

export function Statistics() {
  const [year, setYear] = useState<number | null>(null), { data: s, isPending, error } = useStats(year);
  if (isPending) return <div className="grid gap-10 lg:grid-cols-3">{Array.from({ length: 6 }, (_, i) => <div key={i} className="skeleton h-64" />)}</div>;
  if (error || !s) return <Empty icon={ChartNoAxesColumn} title={tr("Statistics couldn't be loaded")} note={(error as Error)?.message ?? ""} />;
  if (!s.watched) return <Empty icon={ChartNoAxesColumn} title={tr("Your statistics start with the first title")} note={tr("Everything here is counted from what you log: how you rate, which genres you return to, and when you watch.")}><Button tone="solid" icon={Plus} onClick={() => useRating.setState({ log: true, prefill: "" })}>{tr("Log watched")}</Button></Empty>;
  const big = (v: string, l: string, n?: string) => <div className="min-w-0"><dd className="num truncate text-[clamp(26px,2.1vw,38px)] leading-none font-semibold tracking-tight">{v}</dd><dt className="mt-2 text-sm text-soft">{l}</dt>{n && <dd className="mt-0.5 text-xs text-faint">{n}</dd>}</div>, mon = (i: number, style: "short" | "long") => new Date(2024, i, 1).toLocaleDateString(locale(), { month: style });
  return <div className="[--series-1:#8878f0]"><dl className="mb-12 grid grid-cols-2 gap-x-8 gap-y-9 lg:grid-cols-4">{big(num(s.watched), tn(s.watched, "title watched", "titles watched"))}{big(num(s.rated), tn(s.rated, "title rated", "titles rated"))}{big(s.average === null ? "–" : num(s.average, 1), tr("average rating"), s.average ? words[Math.round(s.average)] : tr("Nothing rated yet"))}{big(num(s.masterpieces), tn(s.masterpieces, "masterpiece", "masterpieces"), tr("Rated 10 of 10"))}{big(s.genre ? genreName(s.genre) : "–", tr("favorite genre"), tr("The one you watch most"))}{big(s.decade ? tr("{decade}s", { decade: String(s.decade) }) : "–", tr("most watched decade"))}
      {big(s.film_minutes ? span(s.film_minutes * 60) : "–", tr("of films, estimated"), [tr("From their lengths and how often you watched them."), s.films_without_length > 0 && tr("Without a known length: {n}.", { n: s.films_without_length })].filter(Boolean).join(" "))}{big(s.tracked_seconds >= 60 ? span(s.tracked_seconds) : "–", tr("played in Afterlight"), tr("Measured during playback"))}</dl>
    <div className="grid gap-x-14 gap-y-12 lg:grid-cols-2 2xl:grid-cols-3">
      <Panel title={tr("How you rate")} note={tn(s.rated, "{n} rating, from 1 to 10", "{n} ratings, from 1 to 10")}><Columns unit={(n) => tn(n, "{n} title", "{n} titles")} data={s.spread.map((n, i) => ({ name: String(i + 1), long: words[i + 1], n }))} /></Panel>
      <Panel title={tr("When you watch")} note={s.undated ? tn(s.undated, "{n} watch has no date and isn't shown", "{n} watches have no date and aren't shown") : tr("By date watched")} action={s.years.length > 0 && <Pick label={tr("Year")} className="min-w-24" value={String(s.year)} onChange={(y) => setYear(Number(y))} options={[...s.years].reverse().map((y) => ({ id: String(y.year), label: String(y.year) }))} />}>{s.year ? <Columns unit={(n) => tn(n, "{n} watch", "{n} watches")} data={s.months.map((n, i) => ({ name: mon(i, "short"), long: `${mon(i, "long")} ${s.year}`, n }))} /> : <p className="text-sm text-faint">{tr("Add dates to what you've watched to see this.")}</p>}</Panel>
      <Panel title={tr("Movies, shows and anime")}><Split parts={[{ name: tr("Movies"), n: s.movies, c: "#8878f0" }, { name: tr("TV shows"), n: s.tv, c: "#d07a2c" }, { name: tr("Anime"), n: s.anime, c: "#1f9d8a" }]} /></Panel>
      <Panel title={tr("Genres")} note={tr("A title can count toward more than one")}>{s.genres.length ? <Rows total={s.watched} data={s.genres.map((g) => ({ name: genreName(g.name), n: g.count }))} /> : <p className="text-sm text-faint">{tr("None of your titles list a genre.")}</p>}</Panel>
      <Panel title={tr("Release decades")}><Columns unit={(n) => tn(n, "{n} title", "{n} titles")} data={s.decades.map((d) => ({ name: tr("{decade}s", { decade: String(d.decade) }), n: d.count }))} /></Panel>
      {s.years.length > 0 && <Panel title={tr("Year by year")}><Columns unit={(n) => tn(n, "{n} watch", "{n} watches")} data={s.years.slice(-12).map((y) => ({ name: String(y.year), n: y.count }))} /></Panel>}</div>
    {s.best.length > 0 && <div className="mt-14"><Section title={tr("Your highest rated")}><Strip>{s.best.map((c) => <PosterCard key={c.key} card={c} />)}</Strip></Section></div>}</div>;
}
