import { Children, memo, startTransition, type ReactNode, useEffect, useRef, useState } from "react";
import { BadgeCheck, Bookmark, BookmarkCheck, Check, ChevronLeft, ChevronRight, Heart, Star } from "lucide-react";
import { pic, rate, openTitle, sourceName, toggleWanted, toggleWatched, useFrame, useMediaTitle } from "../lib/ratings";
import { useThumb } from "../lib/state";
import type { Card } from "../lib/types";
import { IconButton, cx, hue } from "./ui";
import { num, tr, useLang } from "../lib/i18n";

/**
 * A wide picture that is never stretched. It keeps its own shape against the right edge and melts into
 * the page; a soft, dim copy of itself fills whatever width is left, on any screen.
 */
/** The picture's colours as a soft wash. Blurred once at 32 pixels wide, then stretched, because blurring it at full size on every frame is slow without a graphics card. */
function Glow({ src }: { src: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => { let on = true; const i = new Image(); i.onload = () => { const c = on && ref.current?.getContext("2d"); if (!c) return; c.filter = "blur(2px) saturate(1.25)"; c.drawImage(i, -3, -2, 38, 22); }; i.src = src; return () => { on = false; }; }, [src]);
  return <canvas ref={ref} width={32} height={18} className="absolute inset-0 size-full opacity-35" />;
}
export function Backdrop({ src, srcSet, low, className, children }: { src?: string | null; srcSet?: string; low?: string | null; className?: string; children?: ReactNode }) {
  const [ok, setOk] = useState<string | null>(null), [bad, setBad] = useState<string | null>(null), show = src && bad !== src ? src : low;
  return <div className={cx("relative isolate overflow-hidden bg-ground", className)}>
    {show && <div aria-hidden className="absolute inset-0 -z-10">
      {low && <Glow src={low} />}
      <img key={show} src={show} srcSet={show === src ? srcSet : undefined} sizes="(min-width: 1600px) 70vw, 100vw" alt="" draggable={false} decoding="async" onLoad={() => setOk(show)} onError={() => setBad(show)} className={cx("backdrop transition-opacity duration-500", ok === show ? "opacity-100" : "opacity-0")} />
      <div className="absolute inset-0 bg-ground/45 min-[1200px]:hidden" /><div className="absolute inset-x-0 top-0 h-28 bg-linear-to-b from-black/80 to-transparent" /><div className="absolute inset-0 bg-[linear-gradient(var(--along),var(--ground)_0%,color-mix(in_srgb,var(--ground)_72%,transparent)_30%,transparent_66%),linear-gradient(0deg,var(--ground)_0%,color-mix(in_srgb,var(--ground)_55%,transparent)_22%,transparent_52%)]" /></div>}
    {children}</div>;
}
export const pic2 = (p: string | null | undefined) => pic(p, "w300");
export const wide = (p: string | null | undefined) => p?.startsWith("tmdb:") ? { src: pic(p, "w1280"), srcSet: `${pic(p, "w780")} 780w, ${pic(p, "w1280")} 1280w, ${pic(p, "original")} 3840w`, low: pic(p, "w300") } : { src: p ?? undefined, low: p ?? undefined };
/** For something shared in a room: catalog artwork when the title is known, otherwise a sharp still from the film. */
export function MediaBackdrop({ media, className, children }: { media: string | null | undefined; className?: string; children?: ReactNode }) {
  const { data: t, isFetched } = useMediaTitle(media), { data: thumb } = useThumb(media), art = t?.card?.backdrop, { data: frame } = useFrame(media, isFetched && !art);
  return <Backdrop {...(art ? { ...wide(art), low: thumb ?? pic(art, "w300") } : { src: frame, low: thumb })} className={className}>{children}</Backdrop>;
}

