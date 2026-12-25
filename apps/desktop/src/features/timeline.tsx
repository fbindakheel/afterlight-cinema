import { useEffect, useRef, useState } from "react";
import { useTracks } from "../lib/state";
import { clock } from "../lib/format";
import type { Media } from "../lib/types";
import { tr } from "../lib/i18n";

export function Timeline({ dur, pos, cached, m, seek, ok }: { dur: number; pos: number; cached: number; m: Media | undefined; seek: (t: number) => void; ok: boolean }) {
  const [hov, setHov] = useState<number | null>(null), [drag, setDrag] = useState<number | null>(null), ref = useRef<HTMLDivElement>(null), { data } = useTracks();
  const at = (x: number) => { const r = ref.current!.getBoundingClientRect(); return Math.min(1, Math.max(0, (x - r.left) / r.width)) * dur; }, w = (t: number) => `${dur ? Math.min(100, (t / dur) * 100) : 0}%`, shown = drag ?? pos;
  return <div ref={ref} dir="ltr" role="slider" tabIndex={0} aria-label={tr("Position")} aria-valuemin={0} aria-valuemax={Math.round(dur)} aria-valuenow={Math.round(shown)} aria-valuetext={clock(shown)} className="group relative flex h-5 flex-1 items-center" onPointerMove={(e) => { setHov(at(e.clientX)); if (drag !== null) setDrag(at(e.clientX)); }} onPointerLeave={() => setHov(null)} onPointerDown={(e) => { if (!ok) return; e.currentTarget.setPointerCapture(e.pointerId); setDrag(at(e.clientX)); }} onPointerUp={() => { if (drag !== null) { seek(drag); setDrag(null); } }}>
    <div className="relative h-1 w-full rounded-full bg-white/20 transition-[height] duration-100 group-hover:h-1.5"><div className="absolute inset-y-0 left-0 rounded-full bg-white/30" style={{ width: w(Math.max(cached, pos)) }} /><div className="absolute inset-y-0 left-0 rounded-full bg-glow" style={{ width: w(shown) }} />{m?.intro && <div className="absolute inset-y-0 bg-live/70" style={{ left: w(m.intro[0]), width: w(m.intro[1] - m.intro[0]) }} />}{data?.chapters.map((c, i) => c.time > 0 && <div key={i} className="absolute inset-y-0 w-0.5 bg-black/70" style={{ left: w(c.time) }} />)}</div>
    <div className="absolute size-3.5 -translate-x-1/2 rounded-full bg-white opacity-0 transition-opacity duration-100 group-hover:opacity-100 group-focus-visible:opacity-100" style={{ left: w(shown) }} />{hov !== null && <div className="num pointer-events-none absolute bottom-6 -translate-x-1/2 rounded-sm bg-black/90 px-2 py-0.5 text-xs whitespace-nowrap" style={{ left: w(hov) }}>{clock(hov)}{(() => { const ch = data?.chapters.filter((x) => x.time <= hov).pop(); return ch?.title ? ` · ${ch.title}` : ""; })()}</div>}</div>;
}

/** The same number on every screen. The engine says how long is left by the room's clock; between its
    reports only elapsed time is counted, so a PC whose clock is wrong still shows the right thing. */
export function Countdown({ ms }: { ms: number | null }) {
  const [now, setNow] = useState(() => performance.now()), [end, setEnd] = useState<number | null>(null), on = ms !== null;
  useEffect(() => { const t = performance.now(); setNow(t); setEnd(ms === null ? null : t + ms); }, [ms]);
  useEffect(() => { if (!on) return; const t = setInterval(() => setNow(performance.now()), 50); return () => clearInterval(t); }, [on]);
  const left = end === null ? 0 : end - now; if (left <= 0) return null;
  return <div className="pointer-events-none absolute inset-0 grid place-items-center bg-black/50"><div className="text-center"><div role="timer" className="num text-6xl font-semibold">{Math.ceil(left / 1000)}</div><p className="mt-2 text-sm text-soft">{tr("Starting together")}</p></div></div>;
}
