import { useQuery } from "@tanstack/react-query";
import { ImagePlus, Pencil, Reply, Search, SendHorizontal, SmilePlus, Timer, Trash2, X } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, rpc } from "../lib/bridge";
import { act, messagesKey, play, qc, useApp, useMe } from "../lib/state";
import { can, clock } from "../lib/format";
import { Avatar, Button, IconButton, Menu, Tip, cx, shrink } from "../components/ui";
import type { Message, Room } from "../lib/types";
import { listOf, locale, tr } from "../lib/i18n";

export const REACTIONS = ["😂", "😮", "👏", "😱", "❤️", "🔥"];
function rich(text: string, room: Room): ReactNode[] {
  const names = room.members.map((m) => m.user.username);
  return text.split(/(@[A-Za-z0-9_.-]+)/).map((p, i) => p.startsWith("@") && names.includes(p.slice(1)) ? <span key={i} className="rounded-sm bg-glow/20 px-0.5 text-glow">{p}</span> : p);
}
export function Chat({ room }: { room: Room }) {
  const me = useMe(); const [q, setQ] = useState<string | null>(null);
  const { data, isPending } = useQuery({ queryKey: messagesKey(room.id), queryFn: () => api<Message[]>("chat.list", { room: room.id }) });
  const found = useQuery({ queryKey: ["chat-search", room.id, q], queryFn: () => api<Message[]>("chat.list", { room: room.id, search: q }), enabled: !!q && q.length > 1 });
  const list = q && q.length > 1 ? found.data ?? [] : data ?? [];
  const [text, setText] = useState(""), [reply, setReply] = useState<Message | null>(null), [edit, setEdit] = useState<Message | null>(null), [stamp, setStamp] = useState<number | null>(null), [img, setImg] = useState<string | null>(null), [older, setOlder] = useState(false);
  const box = useRef<HTMLDivElement>(null), stick = useRef(true), input = useRef<HTMLTextAreaElement>(null), last = useRef(0);
  const player = useApp((s) => s.player), typing = useApp((s) => s.typing);
  const [, beat] = useState(0);
  const typers = room.members.filter((m) => m.user.id !== me && Date.now() - (typing[`${room.id}:${m.user.id}`] ?? 0) < 4000);
  useEffect(() => { if (!typers.length) return; const t = setTimeout(() => beat((x) => x + 1), 1500); return () => clearTimeout(t); });
  useLayoutEffect(() => { if (stick.current && box.current) box.current.scrollTop = box.current.scrollHeight; }, [list.length, isPending]);
  useEffect(() => { void api("chat.read", { room: room.id }).then(() => qc.invalidateQueries({ queryKey: ["rooms"] })).catch(() => {}); }, [room.id, data?.length]);
  const send = async () => {
    const t = text.trim(); if (!t && !img) return;
    const keep = { t, img, reply, stamp, edit };
    setText(""); setImg(null); setReply(null); setStamp(null); setEdit(null); stick.current = true;
    const ok = await act(() => keep.edit ? api("chat.edit", { id: keep.edit.id, text: t }) : api("chat.send", { room: room.id, text: t, reply_to: keep.reply?.id, media_time: keep.stamp, media: keep.stamp != null ? room.playback.media : null, image: keep.img }));
    if (ok === undefined) { setText(keep.t); setImg(keep.img); setReply(keep.reply); setStamp(keep.stamp); setEdit(keep.edit); } // nothing typed is ever lost
  };
  const more = async () => { setOlder(true); const first = data?.[0]; if (first) { stick.current = false; const el = box.current!, h = el.scrollHeight; const l = await act(() => api<Message[]>("chat.list", { room: room.id, before: first.created })); if (l?.length) { qc.setQueryData<Message[]>(messagesKey(room.id), (d) => [...l, ...(d ?? [])]); requestAnimationFrame(() => { el.scrollTop = el.scrollHeight - h; }); } } setOlder(false); };
  return <div className="flex h-full min-h-0 flex-col">
    {q !== null && <div className="flex items-center gap-1 border-b border-line px-3 py-2"><Search size={15} className="text-faint" /><input autoFocus aria-label={tr("Search messages")} value={q} onChange={(e) => setQ(e.target.value)} placeholder={tr("Search messages")} className="h-7 flex-1 bg-transparent px-2 text-sm outline-none" /><IconButton icon={X} label={tr("Close search")} size={15} className="size-7" onClick={() => setQ(null)} /></div>}
    <div ref={box} onScroll={(e) => { const t = e.currentTarget; stick.current = t.scrollHeight - t.scrollTop - t.clientHeight < 60; }} className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
      {!q && (data?.length ?? 0) >= 60 && <div className="mb-3 text-center"><Button size="sm" tone="plain" disabled={older} onClick={() => void more()}>{tr("Show earlier messages")}</Button></div>}
      {!isPending && !list.length && <p className="pt-2 text-sm text-faint">{q ? tr("No messages match.") : tr("Say hello. Messages stay on the host's computer.")}</p>}
      {list.map((m, i) => { const prev = list[i - 1], head = !prev || prev.author.id !== m.author.id || m.created - prev.created > 300_000 || !!m.reply_to, orig = m.reply_to ? list.find((x) => x.id === m.reply_to) : null, mine = m.author.id === me;
        return <article key={m.id} className={cx("group relative flex gap-3 rounded-md pe-1 [contain-intrinsic-size:auto_44px] [content-visibility:auto]", head ? "mt-3.5" : "mt-0.5")}>
          <div className="w-8 shrink-0">{head && <Avatar user={m.author} />}</div><div className="min-w-0 flex-1">
            {m.reply_to && <div dir="auto" className="mb-0.5 truncate border-s-2 border-line ps-2 text-xs text-faint">{orig ? `${orig.author.display_name}: ${orig.text}` : tr("An earlier message")}</div>}
            {head && <div className="flex items-baseline gap-2"><span dir="auto" className="truncate text-sm font-medium">{m.author.display_name}</span><time className="text-xs text-faint">{new Date(m.created).toLocaleTimeString(locale(), { hour: "numeric", minute: "2-digit" })}</time></div>}
            {m.text && <p dir="auto" className="selectable text-sm leading-relaxed break-words whitespace-pre-wrap text-ink/90">{m.media_time != null && <Tip text={tr("Take everyone to this moment")}><button onClick={() => void play("seek", { position: m.media_time! })} disabled={m.media !== room.playback.media || !can(room.my_role, room.perms.seek)} className="num me-1.5 rounded-sm bg-live/15 px-1.5 text-xs font-medium text-live enabled:hover:bg-live/30">{clock(m.media_time)}</button></Tip>}{rich(m.text, room)}{m.edited && <span className="ms-1.5 text-xs text-faint">{tr("edited")}</span>}</p>}
            {m.image && <img src={m.image} alt={tr("Shared by {name}", { name: m.author.display_name })} className="mt-1.5 max-h-60 max-w-full rounded-md" />}
            {m.reactions.length > 0 && <div className="mt-1.5 flex flex-wrap gap-1">{m.reactions.map((r) => <button key={r.emoji} aria-label={`${r.emoji} ${r.users.length}`} onClick={() => void act(() => api("chat.react", { id: m.id, emoji: r.emoji }))} className={cx("num flex h-6 items-center gap-1 rounded-full px-2 text-xs", r.users.includes(me) ? "bg-glow/25 ring-1 ring-glow/60" : "bg-white/8 hover:bg-white/14")}>{r.emoji} {r.users.length}</button>)}</div>}</div>
          <div className="absolute -top-3 end-0 hidden rounded-md bg-lift ring-1 ring-line group-focus-within:flex group-hover:flex"><Menu items={REACTIONS.map((e) => ({ label: e, run: () => void act(() => api("chat.react", { id: m.id, emoji: e })) }))}><button aria-label={tr("Add reaction")} className="grid size-7 place-items-center text-soft hover:text-ink"><SmilePlus size={14} /></button></Menu><button aria-label={tr("Reply")} onClick={() => { setReply(m); input.current?.focus(); }} className="grid size-7 place-items-center text-soft hover:text-ink"><Reply size={14} /></button>{mine && <button aria-label={tr("Edit")} onClick={() => { setEdit(m); setText(m.text); input.current?.focus(); }} className="grid size-7 place-items-center text-soft hover:text-ink"><Pencil size={13} /></button>}{(mine || room.my_role !== "member") && <button aria-label={tr("Delete")} onClick={() => void act(() => api("chat.remove", { id: m.id }))} className="grid size-7 place-items-center text-soft hover:text-bad"><Trash2 size={13} /></button>}</div></article>; })}</div>
    <div className="h-5 px-4 text-xs text-faint" aria-live="polite">{typers.length > 0 && (typers.length > 1 ? tr("{names} are typing", { names: listOf(typers.map((t) => t.user.display_name)) }) : tr("{name} is typing", { name: typers[0]!.user.display_name }))}</div>
    <div className="px-3 pb-3"><div className="rounded-lg bg-white/7 ring-1 ring-white/8 focus-within:ring-glow/70">
      {(reply || edit || stamp != null || img) && <div className="flex items-center gap-2 px-3 pt-2 text-xs text-soft">{img && <img src={img} alt="" className="h-10 rounded-sm" />}<span dir="auto" className="min-w-0 flex-1 truncate">{edit ? tr("Editing your message") : reply ? tr("Replying to {name}", { name: reply.author.display_name }) : ""} {stamp != null && <span className="num text-live">{tr("at {stamp}", { stamp: clock(stamp) })}</span>}</span><button aria-label={tr("Clear")} onClick={() => { setReply(null); setStamp(null); setImg(null); if (edit) { setEdit(null); setText(""); } }}><X size={14} /></button></div>}
      <textarea ref={input} dir="auto" rows={1} aria-label={tr("Message")} value={text} placeholder={tr("Message {name}", { name: room.name })} maxLength={4000} className="block max-h-32 w-full resize-none bg-transparent px-3 pt-2.5 text-sm outline-none [field-sizing:content] placeholder:text-faint"
        onChange={(e) => { setText(e.target.value); if (Date.now() - last.current > 2500) { last.current = Date.now(); void rpc("ws", { t: "typing", room: room.id }).catch(() => {}); } }} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(); } if (e.key === "Escape") { setReply(null); setEdit(null); } }} />
      <div className="flex items-center px-1.5 pb-1.5"><label className="grid size-8 cursor-default place-items-center rounded-md text-soft hover:bg-white/10 hover:text-ink" title={tr("Add a picture")}><ImagePlus size={16} /><input type="file" aria-label={tr("Add a picture")} accept="image/png,image/jpeg,image/webp" className="sr-only" onChange={async (e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) setImg(await shrink(f, 0, 0)); }} /></label>
        {player.media && <IconButton icon={Timer} label={tr("Attach the current moment")} size={16} className="size-8" active={stamp != null} onClick={() => setStamp(stamp == null ? player.position ?? 0 : null)} />}<IconButton icon={Search} label={tr("Search messages")} size={16} className="size-8" onClick={() => setQ(q === null ? "" : null)} /><span className="flex-1" /><IconButton icon={SendHorizontal} label={tr("Send")} size={16} className="size-8 text-glow" disabled={!text.trim() && !img} onClick={() => void send()} /></div></div></div></div>;
}
