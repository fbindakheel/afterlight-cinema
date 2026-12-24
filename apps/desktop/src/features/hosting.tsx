import { useApp } from "../lib/state";
import { bytes } from "../lib/format";
import { Avatar, Section, cx } from "../components/ui";
import type { Net, User, Watching } from "../lib/types";
import { heightName, howName, mbps, netText, standing } from "./watch";

export interface Upload { who: string; name: string; hash: string; height: number | null; keep: boolean; speed: number }
export interface Encoding { hash: string; height: number; gpu: boolean; speed: number; running: boolean; kbps: number; method: string | null }
export interface Host {
  running: boolean; port: number; peer_port: number | null; public_addr: string; public_hosting: boolean; people: number; reach: string;
  addresses: { addr: string; kind: string; used: boolean }[]; uploads: Upload[]; encoders: Encoding[]; max_encoders: number;
  usage: { cpu: number | null; gpu: number | null }; sent: number; up_limit: number; tailscale: { state: string; ips: string[] };
}
export interface Guest { user: User; media: string | null; film: { title: string; hash: string; height: number; kbps: number } | null; net: Net | null; watch: Watching; progress: number }

/** Never a guess: either the limit they set, or the fastest this PC was measured to send to someone outside the home. */
const room = (h: Host, friends: Guest[]) => h.up_limit ? h.up_limit * 125 : Math.max(0, ...friends.filter((g) => g.net && !["lan", "local"].includes(g.net.kind)).map((g) => g.net!.speed ?? 0));

function Friend({ g, h }: { g: Guest; h: Host }) {
  const f = g.film, small = g.watch.quality, up = h.uploads.filter((u) => u.who === g.user.id), speed = up.reduce((a, u) => a + u.speed, 0), enc = small && f ? h.encoders.find((e) => e.hash === f.hash && e.height === small) : undefined;
  const [state, tone] = f ? standing({ user: g.user, role: "member", in_room: true, in_voice: false, muted: false, deafened: false, lost: null, net: g.net, watch: g.watch, progress: g.progress, ready: g.watch.stage === "ready" ? "ready" : g.watch.stage === "downloading" ? "downloading" : g.watch.stage === "buffering" ? "buffering" : "idle" }, true) : ["Not watching", "bg-[#5b5969]"];
  const own = g.watch.how === "local", cell = (k: string, v: string) => <div className="min-w-0"><dt className="text-xs text-faint">{k}</dt><dd className="num truncate text-sm" title={v}>{v}</dd></div>;
  return <li className="py-4"><div className="flex items-center gap-3"><Avatar user={g.user} size={34} /><div className="min-w-0 flex-1"><div dir="auto" className="truncate text-sm font-medium">{g.user.display_name}</div><div className="num truncate text-xs text-soft">{netText(g.net) || "Connection not measured yet"}{g.net?.jitter != null && g.net.jitter > 30 && <span className="text-live"> · uneven</span>}{!!g.net?.drops && <span className="text-faint"> · dropped {g.net.drops === 1 ? "once" : `${g.net.drops} times`}</span>}</div></div><span className="flex items-center gap-1.5 text-xs text-soft"><span className={cx("size-1.5 rounded-full", tone)} />{state}</span></div>
    {f && g.watch.how && <dl className="mt-3 grid grid-cols-2 gap-x-6 gap-y-3 pl-[46px] sm:grid-cols-4">{cell("Picture", heightName(small ?? f.height))}{cell("Bitrate", !small ? mbps(f.kbps * 125) : enc?.kbps ? mbps(enc.kbps * 125) : "not known yet")}{cell("Going out now", own ? "nothing" : speed > 0 ? mbps(speed) : "nothing right now")}{cell("Method", own ? "Their own copy" : small ? enc?.method ?? "Smaller version" : g.watch.how === "stream" ? "Original, untouched" : howName[g.watch.how])}</dl>}</li>;
}

/** What hosting costs this PC and how each friend is getting on, measured, with nothing made up where a number is missing. */
export function Dashboard({ h, guests, me }: { h: Host; guests: Guest[]; me: string | undefined }) {
  const friends = guests.filter((g) => g.user.id !== me), total = h.uploads.reduce((a, u) => a + u.speed, 0), live = h.uploads.filter((u) => !u.keep).reduce((a, u) => a + u.speed, 0), cap = room(h, friends);
  const pct = (n: number | null) => n === null ? "not known" : `${Math.round(n)}%`, tiles: [string, string][] = [["Going out now", mbps(total)], ["For watching", mbps(live)], ["For downloads", mbps(total - live)], ["Left over", cap > 0 ? `about ${mbps(Math.max(0, cap - total))}` : "not known yet"], ["Processor", pct(h.usage.cpu)], ["Graphics card", pct(h.usage.gpu)]];
  return <><Section title="Right now"><dl className="grid max-w-2xl grid-cols-2 gap-x-8 gap-y-5 sm:grid-cols-3">{tiles.map(([k, v]) => <div key={k}><dt className="text-xs text-faint">{k}</dt><dd className={cx("num mt-1", v.startsWith("not") ? "text-sm leading-7 text-faint" : "text-lg font-medium")}>{v}</dd></div>)}</dl><p className="mt-4 text-xs text-faint">{h.sent > 0 && `${bytes(h.sent)} sent since Afterlight opened. `}What people are watching goes first, downloads wait. Limits are in <button className="text-soft underline" onClick={() => useApp.getState().go({ p: "settings", tab: "transfers" })}>Transfers</button>.</p></Section>
    <Section title="Who's connected">{!friends.length ? <p className="text-sm text-faint">Nobody else right now.</p> : <ul className="-mt-2 divide-y divide-line">{friends.map((g) => <Friend key={g.user.id} g={g} h={h} />)}</ul>}</Section>
    {h.encoders.length > 0 && <Section title="Smaller versions being made"><ul className="space-y-2">{h.encoders.map((e) => <li key={e.hash + e.height} className="flex items-center gap-4 text-sm"><span className="num w-14 font-medium">{heightName(e.height)}</span><span className="flex-1 text-soft">{e.method ?? "Starting"}{e.gpu && ", on the graphics card"}</span><span className={cx("num text-xs", e.speed > 0 && e.speed < 1.2 ? "text-live" : "text-soft")}>{e.speed > 0 ? `made at ${e.speed.toFixed(1)}× the film's speed` : "starting"}</span></li>)}</ul>{h.encoders.some((e) => e.speed > 0 && e.speed < 1.2) && <p className="mt-3 max-w-[70ch] text-sm text-live">This PC barely keeps up. Ask someone to choose the same quality as another friend, or allow fewer versions at once in Transfers.</p>}</Section>}</>;
}
