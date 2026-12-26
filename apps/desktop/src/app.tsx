import { TriangleAlert } from "lucide-react";
import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { AnimatePresence, LazyMotion, domAnimation, m } from "motion/react";
import { Direction, Tooltip } from "radix-ui";
import { lazy, StrictMode, Suspense, useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Sidebar } from "./components/Sidebar";
import { cx } from "./components/ui";
import { RatingWindows } from "./components/rating";
import { Home, Rooms } from "./features/home";
import { ClickedInvite, Mark, Onboarding, OwnerTwo } from "./features/onboarding";
import { hostPip } from "./lib/pip";
import { isPip, onDrop, rpc, type SubJob, type WatchState } from "./lib/bridge";
import { subFile, useImport } from "./features/subtitles";
import type { Media } from "./lib/types";
import { act, defaults, qc, startEvents, toast, useApp, useConn, useMedia, useRoom, type Prefs } from "./lib/state";
import { tr, tx, useLang } from "./lib/i18n";

const RoomPage = lazy(() => import("./features/room").then((x) => ({ default: x.RoomPage })));
const PlayerView = lazy(() => import("./features/player").then((x) => ({ default: x.PlayerView })));
const SoloPlayer = lazy(() => import("./features/player").then((x) => ({ default: x.SoloPlayer })));
const MiniPlayer = lazy(() => import("./features/player").then((x) => ({ default: x.MiniPlayer })));
const Settings = lazy(() => import("./features/settings").then((x) => ({ default: x.Settings })));
const Setup = lazy(() => import("./features/setup").then((x) => ({ default: x.Setup })));
const Ratings = lazy(() => import("./features/ratings").then((x) => ({ default: x.Ratings })));
const TitlePage = lazy(() => import("./features/title").then((x) => ({ default: x.TitlePage })));
const Editor = lazy(() => import("./features/editor").then((x) => ({ default: x.SubtitleEditor })));
const PipWindow = lazy(() => import("./features/pip").then((x) => ({ default: x.PipWindow })));
const lib = (k: "Downloads" | "History" | "Watchlist" | "Friends") => lazy(() => import("./features/library").then((x) => ({ default: x[k] })));
const Downloads = lib("Downloads"), History = lib("History"), Watchlist = lib("Watchlist"), Friends = lib("Friends");

