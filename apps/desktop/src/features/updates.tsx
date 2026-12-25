import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle } from "lucide-react";
import { openLink, rpc } from "../lib/bridge";
import { act, useApp } from "../lib/state";
import { ago, bytes } from "../lib/format";
import { Bar, Button, Pick, Row, Section, Tip } from "../components/ui";
import { locale, tr } from "../lib/i18n";

interface Update {
  now: string; kind: "none" | "portable" | "setup" | "msi"; stage: "idle" | "checking" | "loading" | "ready"; progress: number; error: string | null; checked: number;
  found: { version: string; notes: string; date: string; size: number } | null; by_hand: "portable" | "unsigned" | "missing" | null; on_close: boolean; quiet: boolean; busy: string | null; page: string;
  news: { version: string; ok: boolean } | null; every: number; beta: boolean;
}
export const useUpdate = () => useQuery({ queryKey: ["update"], queryFn: () => rpc<Update>("update.state"), refetchInterval: 60_000 }).data;
const call = (m: string, p: object = {}) => act(() => rpc(`update.${m}`, p));

/** Release notes are plain text with light Markdown. Shown as text, never as HTML. */
function Notes({ text }: { text: string }) {
  const lines = text.replace(/\r/g, "").replace(/<!--[\s\S]*?(-->|$)/g, "").split("\n"), plain = (s: string) => s.replace(/\*\*(.+?)\*\*/g, "$1").replace(/\[(.+?)\]\(.+?\)/g, "$1").replace(/[`*]/g, "");
  return <div dir="auto" className="mt-3 max-h-64 max-w-[70ch] space-y-1 overflow-y-auto rounded-md bg-raised p-4 text-sm text-soft ring-1 ring-line">{lines.map((l, i) => { const h = /^#+\s+(.*)/.exec(l), b = /^\s*[-*]\s+(.*)/.exec(l); return h ? <p key={i} className="pt-2 font-medium text-ink first:pt-0">{plain(h[1]!)}</p> : b ? <p key={i} className="flex gap-2"><span aria-hidden>•</span><span>{plain(b[1]!)}</span></p> : l.trim() ? <p key={i}>{plain(l)}</p> : null; })}</div>;
}
const byHand = { portable: tr("This is the portable version, so replace it by hand: download the new zip and unpack it in place of this folder. Your rooms, films and settings are kept elsewhere and stay."), unsigned: tr("This build can't check signatures, so it doesn't install updates by itself. Download the new version from its page and run it over this one. Nothing of yours is lost."), missing: tr("This version has no signed installer for your copy. Download it from its page and run it over this one. Nothing of yours is lost.") };

export function Updates() {
  const u = useUpdate(), set = (p: object) => void act(() => rpc("settings.set", p)); if (!u) return null;
  const f = u.found, soft = u.busy?.startsWith("Friends");
  return <Section title={tr("Updates")} action={<Button size="sm" disabled={u.stage === "checking" || u.stage === "loading"} onClick={() => void call("check")}>{u.stage === "checking" ? tr("Looking") : tr("Check now")}</Button>}>
    {u.news && <p role="status" className="mb-4 flex items-center gap-3 text-sm"><span className={u.news.ok ? "text-good" : "text-live"}>{u.news.ok ? tr("Updated to {version}.", { version: u.news.version }) : tr("The update to {version} didn't finish. You still have {now}, and nothing was lost.", { version: u.news.version, now: u.now })}</span><button className="text-xs text-soft underline" onClick={() => void call("seen")}>{tr("OK")}</button></p>}
    {f ? <div className="mb-4"><div className="flex flex-wrap items-baseline gap-x-3"><span className="num text-base font-medium">{tr("Version {version}", { version: f.version })}</span><span className="num text-xs text-faint">{[f.date && new Date(f.date).toLocaleDateString(locale(), { dateStyle: "long" }), f.size > 0 && bytes(f.size)].filter(Boolean).join(" · ")}</span></div>
      {f.notes && <Notes text={f.notes} />}
      {u.by_hand ? <><p className="mt-3 max-w-[70ch] text-sm text-soft">{byHand[u.by_hand]}</p><Button className="mt-3" tone="solid" onClick={() => void openLink(u.page)}>{tr("Open the download page")}</Button></>
        : u.stage === "loading" ? <div className="mt-4 max-w-md"><div className="num mb-2 text-sm text-soft">{tr("Downloading, {n}%", { n: Math.round(u.progress * 100) })}</div><Bar value={u.progress} /></div>
        : u.stage === "ready" ? <><p className="mt-3 text-sm">{u.on_close ? tr("It will be installed when you close Afterlight.") : tr("Downloaded, and its signature is right.")}{u.busy && !u.on_close && <span className="text-live"> {u.busy}</span>}</p><div className="mt-3 flex flex-wrap gap-2"><Button tone="solid" disabled={!!u.busy && !soft} onClick={() => void call("install", { anyway: !!soft })}>{soft ? tr("Restart anyway") : tr("Restart and update")}</Button><Button onClick={() => void call("on_close", { on: !u.on_close })}>{u.on_close ? tr("Don't install on closing") : tr("When I close Afterlight")}</Button></div></>
        : <div className="mt-3 flex flex-wrap gap-2"><Button tone="solid" onClick={() => void call("fetch")}>{tr("Download")}</Button>{!u.quiet && <><Button onClick={() => void call("later", { days: 3 })}>{tr("Remind me in 3 days")}</Button><Button tone="plain" onClick={() => void call("skip")}>{tr("Skip this version")}</Button></>}</div>}</div>
      : <p className="mb-4 text-sm text-soft">{u.checked ? tr("You have the newest version. Checked {checked}.", { checked: ago(u.checked) }) : tr("Not checked yet.")}</p>}
    {u.error && <p role="alert" className="mb-4 text-sm text-live">{u.error}</p>}
    <Row title={tr("Look for new versions")} note={tr("Asks GitHub for the list of versions. Nothing about you, your rooms or your films is sent. Nothing is downloaded or installed until you say so.")}><Pick label={tr("Look for new versions")} value={String(u.every)} onChange={(v) => set({ update_every: Number(v) })} options={[{ id: "1", label: tr("Every day") }, { id: "7", label: tr("Every week") }, { id: "30", label: tr("Every month") }, { id: "0", label: tr("Only when I ask") }]} /></Row>
    <Row title={tr("Which versions")} note={tr("Betas come sooner and may have rough edges. You are never moved to an older version.")}><Pick label={tr("Which versions")} value={u.beta ? "beta" : "stable"} onChange={(v) => { void act(async () => { await rpc("settings.set", { update_channel: v }); await rpc("update.check"); }); }} options={[{ id: "stable", label: tr("Finished versions") }, { id: "beta", label: tr("Betas too") }]} /></Row></Section>;
}
/** One quiet line in the sidebar. It never covers anything and never comes up over a film. */
export function UpdateHint({ open }: { open: boolean }) {
  const u = useUpdate(), go = useApp((s) => s.go), text = u?.news && !u.news.ok ? tr("Update didn't finish") : u?.stage === "ready" ? (u.on_close ? "" : tr("Update ready")) : u?.found && !u.quiet ? tr("Version {version} is out", { version: u.found.version }) : ""; if (!text) return null;
  const b = <button aria-label={text} onClick={() => go({ p: "settings", tab: "about" })} className="flex h-9 w-full items-center gap-3 rounded-md px-2.5 text-sm text-glow hover:bg-white/6"><ArrowUpCircle size={18} aria-hidden />{open && <span className="truncate">{text}</span>}</button>;
  return open ? b : <Tip text={text} side="right">{b}</Tip>;
}
