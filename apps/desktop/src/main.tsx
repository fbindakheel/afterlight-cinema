import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { AnimatePresence, LazyMotion, domAnimation, m } from "motion/react";
import { Tooltip } from "radix-ui";
import { lazy, StrictMode, Suspense, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { Sidebar } from "./components/Sidebar";
import { cx } from "./components/ui";
import { Home, Rooms } from "./features/home";
import { Mark, Onboarding } from "./features/onboarding";
import { onDrop, rpc, type SubJob } from "./lib/bridge";
import { act, defaults, qc, startEvents, useApp, useConn, useMedia, useRoom, type Prefs } from "./lib/state";
import "./styles.css";

const RoomPage = lazy(() => import("./features/room").then((x) => ({ default: x.RoomPage })));
const PlayerView = lazy(() => import("./features/player").then((x) => ({ default: x.PlayerView })));
const MiniPlayer = lazy(() => import("./features/player").then((x) => ({ default: x.MiniPlayer })));
const Settings = lazy(() => import("./features/settings").then((x) => ({ default: x.Settings })));
const Setup = lazy(() => import("./features/setup").then((x) => ({ default: x.Setup })));
const Editor = lazy(() => import("./features/editor").then((x) => ({ default: x.SubtitleEditor })));
const lib = (k: "Downloads" | "History" | "Watchlist" | "Friends") => lazy(() => import("./features/library").then((x) => ({ default: x[k] })));
const Downloads = lib("Downloads"), History = lib("History"), Watchlist = lib("Watchlist"), Friends = lib("Friends");

/** Page code is split so the window opens fast, then fetched while nobody is waiting for it. */
const preload = () => { for (const f of [() => import("./features/room"), () => import("./features/player"), () => import("./features/library"), () => import("./features/settings"), () => import("./features/editor")]) void f(); };
const PageLoading = () => <div className="mx-auto max-w-[1500px] px-8 pt-8" aria-busy><div className="skeleton h-8 w-48" /><div className="mt-8 grid grid-cols-4 gap-5">{[0, 1, 2, 3].map((i) => <div key={i} className="skeleton aspect-video" />)}</div></div>;
function Watching({ id }: { id: string }) { const { data: room } = useRoom(id), { data: media } = useMedia(id); return room && media ? <PlayerView room={room} media={media} /> : null; }
export function App() {
  const { page, prefs, watching, toasts, player, editing } = useApp(), { data: conn } = useConn();
  const boot = useQuery({ queryKey: ["boot"], staleTime: Infinity, queryFn: async () => { const [s, jobs] = await Promise.all([rpc<{ settings: { ui: Partial<Prefs> } }>("settings.get"), rpc<SubJob[]>("subs.jobs")]); useApp.setState({ prefs: { ...defaults, ...s.settings.ui, keys: { ...defaults.keys, ...s.settings.ui.keys } }, jobs: Object.fromEntries(jobs.map((j) => [j.media, j])) }); return true; } });
  useEffect(() => { const d = document.documentElement.dataset; d.theme = prefs.theme; d.accent = prefs.accent; if (prefs.reduced) d.reduced = ""; else delete d.reduced; }, [prefs.theme, prefs.accent, prefs.reduced]);
  useEffect(() => { if (conn?.current?.up) useApp.setState({ up: true }); }, [conn?.current?.up]);
  useEffect(() => { let off = () => {}; void onDrop((dropping) => useApp.setState({ dropping: dropping && useApp.getState().page.p === "room" }), (paths) => { const p = useApp.getState().page; if (p.p === "room") void act(() => rpc("share.add", { room: p.id, paths })); }).then((f) => { off = f; }); return () => off(); }, []);
  useEffect(() => { const t = setTimeout(preload, 400); return () => clearTimeout(t); }, []);
  const room = page.p === "room" ? page.id : null, last = useApp((s) => s.page.p === "room" ? s.page.id : null); useEffect(() => { if (last) lastRoom = last; }, [last]);
  if (!conn || !boot.data) return <div className="grid h-full place-items-center bg-ground"><Mark size={44} /></div>;
  const view = !conn.current ? <Onboarding /> : !prefs.setup ? <Suspense fallback={<div className="h-full bg-ground" />}><Setup /></Suspense> : <div className={cx("flex h-full flex-col bg-ground", watching && room && "invisible")} inert={!!(watching && room)}><div className="flex min-h-0 flex-1"><Sidebar /><main className="min-w-0 flex-1"><Suspense fallback={<PageLoading />}>{room ? <RoomPage key={room} id={room} /> : <div className="h-full overflow-y-auto px-8 pb-12"><div className="mx-auto max-w-[1500px]">{page.p === "home" ? <Home /> : page.p === "rooms" ? <Rooms /> : page.p === "downloads" ? <Downloads /> : page.p === "history" ? <History /> : page.p === "watchlist" ? <Watchlist /> : page.p === "friends" ? <Friends /> : page.p === "settings" ? <Settings tab={page.tab} /> : null}</div></div>}</Suspense></main></div>{player.media && !watching && lastRoom && <Suspense fallback={<div className="h-16 shrink-0 border-t border-line bg-raised" />}><MiniPlayer roomId={lastRoom} /></Suspense>}</div>;
  return <>{view}<Suspense fallback={null}>{conn.current && prefs.setup && watching && room && <Watching id={room} />}{editing && <Editor id={editing} />}</Suspense>
    <div role="status" className="pointer-events-none fixed inset-x-0 bottom-20 z-[95] flex flex-col items-center gap-2"><LazyMotion features={domAnimation}><AnimatePresence>{toasts.map((t) => <m.div key={t.id} dir="auto" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: prefs.reduced ? 0 : 0.15 }} className={cx("max-w-[560px] rounded-md bg-lift px-4 py-2.5 text-sm shadow-2xl ring-1", t.bad ? "text-ink ring-bad/60" : "ring-line")}>{t.text}</m.div>)}</AnimatePresence></LazyMotion></div></>;
}
let lastRoom: string | null = null;
const el = document.getElementById("root");
if (el) {
  startEvents();
  createRoot(el).render(<StrictMode><QueryClientProvider client={qc}><Tooltip.Provider><App /></Tooltip.Provider></QueryClientProvider></StrictMode>);
}