export function Poster({ card, size = "w342", className }: { card: Pick<Card, "poster" | "title" | "year">; size?: string; className?: string }) {
  const src = pic(card.poster, size), [bad, setBad] = useState(false), [ok, setOk] = useState(false);
  useEffect(() => { setBad(false); }, [src]);
  return <span className={cx("relative block aspect-[2/3] shrink-0 overflow-hidden bg-lift", className)}>
    {src && !bad ? <img src={src} alt="" loading="lazy" decoding="async" draggable={false} onLoad={() => setOk(true)} onError={() => setBad(true)} className={cx("absolute inset-0 size-full object-cover transition-opacity duration-300", ok ? "opacity-100" : "opacity-0")} />
      : <span dir="auto" className="absolute inset-0 flex flex-col justify-end p-[9%] text-start leading-tight font-medium text-soft" style={{ background: `linear-gradient(165deg, oklch(0.27 0.05 ${hue(card.title)}), var(--raised) 78%)` }}><span className="line-clamp-4 text-[clamp(10px,1em,15px)]">{card.title}</span></span>}
  </span>;
}
/** Yours is always this filled plate. Friends show with a face, and outside scores with an outlined star and a name. */
export function MyScore({ n, className }: { n: number; className?: string }) { return <span aria-label={tr("Your rating: {n} of 10", { n })} className={cx("num inline-grid h-6 min-w-6 place-items-center rounded-sm bg-glow px-1.5 text-sm leading-none font-bold text-glow-ink", className)}>{n}</span>; }
/** Where there is no room for the name, it wraps out of sight; the tooltip still says it. */
export function SourceScore({ card, className }: { card: Card; className?: string }) { return card.score == null ? null : <span title={tr("{site} community score, out of 10", { site: sourceName(card.key) })} className={cx("num inline-flex items-center gap-1 whitespace-nowrap", className)}><Star size={12} aria-hidden />{num(card.score, 1)}<span className="text-faint">{sourceName(card.key)}</span></span>; }

export const PosterCard = memo(function PosterCard({ card, sub, score = "source", className }: { card: Card; sub?: ReactNode; score?: "source" | "none"; className?: string }) {
  const m = card.mine, [hot, setHot] = useState(false), wake = () => setHot(true);
  // The buttons exist only once the card is pointed at or focused: a page can hold hundreds of cards.
  return <div className={cx("group/p relative min-w-0", className)} onPointerEnter={wake} onFocus={wake}>
    <button onClick={() => openTitle(card)} className="block w-full rounded-md text-start" aria-label={[card.title, card.year, m?.rating ? tr("you rated it {n}", { n: m.rating }) : m?.watched ? tr("watched") : ""].filter(Boolean).join(", ")}>
      <span className="relative block overflow-hidden rounded-md ring-1 ring-white/8 transition-[transform,box-shadow] duration-200 ease-out group-hover/p:-translate-y-1 group-hover/p:shadow-[0_14px_30px_-12px_#000] group-hover/p:ring-white/20"><Poster card={card} className="w-full" /><span className={cx("absolute inset-x-0 bottom-0 h-1/2 bg-linear-to-t from-black/85 to-transparent transition-opacity duration-150", "opacity-0 group-focus-within/p:opacity-100 group-hover/p:opacity-100")} />{m?.rating === 10 && <span className="absolute inset-x-0 bottom-0 h-0.5 bg-linear-to-r from-transparent via-glow to-transparent" />}</span>
      <span dir="auto" className="mt-2.5 line-clamp-1 text-sm font-medium">{card.title}</span>
      <span className="mt-0.5 flex h-5 items-center gap-2 text-xs text-soft">{sub ?? <><span className="num">{card.year ?? tr("Year unknown")}</span>{card.kind === "anime" && <span className="text-faint">{tr("Anime")}</span>}{score === "source" && <SourceScore card={card} className="h-5 min-w-0 flex-wrap content-start gap-y-0 overflow-hidden leading-5 [&>svg]:h-5" />}</>}</span></button>
    <span className="pointer-events-none absolute top-2 end-2 flex flex-col items-end gap-1.5">{m?.rating ? <MyScore n={m.rating} className="shadow-lg" /> : m?.watched ? <span title={tr("Watched")} className="grid size-6 place-items-center rounded-sm bg-black/75 text-good"><Check size={15} strokeWidth={2.6} /></span> : m?.wanted ? <span title={tr("On your watchlist")} className="grid size-6 place-items-center rounded-sm bg-black/75 text-glow"><BookmarkCheck size={14} /></span> : null}</span>
    {hot && <span className="pointer-events-none absolute inset-x-0 top-0 aspect-[2/3]"><span className="pointer-events-none absolute inset-x-1.5 bottom-2.5 flex justify-center gap-0.5 opacity-0 transition-[opacity,transform] duration-150 group-focus-within/p:pointer-events-auto group-focus-within/p:opacity-100 group-hover/p:pointer-events-auto group-hover/p:-translate-y-1 group-hover/p:opacity-100">
      <IconButton icon={Star} size={17} className="size-8 text-ink" label={m?.rating ? tr("Change your rating") : tr("Rate")} onClick={() => rate(card)} /><IconButton icon={m?.watched ? BadgeCheck : Check} size={17} active={m?.watched} className="size-8 text-ink" label={m?.watched ? tr("Watched") : tr("Mark as watched")} onClick={() => toggleWatched(card)} />{!m?.watched && <IconButton icon={m?.wanted ? BookmarkCheck : Bookmark} size={17} active={m?.wanted} className="size-8 text-ink" label={m?.wanted ? tr("Remove from your watchlist") : tr("Add to your watchlist")} onClick={() => toggleWanted(card)} />}</span></span>}
    {m?.favorite && <Heart size={15} aria-label={tr("Favorite")} className="pointer-events-none absolute top-2.5 start-2.5 text-glow drop-shadow-[0_1px_3px_#000]" fill="currentColor" />}</div>;
});
export const posters = "grid grid-cols-[repeat(auto-fill,minmax(clamp(132px,9vw,210px),1fr))] gap-x-4 gap-y-6";
export const PosterSkeleton = () => <div><div className="skeleton aspect-[2/3]" /><div className="skeleton mt-2.5 h-3.5 w-4/5" /><div className="skeleton mt-2 h-3 w-2/5" /></div>;

