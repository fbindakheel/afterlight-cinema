import { useQuery } from "@tanstack/react-query";
import { Check, Download, FileVideo, HardDrive, ListVideo, Play, Wifi, X, type LucideIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { api, pickFiles, rpc } from "../lib/bridge";
import { act, play, useApp, useLocal, useMe, type WatchState } from "../lib/state";
import { bytes, can, fullTitle, span, speedText } from "../lib/format";
import { MediaBackdrop } from "../components/art";
import { Avatar, Bar, Button, IconButton, PopClose, Popover, cx } from "../components/ui";
import type { Ask, How, Media, Member, Net, Room } from "../lib/types";
import { num, said, tn, tr, tx } from "../lib/i18n";

export const mbps = (bytesPerSecond: number) => { const x = bytesPerSecond * 8 / 1e6; return tr("{n} Mbps", { n: num(x, x >= 10 ? 0 : 1) }); };
export const howName: Record<How, string> = { stream: tr("Streaming"), progressive: tr("Downloading while watching"), download: tr("Downloaded copy"), local: tr("Own copy") };
/** One word on how someone is getting on, and the color that goes with it. */
export function standing(m: Member, playing = false): [string, string] {
  if (m.lost && !m.in_room) return Date.now() - m.lost < 45_000 ? [tr("Reconnecting"), "bg-live"] : [tr("Disconnected"), "bg-[#5b5969]"];
  if (!m.user.online) return [tr("Offline"), "bg-[#5b5969]"]; if (!m.in_room) return [tr("Not in the room"), "bg-[#5b5969]"];
  switch (m.watch?.stage) {
    case "choosing": return [tr("Choosing how to watch"), "bg-soft"];
    case "asking": return [tr("Waiting for the host to allow a download"), "bg-live"];
    case "waiting": return [tr("In line to download"), "bg-live"];
    case "connecting": return [tr("Connecting"), "bg-live"];
    case "verifying": return [tr("Checking the file"), "bg-live"];
    case "failed": return [tr("Can't play this"), "bg-bad"];
  }
  return m.ready === "ready" ? [playing ? tr("Watching") : tr("Ready"), "bg-good"] : m.ready === "buffering" ? [tr("Buffering"), "bg-live"] : m.ready === "downloading" ? [tr("Downloading {n}%", { n: Math.round(m.progress * 100) }), "bg-live"] : m.ready === "missing" ? [tr("Can't play this"), "bg-bad"] : [tr("In the room"), "bg-soft"];
}
const pathName: Record<string, string> = { local: tr("This is the host's PC"), lan: tr("Home network"), "tailscale-direct": tr("Tailscale, direct"), "tailscale-relay": tr("Tailscale, relayed"), tailscale: "Tailscale", virtual: tr("Private network"), public: tr("Internet, direct"), loopback: tr("This PC") };
export const netText = (n: Net | null | undefined) => !n?.kind ? "" : [pathName[n.kind] ?? n.kind, n.kind !== "local" && n.rtt != null && tr("{n} ms", { n: Math.round(n.rtt) }), n.speed != null && mbps(n.speed)].filter(Boolean).join(" · ");

interface Way { ok: boolean; why: string | null }
interface Options { ways: Record<How, Way>; rate: number; speed: number | null; measuring: boolean; eta: number | null; have: number; free: number | null; approval: string; found: { path: string; name: string; size: number; exact: boolean }[]; best: How | null; level: string; advice: string; current: How | null; online: boolean }
const cards: { how: How; icon: LucideIcon; name: string; what: string }[] = [
  { how: "stream", icon: Wifi, name: tr("Stream now"), what: tr("Start watching immediately by streaming directly from the host.") },
  { how: "download", icon: Download, name: tr("Download and watch"), what: tr("Download the original movie to your PC before watching. Enjoy full quality without buffering.") },
  { how: "progressive", icon: ListVideo, name: tr("Download while watching"), what: tr("Start watching while the movie continues downloading in the background.") },
  { how: "local", icon: FileVideo, name: tr("Use existing local file"), what: tr("Already have this movie? Select your local copy and watch together without transferring the movie.") },
];
const checking: Record<string, string> = { comparing: tr("Comparing it with the host's file"), waiting: tr("Waiting for the host's PC to describe its film"), listening: tr("Comparing the sound from start to end") };

export function Choose({ m, room, onClose }: { m: Media; room: Room; onClose?: () => void }) {
  const w = useApp((s) => s.watch), [keep, setKeep] = useState(false), [busy, setBusy] = useState(false);
  const { data: o, error } = useQuery({ queryKey: ["ways", m.id], queryFn: () => rpc<Options>("watch.options"), staleTime: 4000, refetchInterval: (q) => q.state.data?.measuring ? 1500 : 10_000 });
  const pick = async (how: How) => { setBusy(true); if (await act(() => rpc("watch.how", { how, remember: keep && how !== "local" })) !== undefined) onClose?.(); setBusy(false); };
  const own = async (path?: string) => { const p = path ?? (await pickFiles({}))[0]; if (p) await act(() => rpc("watch.local", { path: p })); };
  const check = w.check?.name ? w.check : null, linked = check?.stage === "same";
  useEffect(() => { if (onClose && linked && w.how === "local") onClose(); }, [linked, w.how]); // eslint-disable-line
  const facts = (how: How): string[] => {
    if (!o) return []; const left = m.size - o.have, ask = o.approval === "needed" ? tr("the host has to allow it") : o.approval === "asked" ? tr("waiting for the host") : "";
    if (how === "stream") return [tr("needs about {speed}", { speed: mbps(o.rate) }), tr("nothing is kept")];
    if (how === "local") return [tr("nothing is sent")];
    return [bytes(m.size), o.eta != null && left > 0 ? o.eta < 60 ? tr("under a minute") : tr("about {time}", { time: span(o.eta) }) : left <= 0 ? tr("already here") : "", ask].filter(Boolean);
  };
  const others = room.members.filter((x) => x.in_room);
  return <div className="absolute inset-0 z-10 overflow-y-auto bg-black"><div className="pointer-events-none fixed inset-0"><MediaBackdrop media={m.id} className="size-full"><div className="absolute inset-0 bg-black/55" /></MediaBackdrop></div>
    <section aria-labelledby="ways" className="relative mx-auto flex min-h-full w-full max-w-[1080px] flex-col justify-center px-10 pt-20 pb-8">
      <div className="flex items-start gap-4"><div className="min-w-0 flex-1"><h2 id="ways" className="text-3xl font-semibold tracking-tight">{tr("Choose how to watch")}</h2><p dir="auto" className="mt-1.5 truncate text-soft">{fullTitle(m)}</p></div>{onClose && <IconButton icon={X} label={tr("Keep watching as now")} size={20} onClick={onClose} />}</div>
      <p className="mt-4 mb-5 min-h-10 max-w-[70ch] text-sm" aria-live="polite">{error ? <span className="text-bad">{(error as Error).message}</span> : w.note && w.stage === "choosing" ? <span className="text-live">{said(w.note)}</span> : !o ? <span className="text-soft">{tr("Looking at your connection")}</span> : o.best === "local" ? said(o.advice) : o.measuring ? <span className="text-soft">{tr("Measuring your connection to this film. You can choose already.")}</span> : o.speed ? <><span className="text-soft">{tx("Your connection to this film: <b>{speed}</b>. The film needs about <b>{need}</b>.", { speed: mbps(o.speed), need: mbps(o.rate) })} {said(o.advice)}</span></> : o.online ? <span className="text-soft">{tr("Your connection couldn't be measured this time.")}</span> : <span className="text-live">{tr("Nobody who has this film is online right now.")}</span>}</p>
      <ul className="grid gap-3 md:grid-cols-2">{cards.map(({ how, icon: I, name, what }) => { const way = o?.ways[how], off = !!way && !way.ok, best = o?.best === how, now = o?.current === how && !!onClose;
        return <li key={how} className={cx("relative flex flex-col rounded-lg bg-raised/90 p-5 ring-1 transition-colors duration-100", best ? "ring-glow/70" : "ring-line", off ? "text-faint" : "focus-within:bg-lift hover:bg-lift")}>
          <div className="flex items-center gap-3"><I size={20} aria-hidden className={off ? "" : best ? "text-glow" : "text-soft"} /><h3 className="flex-1 text-base font-medium">{name}</h3>{now ? <span className="flex items-center gap-1 text-xs text-good"><Check size={14} />{tr("Now")}</span> : best && <span className="text-xs text-glow">{tr("Suggested")}</span>}</div>
          <p className={cx("mt-2 text-sm", !off && "text-soft")}>{what}</p>
          <div className="mt-3 min-h-5 text-xs text-faint">{off ? <span className="text-live/90">{way.why && said(way.why)}</span> : <span className="num">{facts(how).join(" · ")}</span>}</div>
          {how === "local" && !off ? <div className="relative z-10 mt-3">{check?.busy ? <div><div dir="auto" className="truncate text-sm">{check.name}</div><Bar value={check.progress ?? 0} className="mt-2" /><div className="mt-1.5 text-xs text-soft">{checking[check.stage] ?? tr("Checking")}</div></div> : <>{check && check.stage !== "same" && <p className="mb-3 text-sm text-live" role="status"><span dir="auto">{check.name}</span>: {check.note && said(check.note)}</p>}
            {o?.found.map((f) => <button key={f.path} title={f.path} onClick={() => void own(f.path)} className="mb-1.5 flex w-full items-center gap-2 rounded-md bg-white/6 px-3 py-2 text-start text-sm hover:bg-white/12"><HardDrive size={15} className="text-soft" /><span dir="auto" className="min-w-0 flex-1 truncate">{f.name}</span><span className="num text-xs text-faint">{f.exact ? tr("same size") : bytes(f.size)}</span></button>)}
            <Button size="sm" onClick={() => void own()}>{o?.found.length ? tr("Choose another file") : tr("Choose a file")}</Button></>}</div>
          : how !== "local" && <button disabled={off || busy} aria-label={name} onClick={() => void pick(how)} className="absolute inset-0 rounded-lg" />}</li>; })}</ul>
      <div className="mt-5 flex flex-wrap items-center gap-x-6 gap-y-3 text-sm text-soft"><label className="flex items-center gap-2"><input type="checkbox" className="accent-[var(--glow)]" checked={keep} onChange={(e) => setKeep(e.target.checked)} />{tr("Always do this without asking")}</label><span className="flex-1" />{others.length > 1 && <span className="flex items-center gap-2"><span className="flex -space-x-2">{others.slice(0, 6).map((x) => <Avatar key={x.user.id} user={x.user} size={24} />)}</span>{tr("{n} of {all} ready", { n: others.filter((x) => x.ready === "ready").length, all: others.length })}</span>}</div>
    </section></div>;
}

export const useAsks = (room: Room) => { const up = useApp((s) => s.up); return useQuery({ queryKey: ["asks", room.id], queryFn: () => api<Ask[]>("dl.asks", { room: room.id }), enabled: up, refetchInterval: (q) => q.state.data?.some((a) => a.active) ? 3000 : false }); };
const grant = (a: Ask, state: string) => act(() => api("dl.grant", { media: a.media, user: a.user, state }));
/** Downloads people asked for, for whoever may decide. */
export function Asks({ room, media, all }: { room: Room; media: Media[]; all?: boolean }) {
  const { data } = useAsks(room), me = useMe(), l = (data ?? []).filter((a) => a.user !== me && (a.state === "asked" || (all && (a.active || a.state === "paused"))));
  if (!l.length) return null;
  return <div className="space-y-2">{l.map((a) => { const u = room.members.find((x) => x.user.id === a.user)?.user, m = media.find((x) => x.id === a.media); if (!u || !m) return null; const asked = a.state === "asked";
    return <div key={a.user + a.media} role={asked ? "alert" : undefined} className="rounded-lg bg-lift p-4 shadow-2xl ring-1 ring-line"><div className="flex items-start gap-3"><Avatar user={u} size={30} /><div className="min-w-0 flex-1 text-sm"><p>{asked ? tx("<b>{name}</b> wants to keep a copy of {title}", { name: <bdi>{u.display_name}</bdi>, title: <bdi>{fullTitle(m)}</bdi> }) : a.state === "paused" ? tx("<b>{name}</b> was paused while downloading {title}", { name: <bdi>{u.display_name}</bdi>, title: <bdi>{fullTitle(m)}</bdi> }) : tx("<b>{name}</b> is downloading {title}", { name: <bdi>{u.display_name}</bdi>, title: <bdi>{fullTitle(m)}</bdi> })} <span className="num text-faint">({bytes(m.size)})</span></p>{!asked && <div className="mt-2 flex items-center gap-3"><Bar value={a.done} className="flex-1" /><span className="num text-xs text-soft">{Math.round(a.done * 100)}%{a.speed > 0 && ` · ${speedText(a.speed)}`}</span></div>}{asked && <p className="mt-1 text-xs text-faint">{tr("Once a download is complete it can't be taken back.")}</p>}</div></div>
      <div className="mt-3 flex justify-end gap-2">{asked ? <><Button size="sm" tone="plain" onClick={() => void grant(a, "denied")}>{tr("Not now")}</Button><Button size="sm" tone="solid" onClick={() => void grant(a, "granted")}>{tr("Allow")}</Button></> : a.state === "paused" ? <Button size="sm" onClick={() => void grant(a, "granted")}>{tr("Resume")}</Button> : <><Button size="sm" tone="plain" onClick={() => void grant(a, "denied")}>{tr("Stop it")}</Button><Button size="sm" onClick={() => void grant(a, "paused")}>{tr("Pause")}</Button></>}</div></div>; })}</div>;
}

/** What the host's connection has to carry, against the fastest it was really seen to deliver to a friend. */
export function demand(room: Room, m: Media): { need: number; best: number; streams: number } | null {
  const far = room.members.filter((x) => x.in_room && x.net && !["local", "lan", "loopback", ""].includes(x.net.kind)), on = far.filter((x) => x.watch.how === "stream" || x.watch.how === "progressive");
  const best = Math.max(0, ...far.map((x) => x.net!.speed ?? 0)), rate = m.size / Math.max(1, m.info.duration);
  return on.length && best ? { need: on.length * rate, best, streams: on.length } : null;
}
export function Lobby({ room, m, media }: { room: Room; m: Media; media: Media[] }) {
  const here = room.members.filter((x) => x.in_room || (x.lost && Date.now() - x.lost < 45_000)), wait = here.filter((x) => x.ready !== "ready").length, boss = can(room.my_role, room.perms.play), d = demand(room, m), w = useApp((s) => s.watch);
  const [, tick] = useState(0); useEffect(() => { const t = setInterval(() => tick((x) => x + 1), 5000); return () => clearInterval(t); }, []);
  return <div className="absolute inset-0 z-10 overflow-y-auto bg-black"><div className="pointer-events-none fixed inset-0"><MediaBackdrop media={m.id} className="size-full"><div className="absolute inset-0 bg-black/25" /></MediaBackdrop></div>
    <section aria-label={tr("Getting ready")} className="relative mx-auto grid min-h-full w-full max-w-[1080px] content-center gap-10 px-10 pt-24 pb-10 lg:grid-cols-[1fr_minmax(0,460px)]">
      <div className="self-center"><h2 dir="auto" className="text-4xl leading-[1.1] font-semibold tracking-tight text-balance">{fullTitle(m)}</h2><p className="mt-3 text-soft" aria-live="polite">{wait ? tr("Starts when everyone is ready. Waiting for {names}.", { names: wait }) : tr("Everyone is ready.")}</p>
        {boss ? <><Button tone="solid" size="lg" icon={Play} className="mt-6" onClick={() => void play("play")}>{tr("Start now")}</Button>{wait > 0 && <p className="mt-2.5 max-w-[44ch] text-xs text-faint">{tr("Whoever isn't ready joins at the right moment as soon as they are.")}</p>}</> : <p className="mt-6 text-sm text-faint">{tr("The host can start earlier.")}</p>}
        {d && d.need > d.best * 0.9 && boss && <p className="mt-6 max-w-[48ch] text-sm text-live">{tn(d.streams, "{n} friend is streaming, which needs about {need} from the host's PC. The fastest it has sent to a friend lately is {best}. If someone downloads first, it will run more smoothly.", "{n} friends are streaming, which needs about {need} from the host's PC. The fastest it has sent to a friend lately is {best}. If someone downloads first, it will run more smoothly.", { need: mbps(d.need), best: mbps(d.best) })}</p>}</div>
      <div className="self-center"><ul className="space-y-4 rounded-lg bg-raised/92 p-5 ring-1 ring-line">{here.map((x) => { const [t, tone] = standing(x), dl = x.ready === "downloading"; return <li key={x.user.id} className="flex items-start gap-3"><Avatar user={x.user} size={34} /><div className="min-w-0 flex-1"><div className="flex items-center gap-2 text-sm"><span dir="auto" className="truncate font-medium">{x.user.display_name}</span><span className="flex-1" /><span className="flex items-center gap-1.5 text-soft"><span className={cx("size-1.5 rounded-full", tone)} />{t}</span></div>
        {dl && <Bar value={x.progress} className="mt-2" />}<div className="num mt-1 truncate text-xs text-faint">{[x.watch.how && howName[x.watch.how], x.watch.quality && heightName(x.watch.quality), dl && x.watch.speed > 0 && speedText(x.watch.speed), dl && x.watch.eta != null && tr("{eta} left", { eta: span(x.watch.eta) }), netText(x.net)].filter(Boolean).join(" · ")}</div></div></li>; })}</ul>
        <div className="mt-3"><Asks room={room} media={media} all /></div>{w.stage !== "ready" && w.note && <p className="mt-4 text-sm text-live">{said(w.note)}</p>}</div></section></div>;
}

export interface Rung { height: number; kbps: number }
interface Qualities { rungs: Rung[]; gpu: boolean; original: Rung; want: string; now: number | null; speed?: number; whole: boolean }
export const heightName = (h: number) => (h >= 2000 ? "4K" : `${h}p`);
const kb = (kbps: number) => mbps(kbps * 125);
/** Which size of the picture is streamed to this person. Only theirs: everyone else keeps their own. */
export function Quality() {
  const w = useApp((s) => s.watch), { data: q, refetch } = useQuery({ queryKey: ["qualities", w.media], queryFn: () => rpc<Qualities>("watch.qualities"), refetchInterval: 4000 });
  if (w.how !== "stream") return null;
  const set = async (id: string) => { if (await act(() => rpc("watch.quality", { quality: id }), w.quality && id !== "original" ? tr("The picture changes within half a minute, without a break.") : undefined) !== undefined) void refetch(); };
  const near = q && q.want !== "auto" && q.want !== "original" ? (q.rungs.find((r) => r.height <= Number(q.want)) ?? q.rungs.at(-1))?.height : null;
  const rows = q ? [{ id: "auto", name: tr("Automatic"), note: q.want === "auto" ? (w.quality ? tr("{quality} now", { quality: heightName(w.quality) }) : tr("original now")) : tr("follows your connection"), on: q.want === "auto" }, { id: "original", name: tr("Original, {size}", { size: heightName(q.original.height) }), note: kb(q.original.kbps), on: q.want === "original" }, ...q.rungs.map((r) => ({ id: String(r.height), name: heightName(r.height), note: kb(r.kbps), on: near === r.height }))] : [];
  return <fieldset className="mt-4 border-t border-line pt-3"><legend className="sr-only">{tr("Picture quality")}</legend><div className="mb-1.5 text-xs text-faint">{tr("Picture quality, only for you")}</div>
    {!q ? <div className="skeleton h-16" /> : q.whole ? <p className="text-sm text-soft">{tr("The whole film is already on your PC, so nothing more needs to be sent.")}</p> : !q.rungs.length ? <p className="text-sm text-soft">{tr("Only the original is offered for this film.")}</p>
      : rows.map((r) => <button key={r.id} role="radio" aria-checked={r.on} onClick={() => void set(r.id)} className={cx("flex h-8 w-full items-center gap-2 rounded-sm px-2 text-start text-sm hover:bg-white/10", !r.on && "text-soft")}><span className="grid w-4 place-items-center">{r.on && <Check size={15} className="text-glow" />}</span><span className="flex-1">{r.name}</span><span className="num text-xs text-faint">{r.note}</span></button>)}</fieldset>;
}
const stateLine = (w: WatchState) => { const pct = w.size ? Math.round(((w.done ?? 0) / w.size) * 100) : 0; return w.how === "local" ? w.shift ? w.shift > 0 ? tr("Your copy starts {n} s later than the host's. That's evened out.", { n: num(Math.abs(w.shift), 1) }) : tr("Your copy starts {n} s earlier than the host's. That's evened out.", { n: num(Math.abs(w.shift), 1) }) : tr("Your copy is the same film. Nothing is being sent.") : w.how === "download" ? tr("Playing from your PC.") : w.kind === "download" ? pct >= 100 ? tr("The whole film is on your PC.") : tr("{n}% is on your PC.", { n: pct }) + (w.speed ? ` ${speedText(w.speed)}` : "") : w.how === "progressive" && w.asked ? tr("Streaming until the host allows the download.") : w.quality ? tr("A smaller version, made for you by the host's PC. {size} now.", { size: heightName(w.quality) }) : tr("Straight from the host. Nothing is kept."); };
/** What this person's own PC is doing, and a way to change it without leaving the room. */
export function HowButton({ onChange, onOpenChange }: { onChange: () => void; onOpenChange: (o: boolean) => void }) {
  const w = useApp((s) => s.watch), I = w.how === "local" ? FileVideo : w.how === "stream" ? Wifi : w.how === "progressive" ? ListVideo : HardDrive; if (!w.how) return null;
  return <Popover onOpenChange={onOpenChange} trigger={<button aria-label={tr("How I'm watching")} className="grid size-9 place-items-center rounded-md text-soft hover:bg-white/10 hover:text-ink"><I size={19} /></button>}><div className="text-sm font-medium">{howName[w.how]}</div><p className="mt-1 text-sm text-soft">{stateLine(w)}</p>{w.note && <p className="mt-2 text-sm text-live">{said(w.note)}</p>}<Quality /><PopClose asChild><Button className="mt-4 w-full" onClick={onChange}>{tr("Change how I watch")}</Button></PopClose></Popover>;
}
/** Offered once when a stream keeps stopping. Never acts by itself. */
export function Struggling({ onChange }: { onChange: () => void }) {
  const w = useApp((s) => s.watch), [seen, setSeen] = useState(""); if (!w.struggling || w.how !== "stream" || seen === w.media) return null;
  return <div role="status" className="pop absolute bottom-36 start-8 z-10 max-w-sm rounded-lg bg-lift p-4 shadow-2xl ring-1 ring-line"><p className="text-sm">{tr("The connection isn't keeping up with this film. Downloading before watching would avoid the stops.")}</p><div className="mt-3 flex gap-2"><Button size="sm" tone="solid" onClick={() => { setSeen(w.media ?? ""); onChange(); }}>{tr("See my options")}</Button><Button size="sm" tone="plain" onClick={() => setSeen(w.media ?? "")}>{tr("Keep streaming")}</Button></div></div>;
}
export const useKept = (hash: string) => { const f = useLocal().data?.get(hash); return !!f && f.origin !== "cache"; };
