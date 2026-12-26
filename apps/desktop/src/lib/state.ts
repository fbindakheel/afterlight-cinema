import { create } from "zustand";
import { QueryClient, useQuery } from "@tanstack/react-query";
import { api, onEvent, pipClose, rpc, type PlayerTick, type SubJob, type WatchState } from "./bridge";
export type { WatchState } from "./bridge";
import type { Shelved, Conn, HistoryItem, Media, Message, Party, Room, RoomSummary, Share, Track, Transfer, User, WatchItem } from "./types";
import { can } from "./format";
import { num, said, tr } from "./i18n";

export type Page = { p: "home" } | { p: "rooms" } | { p: "room"; id: string; host?: string } | { p: "downloads" } | { p: "history" } | { p: "watchlist" } | { p: "friends" } | { p: "ratings" } | { p: "title"; key: string } | { p: "settings"; tab?: string };
export interface SubStyle { font: string; size: number; color: string; outline: number; background: number }
export interface Prefs {
  /** Whether the first-launch setup has been finished on this PC. */
  setup: boolean;
  /** Chosen track per video, personal delay in ms per track, what "on" returns to, and whether imports are matched. */
  subPicks: Record<string, string>; subNudge: Record<string, number>; subsLast: "ar" | "en" | "ar+en" | "original"; syncImports: boolean;
  /** Interface language; empty follows Windows. */
  lang: string;
  theme: "oled" | "charcoal"; accent: "violet" | "indigo" | "blue" | "ember"; reduced: boolean; sidebar: boolean; compact: boolean;
  subs: "ar" | "en" | "ar+en" | "off" | "original"; audioLang: string; findLangs: string[]; subStyle: SubStyle; subStyle2: SubStyle; subMargin: number; subLine: number; reactions: boolean; volume: number;
  mic: string; speaker: string; ptt: boolean; pttKey: string; noise: boolean; echo: boolean; gain: boolean; vad: number; stun: string; turn: string; turnUser: string; turnPass: string;
  duck: boolean; duckTo: number; duckAttack: number; duckRelease: number; duckMin: number; keys: Record<string, string>;
}
export const defaultKeys: Record<string, string> = { "Play or pause": "Space", "Back 10 seconds": "ArrowLeft", "Forward 10 seconds": "ArrowRight", "Volume up": "ArrowUp", "Volume down": "ArrowDown", "Fullscreen": "KeyF", "Mute": "KeyM", "Next in queue": "KeyN", "Side panel": "KeyC", "Subtitles on or off": "KeyS", "Subtitles earlier": "KeyZ", "Subtitles later": "KeyX", "Cinema mode": "KeyH", "Picture in picture": "KeyI", "Previous frame": "Comma", "Next frame": "Period", "Screenshot": "KeyP" };
/** What each key does, as shown. The names above are what is saved. */
const keyNames: Record<string, string> = { "Play or pause": tr("Play or pause"), "Back 10 seconds": tr("Back 10 seconds"), "Forward 10 seconds": tr("Forward 10 seconds"), "Volume up": tr("Volume up"), "Volume down": tr("Volume down"), "Fullscreen": tr("Fullscreen"), "Mute": tr("Mute"), "Next in queue": tr("Next in queue"), "Side panel": tr("Side panel"), "Subtitles on or off": tr("Subtitles on or off"), "Subtitles earlier": tr("Subtitles earlier"), "Subtitles later": tr("Subtitles later"), "Cinema mode": tr("Cinema mode"), "Picture in picture": tr("Picture in picture"), "Previous frame": tr("Previous frame"), "Next frame": tr("Next frame"), "Screenshot": tr("Screenshot") };
/** What is printed on the key. */
export const keyCap = (code: string) => code === "Space" ? tr("Space bar") : { ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Comma: ",", Period: "." }[code] ?? code.replace(/^(Key|Digit)/, "");
export const keyName = (k: string) => keyNames[k] ?? k;
export const defaults: Prefs = {
  setup: false, subPicks: {}, subNudge: {}, subsLast: "ar", syncImports: true,
  lang: "", theme: "oled", accent: "violet", reduced: false, sidebar: true, compact: false, subs: "ar", audioLang: "", findLangs: ["ar", "en"], subMargin: 48, subLine: 0, reactions: true, volume: 100,
  subStyle: { font: "Segoe UI", size: 48, color: "#FFFFFF", outline: 2.4, background: 0 }, subStyle2: { font: "Segoe UI", size: 38, color: "#F3D58A", outline: 2, background: 0 },
  mic: "", speaker: "", ptt: false, pttKey: "KeyV", noise: true, echo: true, gain: true, vad: 12, stun: "stun:stun.cloudflare.com:3478", turn: "", turnUser: "", turnPass: "", duck: true, duckTo: 45, duckAttack: 120, duckRelease: 700, duckMin: 150, keys: defaultKeys,
};
/** Films and episodes this person just finished, waiting for a quiet moment to ask about. */
export const useFinished = create<{ queue: { media: string; room: string }[] }>(() => ({ queue: [] }));
interface Toast { id: number; text: string; bad: boolean }
/** What the small window shows: a room, or a film from this PC. */
export interface Pip { room: string | null; solo: Shelved | null }
interface S {
  page: Page; trail: { page: Page; scroll: number }[]; restore: number; prefs: Prefs; up: boolean; player: PlayerTick; watch: WatchState; watching: boolean; twoHold: boolean; solo: Shelved | null; pip: Pip | null; jobs: Record<string, SubJob>; typing: Record<string, number>; toasts: Toast[]; floats: { id: number; kind: string; x: number }[]; dropping: boolean; editing: string | null;
  go: (page: Page) => void; back: () => void; setPrefs: (p: Partial<Prefs>) => void; toast: (text: string, bad?: boolean) => void;
}
/** Where the page was before it was loaded again on purpose. */
const kept = (): Page => { try { const p = sessionStorage.getItem("page"); sessionStorage.removeItem("page"); return p ? JSON.parse(p) as Page : { p: "home" }; } catch { return { p: "home" }; } };
let n = 0, saver: ReturnType<typeof setTimeout> | undefined;
export const useApp = create<S>((set, get) => ({
  page: kept(), trail: [], restore: 0, prefs: defaults, up: false, player: { media: null }, watch: { media: null }, watching: false, twoHold: false, solo: null, pip: null, jobs: {}, typing: {}, toasts: [], floats: [], dropping: false, editing: null,
  go: (page) => set((s) => ({ page, watching: false, solo: null, restore: 0, trail: [...s.trail.slice(-19), { page: s.page, scroll: document.querySelector("[data-scroller]")?.scrollTop ?? 0 }] })),
  back: () => set((s) => { const t = s.trail.at(-1); return t ? { page: t.page, restore: t.scroll, trail: s.trail.slice(0, -1), watching: false } : { page: { p: "home" }, restore: 0 }; }),
  setPrefs: (p) => { const prefs = { ...get().prefs, ...p }; set({ prefs }); clearTimeout(saver); saver = setTimeout(() => void rpc("settings.set", { ui: prefs }), 300); },
  toast: (text, bad = false) => { const id = ++n; set((s) => ({ toasts: [...s.toasts.slice(-3), { id, text, bad }] })); setTimeout(() => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), bad ? 7000 : 3500); },
}));
/** Texts are written as the pages load, so a new language needs a fresh page. The film plays in the engine and isn't touched. */
export async function changeLang(lang: string) {
  clearTimeout(saver); const prefs = { ...useApp.getState().prefs, lang };
  if (await act(async () => { await rpc("settings.set", { ui: prefs }); return true; })) { useApp.setState({ prefs }); if (useApp.getState().pip) await pipClose(false).catch(() => {}); sessionStorage.setItem("page", JSON.stringify(useApp.getState().page)); location.reload(); }
}
export const toast = (t: string, bad?: boolean) => useApp.getState().toast(t, bad);
/** Runs an action and reports failure in the engine's own plain words. */
export async function act<T>(f: () => Promise<T>, done?: string): Promise<T | undefined> { try { const r = await f(); if (done) toast(done); return r; } catch (e) { toast((e as Error).message, true); return undefined; } }

