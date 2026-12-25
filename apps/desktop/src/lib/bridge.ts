import type { How, Message, Net, Playback, Ready, Watching, User } from "./types";
import { said, tr } from "./i18n";
/** Talks to the Rust engine: over Tauri IPC in the app, over the loopback test bridge in a browser. */
export const native = "__TAURI_INTERNALS__" in window;

export type EngineEvent =
  | { t: "changed"; room?: string; part: string }
  | { t: "message"; room: string; message: Message }
  | { t: "unsend"; room: string; id: string }
  | { t: "playback"; room: string; playback: Playback }
  | { t: "ready"; room: string; user: string; state: Ready; progress: number; watch?: Watching }
  | { t: "net"; room?: string; user?: string; net: Net }
  | ({ t: "watch" } & WatchState) | { t: "watch.probe" } | { t: "library" } | { t: "grant"; media: string; state: string } | { t: "toast"; text: string }
  | { t: "knock"; room: string; name: string; user: User } | { t: "admitted"; room: string; yes: boolean }
  | { t: "ask"; room: string; user: string; media: string; title: string }
  | { t: "typing"; room: string; user: string }
  | { t: "voice"; room: string; user: string; on: boolean; muted: boolean; deafened: boolean }
  | { t: "signal"; room: string; from: string; data: { sdp?: RTCSessionDescriptionInit; ice?: RTCIceCandidateInit } }
  | { t: "react"; room: string; user: string; kind: string }
  | { t: "roulette"; room: string; by: string; id: string; title: string }
  | { t: "subjob"; job: SubJob }
  | ({ t: "player" } & PlayerTick)
  | { t: "player.media" } | { t: "tracks" } | { t: "transfers" } | { t: "shares" } | { t: "conn"; fp?: string } | { t: "ai" } | { t: "settings" } | { t: "update" } | { t: "quit" } | { t: "invite" } | { t: "pip"; open: boolean }
  | { t: "subs.local" } | { t: "subsync"; job?: { id: string; stage: string; moved?: number; error?: string } | null }
  | { t: "finished"; media: string; room: string }
  | { t: "link"; up: boolean } | { t: "host"; error?: string };
/** How this PC is getting the current film. There even while there is no player yet. */
export interface WatchState {
  media: string | null; room?: string | null; solo?: boolean; how?: How | null; stage?: string; note?: string | null; asked?: boolean; done?: number | null; size?: number | null; speed?: number | null; eta?: number | null; kind?: string | null; status?: string | null; shift?: number; struggling?: boolean;
  /** Picture height now, when it is a smaller version, and what was asked for: auto, original or a height. */
  quality?: number | null; want?: string;
  check?: { busy: boolean; stage: string; progress?: number; name?: string; note?: string; exact?: boolean } | null;
}
export interface PlayerTick {
  media: string | null; position?: number | null; duration?: number | null; paused?: boolean; ready?: boolean; buffering?: boolean; cached?: number | null; drift?: number;
  detached?: boolean; error?: string | null; volume?: number; muted?: boolean; speed?: number; hwdec?: string | null; stream?: number | null; at?: number;
  /** Milliseconds until everyone starts together, by the room's clock; null when no start is ahead. */
  starts_in?: number | null; rev?: number;
}
export interface SubJob { media: string; title: string; stage: string; progress: number | null; eta: number | null; model?: string; language?: string; device?: string | null; error?: string | null; note?: string; doing?: "loading" | "reconnecting" | null; tracks: { lang: string; origin: string }[]; report?: { issues: string[]; flagged: number } | null;
  /** How much of the film has been heard, and translated into each language, from 0 to 1. */
  heard?: number | null; translated?: Partial<Record<"ar" | "en", number>> | null }