/** Each page starts at its top; going back returns to where you were, once the page is tall enough again. */
function Scroller({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null), page = useApp((s) => s.page), restore = useApp((s) => s.restore);
  useLayoutEffect(() => { const e = ref.current; if (!e) return; e.scrollTop = restore; if (!restore) return; let n = 0; const t = setInterval(() => { if (++n > 20 || Math.abs(e.scrollTop - restore) < 4) clearInterval(t); else e.scrollTop = restore; }, 50); const stop = () => clearInterval(t); e.addEventListener("wheel", stop, { once: true, passive: true }); return () => { stop(); e.removeEventListener("wheel", stop); }; }, [page, restore]);
  return <div ref={ref} data-scroller className="h-full overflow-y-auto">{children}</div>;
}
/** Films and folders are shared; a subtitle file on its own is meant for the film on screen, or the one it's named after. */
function dropped(paths: string[]) {
  const p = useApp.getState().page; if (p.p !== "room") return;
  if (!paths.length || !paths.every((x) => subFile.test(x))) { void act(() => rpc("share.add", { room: p.id, paths })); return; }
  const list = (qc.getQueryData<Media[]>(["media", p.id]) ?? []).filter((x) => x.kind === "video" || x.kind === "audio"), flat = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ""), name = flat(paths[0]!.split(/[\\/]/).pop()!.replace(subFile, ""));
  const film = list.find((x) => useApp.getState().watching && x.id === useApp.getState().player.media) ?? list.find((x) => name.startsWith(flat(x.name.replace(/\.[^.]+$/, "")))) ?? list.find((x) => name.includes(flat(x.title))) ?? list.find((x) => x.id === useApp.getState().player.media) ?? list[0];
  if (!film) { toast(tr("Share the film first, then drop its subtitles."), true); return; }
  useImport.setState({ room: p.id, media: film.id, path: paths[0]! }, true); if (paths.length > 1) toast(tr("Add subtitle files one at a time."));
}
/** Page code is split so the window opens fast, then fetched while nobody is waiting for it. */
const preload = () => { for (const f of [() => import("./features/room"), () => import("./features/player"), () => import("./features/library"), () => import("./features/settings"), () => import("./features/ratings"), () => import("./features/title"), () => import("./features/editor")]) void f(); };
const PageLoading = () => <div className="px-10 pt-8" aria-busy><div className="skeleton h-8 w-48" /><div className="mt-8 grid grid-cols-4 gap-5">{[0, 1, 2, 3].map((i) => <div key={i} className="skeleton aspect-video" />)}</div></div>;
function Watching({ id }: { id: string }) { const { data: room } = useRoom(id), { data: media } = useMedia(id); return room && media ? <PlayerView room={room} media={media} /> : null; }
export function App() {
  const { page, prefs, watching, toasts, player, editing, solo, twoHold } = useApp(), { data: conn } = useConn();
  const boot = useQuery({ queryKey: ["boot"], staleTime: Infinity, queryFn: async () => { void rpc<WatchState>("watch.state").then((watch) => useApp.setState({ watch })); const [s, jobs] = await Promise.all([rpc<{ settings: { ui: Partial<Prefs> } }>("settings.get"), rpc<SubJob[]>("subs.jobs")]); useApp.setState({ prefs: { ...defaults, ...s.settings.ui, keys: { ...defaults.keys, ...s.settings.ui.keys } }, jobs: Object.fromEntries(jobs.map((j) => [j.media, j])) }); return true; } });
  useEffect(() => { const d = document.documentElement.dataset; d.theme = prefs.theme; d.accent = prefs.accent; if (prefs.reduced) d.reduced = ""; else delete d.reduced; }, [prefs.theme, prefs.accent, prefs.reduced]);
  useEffect(() => { if (conn?.current?.up) useApp.setState({ up: true }); }, [conn?.current?.up]);
  useEffect(() => { let off = () => {}; void onDrop((dropping) => useApp.setState({ dropping: dropping && useApp.getState().page.p === "room" }), dropped).then((f) => { off = f; }); return () => off(); }, []);
  // The mouse's back button and Alt+Left behave as in a browser.
  useEffect(() => { const mouse = (e: MouseEvent) => { if (e.button === 3) { e.preventDefault(); useApp.getState().back(); } }, key = (e: KeyboardEvent) => { if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); useApp.getState().back(); } }; window.addEventListener("mouseup", mouse); window.addEventListener("keydown", key); return () => { window.removeEventListener("mouseup", mouse); window.removeEventListener("keydown", key); }; }, []);
  useEffect(hostPip, []);
  useEffect(() => { const t = setTimeout(preload, 400); return () => clearTimeout(t); }, []);
  const room = page.p === "room" ? page.id : null, last = useApp((s) => s.page.p === "room" ? s.page.id : null); useEffect(() => { if (last) lastRoom = last; }, [last]);
  if (!conn || !boot.data) return <div className="grid h-full place-items-center bg-ground"><Mark size={44} /></div>;
  const view = !conn.current ? <Onboarding /> : conn.current.two || twoHold ? <OwnerTwo /> : !prefs.setup ? <Suspense fallback={<div className="h-full bg-ground" />}><Setup /></Suspense> : <div className={cx("flex h-full flex-col bg-ground", watching && (room || solo) && "invisible")} inert={!!(watching && (room || solo))}><div className="flex min-h-0 flex-1"><Sidebar /><main className="flex min-w-0 flex-1 flex-col">{conn.current.other && <div role="alert" className="flex items-center gap-3 border-b border-bad/40 bg-bad/12 px-10 py-3 text-sm"><TriangleAlert size={17} className="shrink-0 text-bad" /><p className="min-w-0 flex-1">{tx("A different server now answers at {address}, with another fingerprint than {name}. Nothing is sent to it. Ask the owner what happened before you join again.", { address: <bdi dir="ltr" className="num">{conn.current.addr}</bdi>, name: <bdi className="font-medium">{conn.current.name}</bdi> })}</p></div>}<div className="min-h-0 flex-1"><Suspense fallback={<PageLoading />}>{room ? <RoomPage key={room} id={room} /> : <Scroller>{page.p === "ratings" ? <Ratings /> : page.p === "title" ? <TitlePage key={page.key} k={page.key} /> : <div className={cx("page pb-12", page.p === "home" ? "px-10" : "mx-auto max-w-[1720px] px-10")}>{page.p === "home" ? <Home /> : page.p === "rooms" ? <Rooms /> : page.p === "downloads" ? <Downloads /> : page.p === "history" ? <History /> : page.p === "watchlist" ? <Watchlist /> : page.p === "friends" ? <Friends /> : page.p === "settings" ? <Settings tab={page.tab} /> : null}</div>}</Scroller>}</Suspense></div></main></div>{player.media && !watching && !solo && lastRoom && <Suspense fallback={<div className="h-16 shrink-0 border-t border-line bg-raised" />}><MiniPlayer roomId={lastRoom} /></Suspense>}</div>;
  return <>{view}<ClickedInvite /><Suspense fallback={null}>{conn.current && prefs.setup && watching && (solo ? <SoloPlayer /> : room && <Watching id={room} />)}{conn.current && prefs.setup && <RatingWindows />}{editing && <Editor id={editing} />}</Suspense>
    <div role="status" className="pointer-events-none fixed inset-x-0 bottom-20 z-[95] flex flex-col items-center gap-2"><LazyMotion features={domAnimation}><AnimatePresence>{toasts.map((t) => <m.div key={t.id} dir="auto" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: prefs.reduced ? 0 : 0.15 }} className={cx("max-w-[560px] rounded-md bg-lift px-4 py-2.5 text-sm shadow-2xl ring-1", t.bad ? "text-ink ring-bad/60" : "ring-line")}>{t.text}</m.div>)}</AnimatePresence></LazyMotion></div></>;
}
let lastRoom: string | null = null;
export function start(el: HTMLElement) {
  startEvents();
  createRoot(el).render(<StrictMode><QueryClientProvider client={qc}><Direction.Provider dir={useLang.getState().rtl ? "rtl" : "ltr"}><Tooltip.Provider>{isPip ? <Suspense fallback={null}><PipWindow /></Suspense> : <App />}</Tooltip.Provider></Direction.Provider></QueryClientProvider></StrictMode>);
}