export const qc = new QueryClient({ defaultOptions: { queries: { staleTime: 60_000, retry: false, refetchOnWindowFocus: false } } });
const on = () => useApp.getState().up;
export const useConn = () => useQuery({ queryKey: ["conn"], queryFn: () => rpc<Conn>("conn.status") });
export const useMe = () => { const { data } = useConn(); return data?.current?.user ?? ""; };
const useApi = <T,>(key: unknown[], method: string, params: unknown = {}, enabled = true) => { useApp((s) => s.up); return useQuery({ queryKey: key, queryFn: () => api<T>(method, params), enabled: enabled && on() }); };
export const useRooms = () => useApi<RoomSummary[]>(["rooms"], "room.list");
/** A host that hasn't been updated yet leaves out what it doesn't know. Those rooms work as they always did. */
const anyHost = (r: Room): Room => ({ ...r, ask: r.ask ?? false, rules: { stream: true, download: true, progressive: true, local: true, approve: false, max_downloads: 0, share_copies: true, wait_ready: false, ...(r.rules as Partial<Room["rules"]> | undefined) }, members: r.members.map((m) => ({ ...m, watch: m.watch ?? { how: null, stage: "", speed: 0, eta: null }, lost: m.lost ?? null, net: m.net ?? null })) });
export const useRoom = (id: string) => { const up = useApp((s) => s.up); return useQuery({ queryKey: ["room", id], queryFn: async () => anyHost(await api<Room>("room.get", { room: id })), enabled: !!id && up }); };
/** People with an invitation, waiting for a yes. */
export const useKnocks = (room: Room) => useApi<{ user: User; at: number }[]>(["knocks", room.id], "room.knocks", { room: room.id }, room.ask && can(room.my_role, room.perms.manage));
export const useMedia = (room: string) => useApi<Media[]>(["media", room], "media.list", { room }, !!room);
export const useOne = (id: string | null | undefined) => useApi<Media>(["one", id], "media.get", { id }, !!id);
export const useRecent = () => useApi<Media[]>(["recent"], "media.recent");
export const useHistory = () => useApi<HistoryItem[]>(["history"], "history.list");
export const useParties = () => useApi<Party[]>(["parties"], "party.list");
export const useWatchlist = (room: string) => useApi<WatchItem[]>(["watchlist", room], "watch.list", { room }, !!room);
export const useFriends = () => useApi<{ user: User; rooms: { id: string; name: string }[]; room: string | null; watching: string | null }[]>(["friends"], "friends");
export const useThumb = (id: string | null | undefined) => useQuery({ queryKey: ["thumb", id], queryFn: () => api<string | null>("media.thumb", { id }), enabled: !!id && on(), staleTime: Infinity, gcTime: 10 * 60_000 });
export const useDownloads = () => useQuery({ queryKey: ["dl"], queryFn: () => rpc<{ items: Transfer[]; dir: string; free: number | null }>("dl.list") });
export const useLocal = () => useQuery({ queryKey: ["local"], queryFn: async () => new Map((await rpc<{ hash: string; path: string; origin: string; serve: boolean }[]>("local.files")).map((f) => [f.hash, f])) });
export const useShelf = () => useQuery({ queryKey: ["shelf"], queryFn: async () => { const l = await rpc<Shelved[]>("library.list"); for (const x of l) if (x.thumb) qc.setQueryData(["thumb", x.media.id], (v: unknown) => v ?? x.thumb); return l; } });
export const useShares = () => useQuery({ queryKey: ["shares"], queryFn: () => rpc<Share[]>("share.list") });
export const useTracks = () => useQuery({ queryKey: ["tracks"], queryFn: () => rpc<{ tracks: Track[]; chapters: { title: string | null; time: number }[] }>("player.tracks") });
export const messagesKey = (room: string) => ["chat", room];

