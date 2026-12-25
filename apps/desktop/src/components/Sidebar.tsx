import { Bookmark, Clock3, Download, House, PanelLeftClose, PanelLeftOpen, Settings, Star, Tv, Users } from "lucide-react";
import { useApp, useConn, useDownloads, useRooms, type Page } from "../lib/state";
import { Mark } from "../features/onboarding";
import { UpdateHint } from "../features/updates";
import { IconButton, Tip, cx } from "./ui";
import { tr } from "../lib/i18n";

export function Sidebar() {
  const { page, go, prefs, setPrefs, up } = useApp(); const open = prefs.sidebar;
  const { data: rooms } = useRooms(); const { data: dl } = useDownloads(); const { data: conn } = useConn();
  const active = dl?.items.filter((t) => t.kind === "download" && t.status !== "done" && t.status !== "failed").length ?? 0;
  const unread = rooms?.reduce((a, r) => a + r.unread, 0) ?? 0;
  const items: [Page["p"], string, typeof House, number?][] = [["home", tr("Home"), House], ["rooms", tr("My Rooms"), Tv, unread], ["downloads", tr("Downloads"), Download, active], ["history", tr("Watch History"), Clock3], ["watchlist", tr("Watchlist"), Bookmark], ["ratings", tr("Ratings"), Star], ["friends", tr("Friends"), Users], ["settings", tr("Settings"), Settings]];
  const live = rooms?.filter((r) => r.online.length > 0).slice(0, 6) ?? [];
  return <nav aria-label={tr("Main")} className={cx("flex h-full shrink-0 flex-col border-e border-line bg-raised p-3", open ? "w-56" : "w-[62px]")}>
    <div className={cx("mb-5 flex h-9 items-center", open ? "gap-2.5 ps-1.5" : "justify-center")}><Mark />{open && <span className="flex-1 truncate font-semibold tracking-tight">{tr("Afterlight")}</span>}</div>
    <ul className="space-y-0.5">{items.map(([p, label, I, n]) => { const on = page.p === p || (p === "rooms" && page.p === "room") || (p === "ratings" && page.p === "title"); const b = <button aria-label={n ? `${label}, ${n}` : label} aria-current={on ? "page" : undefined} onClick={() => go({ p } as Page)} className={cx("relative flex h-9 w-full items-center gap-3 rounded-md px-2.5 text-sm transition-colors duration-100", on ? "bg-white/10 text-ink" : "text-soft hover:bg-white/6 hover:text-ink")}><I size={18} className={on ? "text-glow" : ""} aria-hidden />{open && <span className="flex-1 text-start">{label}</span>}{!!n && (open ? <span className="num rounded-full bg-glow px-1.5 text-xs font-semibold text-glow-ink">{n > 99 ? "99+" : n}</span> : <span className="absolute top-1.5 end-1.5 size-2 rounded-full bg-glow" />)}</button>; return <li key={p}>{open ? b : <Tip text={label} side="right">{b}</Tip>}</li>; })}</ul>
    {open && live.length > 0 && <div className="mt-7 min-h-0 flex-1 overflow-y-auto"><div className="px-2.5 pb-1.5 text-xs text-faint">{tr("People are here")}</div>{live.map((r) => <button key={r.id} onClick={() => go({ p: "room", id: r.id })} className={cx("flex h-9 w-full items-center gap-2.5 rounded-md px-2.5 text-sm hover:bg-white/6", page.p === "room" && page.id === r.id ? "text-ink" : "text-soft")}><span className={cx("size-1.5 rounded-full", r.playing ? "bg-live" : "bg-good")} /><span dir="auto" className="flex-1 truncate text-start">{r.name}</span><span className="num text-xs text-faint">{r.online.length}</span></button>)}</div>}
    <div className="mt-auto pt-3"><UpdateHint open={open} /></div>
    <div className={cx("flex items-center pt-1", !open && "flex-col")}>{open && <span className="flex min-w-0 flex-1 items-center gap-2 ps-2 text-xs text-faint"><span className={cx("size-1.5 shrink-0 rounded-full", up ? "bg-good" : "bg-live")} /><span dir="auto" className="truncate">{up ? conn?.current?.name : tr("Reconnecting")}</span></span>}<IconButton icon={open ? PanelLeftClose : PanelLeftOpen} label={open ? tr("Collapse sidebar") : tr("Expand sidebar")} side="right" onClick={() => setPrefs({ sidebar: !open })} /></div></nav>;
}