export async function rpc<T = unknown>(method: string, params: unknown = {}): Promise<T> {
  if (native) {
    const { invoke } = await import("@tauri-apps/api/core");
    try { return await invoke<T>("rpc", { method, params }); } catch (e) { throw new Error(said(String(e)), { cause: e }); }
  }
  const r = await fetch(`/rpc/${method}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(params) });
  const v = await r.json();
  if (!r.ok) throw new Error(said(v.error), { cause: v.error });
  return v as T;
}
/** Calls the room host. */
export const api = <T = unknown>(method: string, params: unknown = {}) => rpc<T>("api", { method, params });

const subs = new Set<(e: EngineEvent) => void>();
let started = false;
export function onEvent(f: (e: EngineEvent) => void): () => void {
  subs.add(f);
  if (!started) {
    started = true;
    const fan = (e: EngineEvent) => subs.forEach((s) => s(e));
    if (native) void import("@tauri-apps/api/event").then(({ listen }) => listen<EngineEvent>("ev", (e) => fan(e.payload)));
    else if ("EventSource" in window) new EventSource("/events").onmessage = (m) => fan(JSON.parse(m.data as string) as EngineEvent);
  }
  return () => { subs.delete(f); };
}
export async function pickFiles(opts: { folder?: boolean; subtitles?: boolean } = {}): Promise<string[]> {
  if (!native) { const p = window.prompt("File path (test bridge)"); return p ? [p] : []; }
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ multiple: !opts.subtitles, directory: opts.folder, filters: opts.subtitles ? [{ name: tr("Subtitles"), extensions: ["srt", "ass", "ssa", "vtt"] }] : undefined });
  return r === null ? [] : Array.isArray(r) ? r : [r];
}
export async function onDrop(over: (on: boolean) => void, drop: (paths: string[]) => void): Promise<() => void> {
  if (!native) { const f = (e: Event) => drop((e as CustomEvent<string[]>).detail); window.addEventListener("test-drop", f); return () => window.removeEventListener("test-drop", f); }
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  return getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type === "enter") over(true);
    else if (e.payload.type === "leave") over(false);
    else if (e.payload.type === "drop") { over(false); drop(e.payload.paths); }
  });
}
export async function setFullscreen(on: boolean) {
  if (!native) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow().setFullscreen(on);
}
/** Opens one of the web pages the app links to, in the default browser. The native side refuses any other address. */
export async function openLink(url: string) { if (native) { const { invoke } = await import("@tauri-apps/api/core"); await invoke("open_link", { url }); } else window.open(url, "_blank", "noopener"); }
/** Puts the film's window on screen, or takes it off, on Windows. The film keeps playing either way. */
export async function playerView(on: boolean) { if (native) { const { invoke } = await import("@tauri-apps/api/core"); await invoke("player_view", { on }).catch(() => {}); } }
/** Asks Windows which copy opens invitation links, or changes it. */
export async function invitationLinks(on?: boolean) { const { invoke } = await import("@tauri-apps/api/core"); return invoke<"here" | "another" | "nobody">("invitation_links", { on: on ?? null }); }
/** The small window. It is made hidden, shown once its page is ready, and takes the film's picture along; nothing is decoded twice. */
const shell = async <T,>(name: string, args: Record<string, unknown> = {}) => { const { invoke } = await import("@tauri-apps/api/core"); return invoke<T>(name, args); };
export async function pipOpen() { if (native) await shell("pip_open"); else if (!window.open("/?pip", "pip", "popup,width=480,height=270")) throw new Error("The browser blocked the window."); }
export async function pipShow() { if (native) await shell("pip_show"); }
export async function pipClose(back: boolean) { if (native) await shell("pip_close", { back }); else window.close(); }
export async function pipShape(aspect: number) { if (native) await shell("pip_shape", { aspect }).catch(() => {}); }
/** Whether it stays above other windows. Without a value it only asks. */
export async function pipTop(on?: boolean): Promise<boolean> { return native ? shell<boolean>("pip_top", { on: on ?? null }) : on ?? true; }
export async function dragWindow() { if (native) { const { getCurrentWindow } = await import("@tauri-apps/api/window"); await getCurrentWindow().startDragging(); } }
/** This page is the small window, not the app. */
export const isPip = native ? (window as unknown as Record<string, { metadata?: { currentWindow?: { label?: string } } }>)["__TAURI_INTERNALS__"]?.metadata?.currentWindow?.label === "pip" : location.search === "?pip";
/** Shows a file in Explorer. It never opens or runs the file. */
export async function reveal(path: string) { if (native) { const { invoke } = await import("@tauri-apps/api/core"); await invoke("reveal", { path }); } }
