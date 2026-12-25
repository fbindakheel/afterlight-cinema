import { onEvent, pipOpen, pipShow, playerView, rpc } from "./bridge";
import { act, toast, useApp, type Pip, type Prefs } from "./state";
import { tr } from "./i18n";

/** The app and its small window are two pages. They agree on what is where over this channel. */
export type Word = { t: "hello" } | { t: "of"; of: Pip } | { t: "ready" } | { t: "shown" } | { t: "back"; room: string | null } | { t: "closed" } | { t: "prefs"; prefs: Partial<Prefs> };
export const channel = () => new BroadcastChannel("afterlight-pip");
const frames = (n: number) => new Promise<void>((r) => { const f = (k: number) => (k ? requestAnimationFrame(() => f(k - 1)) : r()); f(n); });

/** The film stays in the player until the small window's page is ready. */
export async function startPip(of: Pip) {
  if (useApp.getState().pip) return;
  const s = await rpc<{ settings: { detached_window: boolean } }>("settings.get").catch(() => null);
  if (s?.settings.detached_window) { toast(tr("The film already has a window of its own. Turn that off in Settings, Transfers, to use picture in picture.")); return; }
  useApp.setState({ pip: of });
  if ((await act(async () => { await pipOpen(); return true; })) === undefined) useApp.setState({ pip: null });
}
/** The app's side. Runs once, for as long as the app does. */
export function hostPip(): () => void {
  if (!("BroadcastChannel" in window)) return () => {};
  const c = channel(), say = (w: Word) => c.postMessage(w);
  const gone = () => { const p = useApp.getState().pip; if (!p) return; useApp.setState({ pip: null }); if (p.solo) void act(() => rpc("watch.close")); };
  c.onmessage = async (e: MessageEvent<Word>) => {
    const w = e.data, p = useApp.getState().pip;
    if (w.t === "prefs") useApp.getState().setPrefs(w.prefs);
    if (!p) return;
    if (w.t === "hello") say({ t: "of", of: p });
    // This page has to be solid before the picture leaves, or the desktop would show through it.
    if (w.t === "ready") { useApp.setState({ watching: false, solo: null }); await frames(3); await playerView(false); await pipShow(); say({ t: "shown" }); }
    if (w.t === "back") { useApp.setState({ pip: null }); if (w.room) useApp.getState().go({ p: "room", id: w.room }); useApp.setState({ watching: true, solo: p.solo }); }
    if (w.t === "closed") gone();
  };
  const off = onEvent((e) => { if (e.t === "pip" && !e.open) gone(); });
  return () => { off(); c.close(); };
}
