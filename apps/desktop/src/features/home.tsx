import { useState } from "react";
import { CalendarPlus, Clapperboard, LogIn, Play, Plus, Tv } from "lucide-react";
import { api } from "../lib/bridge";
import { act, qc, useApp, useFriends, useHistory, useParties, useRecent, useRooms } from "../lib/state";
import { ago, clock, fullTitle, when } from "../lib/format";
import { Art, Avatar, Bar, Button, Context, Dialog, Empty, Field, Input, PageHead, Pick, Section, Switch, cx } from "../components/ui";
import { MediaBackdrop } from "../components/art";
import { Shelf } from "./ratings";
import { JoinDialog } from "./onboarding";
import type { RoomSummary } from "../lib/types";
import { listOf, tn, tr } from "../lib/i18n";

export function CreateRoom({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [name, setName] = useState(""), [description, setD] = useState(""), [temporary, setT] = useState(false), [password, setP] = useState("");
  return <Dialog open={open} onClose={onClose} title={tr("Create a room")}><form className="space-y-4" onSubmit={async (e) => { e.preventDefault(); const r = await act(() => api<{ id: string }>("room.create", { name, description, temporary, password: password || null })); if (r) { await qc.invalidateQueries({ queryKey: ["rooms"] }); onClose(); setName(""); useApp.getState().go({ p: "room", id: r.id }); } }}>
    <Field label={tr("Room name")}><Input autoFocus required maxLength={60} value={name} onChange={(e) => setName(e.target.value)} placeholder={tr("Thursday anime")} /></Field><Field label={tr("Description (optional)")}><Input maxLength={300} value={description} onChange={(e) => setD(e.target.value)} /></Field>
    <Field label={tr("Password (optional)")} hint={tr("People need this as well as an invitation.")}><Input type="password" dir="ltr" value={password} onChange={(e) => setP(e.target.value)} /></Field>
    <div className="flex items-center gap-4 py-1"><div className="flex-1 text-sm">{tr("Temporary room")}<div className="text-xs text-faint">{tr("Deleted 12 hours after it was created, once it's empty.")}</div></div><Switch label={tr("Temporary room")} on={temporary} set={setT} /></div>
    <Button type="submit" tone="solid" size="lg" className="w-full" disabled={!name.trim()}>{tr("Create room")}</Button></form></Dialog>;
}
export function RoomTile({ r }: { r: RoomSummary }) {
  const go = useApp((s) => s.go);
  return <button onClick={() => go({ p: "room", id: r.id })} className="group flex flex-col text-start">
    <div className={r.playing ? "lit rounded-lg [--lit:var(--color-live)]" : ""}>{r.artwork ? <img src={r.artwork} alt="" className="aspect-video w-full rounded-lg object-cover transition-[filter] duration-150 group-hover:brightness-110" /> : <Art media={r.now_playing_media} title={r.name} className="aspect-video w-full rounded-lg transition-[filter] duration-150 group-hover:brightness-110" />}</div>
    <div className="mt-2.5 flex items-start gap-2"><div className="min-w-0 flex-1"><div dir="auto" className="truncate font-medium">{r.name}</div><div dir="auto" className="truncate text-sm text-soft">{r.playing ? tr("Watching {title}", { title: r.now_playing ?? "" }) : r.online.length ? tr("{n} here now", { n: r.online.length }) : tn(r.member_count, "{n} member", "{n} members")}</div></div>
      {r.unread > 0 && <span className="num mt-0.5 rounded-full bg-glow px-1.5 text-xs font-semibold text-glow-ink">{r.unread}</span>}<div className="flex -space-x-2 pt-0.5">{r.online.slice(0, 4).map((u) => <Avatar key={u.id} user={u} size={24} />)}</div></div></button>;
}
export const grid = "grid grid-cols-[repeat(auto-fill,minmax(clamp(220px,13vw,330px),1fr))] gap-x-5 gap-y-7";
export function Rooms() {
  const { data, isPending } = useRooms(); const [c, setC] = useState(false), [j, setJ] = useState(false);
  return <><PageHead title={tr("My Rooms")}><Button icon={LogIn} onClick={() => setJ(true)}>{tr("Join a room")}</Button><Button tone="solid" icon={Plus} onClick={() => setC(true)}>{tr("Create room")}</Button></PageHead>
    {isPending ? <div className={grid}>{[0, 1, 2].map((i) => <div key={i} className="skeleton aspect-video" />)}</div> : data?.length ? <div className={grid}>{data.map((r) => <RoomTile key={r.id} r={r} />)}</div> : <Empty icon={Tv} title={tr("No rooms yet")} note={tr("A room is where you share files, talk and watch together. Create one, then send your friends the invitation link.")}><Button tone="solid" onClick={() => setC(true)}>{tr("Create room")}</Button><Button onClick={() => setJ(true)}>{tr("Join a room")}</Button></Empty>}
    <CreateRoom open={c} onClose={() => setC(false)} /><JoinDialog open={j} onClose={() => setJ(false)} /></>;
}
function Schedule({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { data: rooms } = useRooms(); const [room, setRoom] = useState(""), [title, setT] = useState(""), [at, setAt] = useState("");
  const id = room || rooms?.[0]?.id || "";
  return <Dialog open={open} onClose={onClose} title={tr("Schedule a watch party")}><form className="space-y-4" onSubmit={async (e) => { e.preventDefault(); if (await act(() => api("party.add", { room: id, title, at: new Date(at).getTime() }), tr("Scheduled."))) onClose(); }}><Field label={tr("What are you watching?")}><Input required value={title} onChange={(e) => setT(e.target.value)} /></Field><div className="grid grid-cols-2 gap-3"><Field label={tr("Room")}><Pick label={tr("Room")} className="w-full" value={id} onChange={setRoom} options={(rooms ?? []).map((r) => ({ id: r.id, label: r.name }))} /></Field><Field label={tr("When")}><Input required type="datetime-local" value={at} onChange={(e) => setAt(e.target.value)} /></Field></div><Button type="submit" tone="solid" size="lg" className="w-full">{tr("Schedule")}</Button></form></Dialog>;
}
export function Home() {
  const go = useApp((s) => s.go);
  const { data: rooms } = useRooms(), { data: friends } = useFriends(), { data: hist } = useHistory(), { data: recent } = useRecent(), { data: parties } = useParties();
  const [c, setC] = useState(false), [j, setJ] = useState(false), [s, setS] = useState(false);
  const live = rooms?.find((r) => r.playing) ?? rooms?.find((r) => r.online.length > 0);
  const cont = hist?.filter((h) => !h.completed && h.position > 60 && h.duration > 0).slice(0, 6) ?? [];
  // With only a couple of things in each section, they sit side by side instead of leaving most of the row empty.
  const sizes = [cont.length, rooms?.length ?? 0, recent?.length ?? 0].filter(Boolean), few = sizes.length > 1 && sizes.every((n) => n <= 3) ? (sizes.length > 2 && sizes.every((n) => n <= 2) ? "xl:grid-cols-2 min-[2100px]:grid-cols-3" : "xl:grid-cols-2") : "";
  const watching = friends?.filter((f) => f.room) ?? [];
  if (rooms && !rooms.length) return <><PageHead title={tr("Home")} /><Empty icon={Clapperboard} title={tr("Start with a room")} note={tr("Everything happens in rooms: drop a movie in, talk, and press play together.")}><Button tone="solid" onClick={() => setC(true)}>{tr("Create room")}</Button><Button onClick={() => setJ(true)}>{tr("Join a room")}</Button></Empty><CreateRoom open={c} onClose={() => setC(false)} /><JoinDialog open={j} onClose={() => setJ(false)} /></>;
  return <>
    {live ? <MediaBackdrop media={live.now_playing_media} className="lit -mx-10 mb-9 h-[clamp(320px,24vw,54vh)] [--lit:var(--color-live)]"><div className="absolute inset-x-10 bottom-9 z-10 max-w-xl"><div className="mb-3 flex items-center gap-2.5 text-sm text-soft"><span className="flex -space-x-2">{live.online.slice(0, 6).map((u) => <Avatar key={u.id} user={u} size={26} />)}</span>{live.online.length > 3 ? tr("{names} and {n} more", { names: live.online.map((u) => u.display_name).slice(0, 3).join(", "), n: live.online.length - 3 }) : listOf(live.online.map((u) => u.display_name))}</div><h1 dir="auto" className="text-[clamp(32px,2.8vw,54px)] leading-[1.06] font-semibold tracking-tight text-balance">{live.playing ? live.now_playing : live.name}</h1><p dir="auto" className="mt-2 text-base text-soft">{live.playing ? tr("Playing now in {name}", { name: live.name }) : tr("Friends are in the room")}</p><Button tone="solid" size="lg" icon={Play} className="mt-5" onClick={() => go({ p: "room", id: live.id })}>{live.playing ? tr("Join them") : tr("Enter room")}</Button></div></MediaBackdrop>
      : <PageHead title={tr("Home")}><Button icon={LogIn} onClick={() => setJ(true)}>{tr("Join a room")}</Button><Button tone="solid" icon={Plus} onClick={() => setC(true)}>{tr("Create room")}</Button></PageHead>}
    <div className="grid gap-x-12 xl:grid-cols-[minmax(0,1fr)_340px]"><div className="min-w-0"><div className={cx("grid gap-x-10", few)}>
      {cont.length > 0 && <Section title={tr("Continue watching")}><div className={grid}>{cont.map((h) => <button key={h.media} className="group text-start" onClick={() => { go({ p: "room", id: h.room }); void act(async () => { const { rpc } = await import("../lib/bridge"); await rpc("watch.open", { room: h.room }); await rpc("play", { action: "load", args: { media: h.media, position: h.position } }); useApp.setState({ watching: true }); }); }}><Art media={h.media} title={h.title} className="aspect-video rounded-lg group-hover:brightness-110"><Bar value={h.position / h.duration} className="absolute inset-x-2 bottom-2" /></Art><div dir="auto" className="mt-2.5 truncate font-medium">{fullTitle(h)}</div><div dir="auto" className="truncate text-sm text-soft">{tr("{position} left in {room_name}", { position: clock(h.duration - h.position), room_name: h.room_name })}</div></button>)}</div></Section>}
      <Section title={tr("Your rooms")} action={live && <Button tone="plain" size="sm" icon={Plus} onClick={() => setC(true)}>{tr("Create room")}</Button>}><div className={grid}>{rooms?.slice(0, 8).map((r) => <RoomTile key={r.id} r={r} />) ?? [0, 1, 2].map((i) => <div key={i} className="skeleton aspect-video" />)}</div></Section>
      {!!recent?.length && <Section title={tr("Recently shared")}><div className={grid}>{recent.slice(0, 8).map((m) => <button key={m.id} className="group text-start" onClick={() => go({ p: "room", id: m.room })}><Art media={m.id} title={m.title} className="aspect-video rounded-lg group-hover:brightness-110" /><div dir="auto" className="mt-2.5 truncate text-sm font-medium">{fullTitle(m)}</div><div className="text-sm text-faint">{ago(m.created)}</div></button>)}</div></Section>}</div></div>
      <aside><Section title={tr("Friends in rooms")}>{watching.length ? <ul className="space-y-3">{watching.map((f) => <li key={f.user.id}><button className="flex w-full items-center gap-3 text-start" onClick={() => f.room && go({ p: "room", id: f.room })}><Avatar user={f.user} dot /><span className="min-w-0"><span dir="auto" className="block truncate text-sm">{f.user.display_name}</span><span dir="auto" className="block truncate text-xs text-soft">{f.watching ? tr("Watching {watching}", { watching: f.watching }) : f.rooms.find((r) => r.id === f.room)?.name}</span></span></button></li>)}</ul> : <p className="text-sm text-faint">{tr("Nobody is in a room right now.")}</p>}</Section>
        <Section title={tr("Coming up")} action={<Button tone="plain" size="sm" icon={CalendarPlus} onClick={() => setS(true)}>{tr("Schedule")}</Button>}>{parties?.length ? <ul className="space-y-1">{parties.slice(0, 5).map((p) => <Context key={p.id} items={[{ label: tr("Cancel this watch party"), danger: true, run: () => void act(() => api("party.remove", { id: p.id })) }]}><li><button className="w-full rounded-md py-2 text-start hover:bg-white/5" onClick={() => go({ p: "room", id: p.room })}><span dir="auto" className="block truncate text-sm font-medium">{p.title}</span><span dir="auto" className="text-xs text-soft">{tr("{at} in {room_name}", { at: when(p.at), room_name: p.room_name })}</span></button></li></Context>)}</ul> : <p className="text-sm text-faint">{tr("Nothing scheduled.")}</p>}</Section></aside></div>
    <Shelf id="foryou" title={tr("Recommended for you")} kind="" /><Shelf id="trending" title={tr("Trending this week")} kind="" />
    <CreateRoom open={c} onClose={() => setC(false)} /><JoinDialog open={j} onClose={() => setJ(false)} /><Schedule open={s} onClose={() => setS(false)} /></>;
}