/** Applies a live event. A refetch already in flight may predate it and would overwrite it, so restart that. */
function patch<T>(key: unknown[], f: (v: T) => T) {
  qc.setQueryData<T>(key, (v) => (v === undefined ? v : f(v)));
  if (qc.isFetching({ queryKey: key, exact: true })) void qc.invalidateQueries({ queryKey: key, exact: true });
}
let dlTimer = 0, libTimer = 0;
export function startEvents() {
  const inv = (...k: unknown[]) => void qc.invalidateQueries({ queryKey: k });
  return onEvent((e) => {
    const set = useApp.setState;
    switch (e.t) {
      case "link": set({ up: e.up }); inv("conn"); if (e.up) void qc.invalidateQueries(); break;
      case "conn": {
        // News of the host just joined can arrive after its room has opened. That room stays; what it shows is asked for again.
        const p = useApp.getState().page, mine = (q: { queryKey: readonly unknown[] }) => !["conn", "settings", "dl", "local", "invite"].includes(String(q.queryKey[0]));
        if (e.fp && p.p === "room" && p.host === e.fp) { qc.removeQueries({ type: "inactive", predicate: mine }); void qc.invalidateQueries(); break; }
        qc.removeQueries({ predicate: mine }); inv("conn"); set({ watching: false, page: { p: "home" }, trail: [] }); break;
      }
      case "changed": {
        if (e.part === "all") { void qc.invalidateQueries(); break; }
        if (e.part === "deleted") { const p = useApp.getState().page; if (p.p === "room" && p.id === e.room) set({ page: { p: "rooms" }, watching: false }); inv("rooms"); break; }
        if (e.part === "members" || e.part === "room") { inv("room", e.room); inv("knocks", e.room); inv("rooms"); inv("friends"); }
        if (e.part === "downloads") { inv("asks", e.room); inv("ways"); }
        if (e.part === "media") { inv("media", e.room); inv("one"); inv("recent"); }
        if (e.part === "watchlist") inv("watchlist", e.room);
        if (e.part === "parties") inv("parties");
        // Several entries can change in a moment; one refresh covers them all.
        if (e.part === "library" && !libTimer) libTimer = window.setTimeout(() => { libTimer = 0; inv("lib"); inv("cat", "title"); inv("cat", "shelf", "friends"); inv("cat", "shelf", "foryou"); }, 600);
        if (e.part === "catalog") inv("cat");
        if (e.part === "art") inv("cat", "media");
        break;
      }
      case "playback": {
        const was = qc.getQueryData<Room>(["room", e.room])?.playback.media ?? null;
        patch<Room>(["room", e.room], (r) => ({ ...r, playback: e.playback })); inv("rooms");
        const p = useApp.getState().page;
        // The room started something new: bring everyone who is in it to the screen.
        if (p.p === "room" && p.id === e.room) { if (e.playback.media && e.playback.media !== was && !useApp.getState().pip) set({ watching: true }); if (!e.playback.media) set({ watching: false }); }
        break;
      }
      case "ready": patch<Room>(["room", e.room], (r) => ({ ...r, members: r.members.map((m) => (m.user.id === e.user ? { ...m, ready: e.state, progress: e.progress, watch: e.watch ?? m.watch } : m)) })); break;
      case "net": if (e.room) patch<Room>(["room", e.room], (r) => ({ ...r, members: r.members.map((m) => (m.user.id === e.user ? { ...m, net: e.net } : m)) })); else inv("net"); break;
      case "watch": set({ watch: e }); break;
      case "watch.probe": inv("ways"); break;
      case "library": inv("shelf"); inv("local"); break;
      case "grant": inv("ways"); if (e.state === "granted") toast(tr("The host allowed your download.")); else if (e.state === "denied") toast(tr("The host didn't allow this download."), true); break;
      case "ask": inv("asks"); break;
      case "knock": inv("knocks", e.room); inv("rooms"); toast(tr("{name} wants to join {room}.", { name: e.user.display_name, room: e.name })); break;
      case "admitted": inv("rooms"); if (e.yes) { toast(tr("You've been let in.")); set({ page: { p: "room", id: e.room }, watching: false }); } else toast(tr("The people in that room said no this time."), true); break;
      case "toast": toast(e.text, true); break;
      case "voice": patch<Room>(["room", e.room], (r) => ({ ...r, members: r.members.map((m) => (m.user.id === e.user ? { ...m, in_voice: e.on, muted: e.muted, deafened: e.deafened } : m)) })); break;
      case "message": {
        patch<Message[]>(messagesKey(e.room), (l) => (l.some((m) => m.id === e.message.id) ? l.map((m) => (m.id === e.message.id ? e.message : m)) : [...l, e.message]));
        set((s) => { const t = { ...s.typing }; delete t[`${e.room}:${e.message.author.id}`]; return { typing: t }; });
        inv("rooms"); break;
      }
      case "unsend": patch<Message[]>(messagesKey(e.room), (l) => l.filter((m) => m.id !== e.id)); break;
      case "typing": set((s) => ({ typing: { ...s.typing, [`${e.room}:${e.user}`]: Date.now() } })); break;
      case "react": if (useApp.getState().prefs.reactions) { const id = ++n; set((s) => ({ floats: [...s.floats.slice(-12), { id, kind: e.kind, x: 70 + Math.random() * 24 }] })); setTimeout(() => set((s) => ({ floats: s.floats.filter((f) => f.id !== id) })), 3300); } break;
      case "finished": useFinished.setState((s) => s.queue.some((q) => q.media === e.media) ? s : { queue: [...s.queue, { media: e.media, room: e.room }] }); break;
      case "subs.local": inv("subs.local"); break;
      case "subsync": {
        inv("subsync"); const j = e.job; if (!j) break;
        if (j.stage === "done") { inv("cues"); toast((j.moved ?? 0) < 0.12 ? tr("Those subtitles were already in time with the film.") : tr("Subtitles matched to the film. Lines moved by up to {moved} s.", { moved: j.moved! < 10 ? num(j.moved!, 1) : Math.round(j.moved!) })); }
        if (j.stage === "unsure") toast(tr("Those subtitles don't clearly fit this film, so nothing was changed."), true);
        if (j.stage === "failed") toast(j.error ? said(j.error) : tr("The subtitles couldn't be matched."), true);
        break;
      }
      case "roulette": toast(tr("Tonight's pick: {title}", { title: e.title })); break;
      case "subjob": set((s) => ({ jobs: { ...s.jobs, [e.job.media]: e.job } })); break;
      case "player": set({ player: e }); if (!e.media) inv("tracks"); break;
      case "tracks": case "player.media": inv("tracks"); break;
      // Progress can tick several times a second; refetch at most every 400 ms.
      case "transfers": if (!dlTimer) dlTimer = window.setTimeout(() => { dlTimer = 0; inv("dl"); inv("local"); }, 400); break;
      case "shares": inv("shares"); inv("local"); break;
      case "ai": inv("ai"); break;
      case "invite": inv("invite"); break;
      case "settings": inv("settings"); inv("update"); break;
      case "update": inv("update"); break;
      case "host": inv("host"); if (e.error) toast(said(e.error), true); break;
    }
  });
}
/** Plays a film from this PC's own library, with nobody else and without the host. */
export async function watchAlone(x: Shelved) { if (await act(() => rpc("watch.solo", { hash: x.hash }))) useApp.setState({ solo: x, watching: true }); }
export const play = (action: string, args: Record<string, unknown> = {}) => act(() => rpc("play", { action, args }));
export const playerSet = (key: string, value: unknown) => act(() => rpc("player.set", { key, value }));