/** True once the element has come near the screen, and from then on. */
export function useNear<T extends Element>(margin = "500px") {
  const ref = useRef<T>(null), [near, setNear] = useState(false);
  useEffect(() => { const e = ref.current; if (!e || near) return; if (!("IntersectionObserver" in window)) { setNear(true); return; } const o = new IntersectionObserver((x) => x.some((i) => i.isIntersecting) && setNear(true), { rootMargin: margin }); o.observe(e); return () => o.disconnect(); }, [near, margin]);
  return [ref, near] as const;
}
/** Loads the next page when the end of a list comes into view. */
export function More({ on, load }: { on: boolean; load: () => void }) {
  const ref = useRef<HTMLDivElement>(null), run = useRef(load); useEffect(() => { run.current = load; });
  useEffect(() => { const e = ref.current; if (!e || !on || !("IntersectionObserver" in window)) return; const o = new IntersectionObserver((x) => x.some((i) => i.isIntersecting) && run.current(), { rootMargin: "700px" }); o.observe(e); return () => o.disconnect(); }, [on]);
  return on ? <div ref={ref} className="h-px" /> : null;
}
/** One row of posters, scrolled sideways by wheel, keyboard focus or its arrows. */
export function Strip({ children, onEnd }: { children: ReactNode; onEnd?: () => void }) {
  const ref = useRef<HTMLDivElement>(null), [at, setAt] = useState({ l: false, r: false }), all = Children.toArray(children), [full, setFull] = useState(all.length <= 12);
  // What fits on the screen first; the rest of the row a moment later, without holding anything up.
  useEffect(() => { if (full) return; const t = setTimeout(() => startTransition(() => setFull(true)), 250); return () => clearTimeout(t); }, [full]);
  const look = () => { const e = ref.current; if (!e) return; const x = Math.abs(e.scrollLeft), r = x + e.clientWidth < e.scrollWidth - 8; setAt((o) => o.l === x > 8 && o.r === r ? o : { l: x > 8, r }); if (x + e.clientWidth * 2 > e.scrollWidth) onEnd?.(); };
  useEffect(look); // eslint-disable-line
  const move = (d: number) => ref.current?.scrollBy({ left: (useLang.getState().rtl ? -d : d) * ref.current.clientWidth * 0.85, behavior: "smooth" });
  const arrow = (d: number, on: boolean) => <button aria-hidden={!on} tabIndex={-1} onClick={() => move(d)} className={cx("absolute top-0 bottom-14 z-10 grid w-11 place-items-center from-ground to-transparent text-ink transition-opacity duration-150", d < 0 ? "-start-1 bg-linear-to-r rtl:bg-linear-to-l" : "-end-1 bg-linear-to-l rtl:bg-linear-to-r", on ? "opacity-0 group-hover/s:opacity-100" : "pointer-events-none opacity-0")}>{d < 0 ? <ChevronLeft size={26} /> : <ChevronRight size={26} />}</button>;
  return <div className="group/s relative">{arrow(-1, at.l)}<div ref={ref} onScroll={look} className="strip -my-2 flex gap-4 overflow-x-auto py-2">{full ? all : all.slice(0, 12)}</div>{arrow(1, at.r)}</div>;
}
