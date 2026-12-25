import { Maximize2, Pause, Pin, PinOff, Play, Volume2, VolumeX, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { dragWindow, onEvent, pipClose, pipShape, pipTop, rpc, setFullscreen } from "../lib/bridge";
import { channel, type Word } from "../lib/pip";
import { act, defaults, play, playerSet, useApp, useConn, useMedia, useRoom, type Pip, type Prefs } from "../lib/state";
import { can, episode } from "../lib/format";
import { skipAt } from "../lib/skip";
import { IconButton, Slider, cx } from "../components/ui";
import type { Media, Room } from "../lib/types";
import { useSubtitles } from "./subtitles";
import { Countdown, Timeline } from "./timeline";
import { said, tr } from "../lib/i18n";

/** The small window. The film's own window sits behind it, exactly as it does behind the app. */
export function PipWindow() {
  const [of, setOf] = useState<Pip | null>(null), [shown, setShown] = useState(false), [booted, setBooted] = useState(false), say = useRef<(w: Word) => void>(() => {}), { data: conn } = useConn();
  useEffect(() => { if (conn?.current?.up) useApp.setState({ up: true }); }, [conn?.current?.up]);
  useEffect(() => {
    const c = channel(), load = () => rpc<{ settings: { ui: Partial<Prefs> } }>("settings.get").then(({ settings: { ui } }) => useApp.setState({ prefs: { ...defaults, ...ui, keys: { ...defaults.keys, ...ui.keys } } })); say.current = (w) => c.postMessage(w);
    c.onmessage = (e: MessageEvent<Word>) => { if (e.data.t === "of") setOf(e.data.of); if (e.data.t === "shown") setShown(true); };
    // Settings have one writer, the app. Two would overwrite each other's changes.
    useApp.setState({ setPrefs: (p) => { useApp.setState((s) => ({ prefs: { ...s.prefs, ...p } })); say.current({ t: "prefs", prefs: p }); } });
    void load().then(() => setBooted(true)); say.current({ t: "hello" });
    const off = onEvent((e) => { if (e.t === "settings") void load(); }), bye = () => say.current({ t: "closed" }); window.addEventListener("pagehide", bye);
    return () => { off(); window.removeEventListener("pagehide", bye); c.close(); };
  }, []);
  const prefs = useApp((s) => s.prefs); useEffect(() => { const d = document.documentElement.dataset; d.theme = prefs.theme; d.accent = prefs.accent; if (prefs.reduced) d.reduced = ""; else delete d.reduced; }, [prefs.theme, prefs.accent, prefs.reduced]);
  useEffect(() => { if (shown) document.documentElement.dataset.watching = ""; }, [shown]);
  if (!of || !booted) return null;
  const p = { ready: () => say.current({ t: "ready" }), back: () => { say.current({ t: "back", room: of.room }); void pipClose(true); } };
  return of.solo ? <Small m={of.solo.media} {...p} /> : of.room ? <InRoom id={of.room} {...p} /> : null;
}
function InRoom({ id, ...p }: { id: string; ready: () => void; back: () => void }) { const { data: room } = useRoom(id), { data: media } = useMedia(id); return room && media ? <Small room={room} m={media.find((x) => x.id === room.playback.media)} {...p} /> : null; }
function Small({ room, m, ready, back }: { room?: Room; m: Media | undefined; ready: () => void; back: () => void }) {
  const { player: s, watch: w, prefs, setPrefs, toasts } = useApp(), pb = room?.playback, loaded = !!s.ready && s.media === m?.id, paused = !pb || s.detached ? !!s.paused : pb.paused, sub = useSubtitles(m, loaded);
  const allowed = (k: "play" | "pause" | "seek") => !room || !!s.detached || can(room.my_role, room.perms[k]), waiting = !!room && (pb!.lobby || w.stage === "choosing");
  const [show, setShow] = useState(true), [top, setTop] = useState(true), [full, setFull] = useState(false), hide = useRef<ReturnType<typeof setTimeout>>(undefined);
  const poke = useCallback(() => { setShow(true); clearTimeout(hide.current); hide.current = setTimeout(() => setShow(false), 2200); }, []);
  useEffect(() => { ready(); void pipTop().then(setTop); void rpc("player.set", { key: "video-margin-ratio-right", value: 0 }).catch(() => {}); poke(); return () => clearTimeout(hide.current); }, []); // eslint-disable-line
  const shape = m && m.info.height ? m.info.width / m.info.height : 0; useEffect(() => { if (shape) void pipShape(shape); }, [shape]);
  // Nothing left to show.
  const ended = room ? !pb!.media : !s.media, had = useRef(false);
  useEffect(() => { if (!ended) had.current = true; else if (had.current) void pipClose(false); }, [ended]);
  const [, frame] = useState(0); useEffect(() => { if (paused || !show) return; const t = setInterval(() => frame((x) => x + 1), 250); return () => clearInterval(t); }, [paused, show]);
  const dur = s.duration ?? m?.info.duration ?? 0, pos = Math.min(dur, (s.position ?? 0) + (loaded && !s.paused && s.at ? Math.min(1, (Date.now() - s.at) / 1000) : 0));
  const toggle = () => { if (allowed(paused ? "play" : "pause")) void play(paused ? "play" : "pause"); }, seek = (t: number) => { if (allowed("seek")) void play("seek", { position: Math.max(0, Math.min(dur, t)) }); }, vol = (v: number) => { setPrefs({ volume: v }); void playerSet("volume", v); }, pin = () => void act(async () => setTop(await pipTop(!top))), screen = () => { void setFullscreen(!full); setFull(!full); };
  useEffect(() => {
    const run: Record<string, () => void> = { "Play or pause": toggle, "Back 10 seconds": () => seek(pos - 10), "Forward 10 seconds": () => seek(pos + 10), "Volume up": () => vol(Math.min(130, prefs.volume + 5)), "Volume down": () => vol(Math.max(0, prefs.volume - 5)), "Mute": () => void playerSet("mute", !s.muted), "Fullscreen": screen, "Picture in picture": back, "Subtitles on or off": () => setPrefs(prefs.subs === "off" ? { subs: prefs.subsLast } : { subs: "off", subsLast: prefs.subs }), "Subtitles earlier": () => sub.move(-100), "Subtitles later": () => sub.move(100) };
    const f = (e: KeyboardEvent) => { if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey) return; if (e.key === "Escape") { if (full) screen(); else back(); return; } const k = Object.entries(prefs.keys).find(([, c]) => c === e.code)?.[0]; if (k && run[k] && !(e.code === "Space" && (e.target as HTMLElement).tagName === "BUTTON")) { e.preventDefault(); run[k](); poke(); } };
    window.addEventListener("keydown", f); return () => window.removeEventListener("keydown", f);
  });
  const jump = skipAt(m, pos, false), visible = show || paused || waiting || !loaded, note = toasts.at(-1);
  return <div className={cx("fixed inset-0 select-none overflow-hidden", !loaded && "bg-black", !visible && "cursor-none")} onMouseMove={poke} onMouseLeave={() => { clearTimeout(hide.current); setShow(false); }} onFocus={poke}>
    {/* Dragging anywhere on the picture moves the window; a double click fills the screen. */}
    <div aria-hidden className="absolute inset-0" onMouseDown={(e) => { if (e.button !== 0) return; if (e.detail === 2) screen(); else if (!full) void dragWindow(); }} />
    {waiting ? <div className="absolute inset-0 grid place-items-center bg-black/70 px-6 text-center text-sm"><div><p>{w.stage === "choosing" ? tr("Choose how to watch the next film") : tr("Waiting for everyone")}</p><button className="mt-3 rounded-md bg-white px-3 py-1.5 font-medium text-black" onClick={back}>{tr("Open Afterlight")}</button></div></div> : (!loaded || s.buffering) && <p role="status" className="pointer-events-none absolute inset-0 grid place-items-center text-sm text-soft">{(s.error && said(s.error)) ?? (loaded ? tr("Buffering") : tr("Getting the film ready"))}</p>}
    {room && !paused && loaded && <Countdown ms={s.starts_in ?? null} />}
    <div className={cx("absolute inset-x-0 top-0 flex items-center gap-1 bg-gradient-to-b from-black/80 to-transparent py-1.5 pe-1.5 ps-3 transition-opacity duration-150", visible ? "opacity-100" : "pointer-events-none opacity-0")}><div dir="auto" className="pointer-events-none min-w-0 flex-1 truncate text-xs">{[m?.title, m && episode(m)].filter(Boolean).join(" · ")}</div><IconButton icon={top ? Pin : PinOff} size={15} className="size-8" side="bottom" label={top ? tr("Stays on top. Press to let other windows cover it") : tr("Keep on top of other windows")} active={top} onClick={pin} /><IconButton icon={Maximize2} size={15} className="size-8" side="bottom" label={tr("Back to Afterlight")} onClick={back} /><IconButton icon={X} size={16} className="size-8" side="bottom" label={tr("Close the small window")} onClick={() => void pipClose(false)} /></div>
    {jump && allowed("seek") && <button className="absolute end-3 bottom-14 rounded-md bg-white px-3 py-1.5 text-xs font-semibold text-black" onClick={() => seek(jump.to!)}>{jump.label}</button>}
    <div dir="ltr" className={cx("absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 to-transparent px-3 pt-6 pb-1 transition-opacity duration-150", visible && !waiting ? "opacity-100" : "pointer-events-none opacity-0")}><div className="flex"><Timeline dur={dur} pos={pos} cached={s.cached ?? 0} m={m} seek={seek} ok={allowed("seek")} /></div>
      <div className="flex items-center gap-1"><IconButton icon={paused ? Play : Pause} size={18} className="size-8 text-ink" label={paused ? tr("Play") : tr("Pause")} disabled={!allowed(paused ? "play" : "pause")} onClick={toggle} /><IconButton icon={s.muted ? VolumeX : Volume2} size={16} className="size-8" label={s.muted ? tr("Unmute") : tr("Mute")} onClick={() => void playerSet("mute", !s.muted)} /><Slider label={tr("Volume")} className="w-20" max={130} value={prefs.volume} set={vol} /></div></div>
    {note?.bad && <p role="alert" className="absolute inset-x-3 bottom-14 rounded-md bg-lift px-3 py-2 text-xs ring-1 ring-bad/60">{note.text}</p>}</div>;
}
