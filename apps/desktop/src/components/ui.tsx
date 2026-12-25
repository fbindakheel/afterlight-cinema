import { ContextMenu as CM, Dialog as D, DropdownMenu as DM, Popover as P, Switch as Sw, Tabs as T, Tooltip as TT, Select as Sel } from "radix-ui";
import { Check, ChevronDown, X, type LucideIcon } from "lucide-react";
import { type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, useEffect, useState } from "react";
import { changeLang, useApp, useThumb } from "../lib/state";
import type { User } from "../lib/types";
import { languages, systemLang, tr, useLang } from "../lib/i18n";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");
type BP = ButtonHTMLAttributes<HTMLButtonElement> & { tone?: "solid" | "line" | "plain" | "danger"; size?: "sm" | "md" | "lg"; icon?: LucideIcon };
export function Button({ tone = "line", size = "md", icon: I, className, children, ...p }: BP) {
  return <button type="button" {...p} className={cx("inline-flex shrink-0 items-center justify-center gap-2 rounded-md font-medium whitespace-nowrap transition-colors duration-100 disabled:pointer-events-none disabled:opacity-45",
    size === "sm" ? "h-7 px-2.5 text-xs" : size === "lg" ? "h-11 px-5 text-base" : "h-9 px-3.5 text-sm",
    tone === "solid" && "bg-glow text-glow-ink hover:brightness-110 active:brightness-95", tone === "line" && "bg-white/8 text-ink hover:bg-white/14 active:bg-white/10",
    tone === "plain" && "text-soft hover:bg-white/8 hover:text-ink", tone === "danger" && "bg-bad/15 text-bad hover:bg-bad/25", className)}>{I && <I size={size === "lg" ? 18 : 16} aria-hidden />}{children}</button>;
}
export function IconButton({ icon: I, label, active, className, size = 18, side, ...p }: Omit<BP, "size"> & { icon: LucideIcon; label: string; active?: boolean; size?: number; side?: "top" | "bottom" | "left" | "right" }) {
  return <Tip text={label} side={side}><button type="button" aria-label={label} aria-pressed={active} {...p} className={cx("grid size-9 shrink-0 place-items-center rounded-md transition-colors duration-100 disabled:opacity-40", active ? "bg-white/14 text-ink" : "text-soft hover:bg-white/10 hover:text-ink", className)}><I size={size} aria-hidden /></button></Tip>;
}
export function Tip({ text, children, side = "top" }: { text: ReactNode; children: ReactNode; side?: "top" | "bottom" | "left" | "right" }) {
  return <TT.Root delayDuration={450}><TT.Trigger asChild>{children}</TT.Trigger><TT.Portal><TT.Content side={useLang((s) => s.rtl) ? ({ left: "right", right: "left", top: "top", bottom: "bottom" } as const)[side] : side} sideOffset={6} className="pop z-[90] max-w-72 rounded-md bg-lift px-2.5 py-1.5 text-xs text-ink shadow-xl ring-1 ring-line">{text}</TT.Content></TT.Portal></TT.Root>;
}
export function Dialog({ open, onClose, title, note, children, wide }: { open: boolean; onClose: () => void; title: string; note?: ReactNode; children: ReactNode; wide?: boolean }) {
  return <D.Root open={open} onOpenChange={(o) => !o && onClose()}><D.Portal><D.Overlay className="fixed inset-0 z-50 bg-black/70" />
    <D.Content aria-describedby={undefined} className={cx("pop fixed inset-0 z-50 m-auto flex h-fit max-h-[86vh] flex-col rounded-lg bg-raised shadow-2xl ring-1 ring-line outline-none", wide ? "w-[min(920px,94vw)]" : "w-[min(460px,94vw)]")}>
      <div className="flex items-start gap-4 px-6 pt-5 pb-1"><div className="min-w-0 flex-1"><D.Title className="text-lg font-semibold">{title}</D.Title>{note && <p className="mt-1 text-sm text-soft">{note}</p>}</div><D.Close asChild><button aria-label={tr("Close")} className="-me-2 grid size-8 place-items-center rounded-md text-soft hover:bg-white/10 hover:text-ink"><X size={17} /></button></D.Close></div>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pt-3 pb-6">{children}</div></D.Content></D.Portal></D.Root>;
}
export interface Item { label: string; icon?: LucideIcon; run?: () => void; danger?: boolean; checked?: boolean; hint?: string; disabled?: boolean; heading?: boolean; sep?: boolean }
const itemCls = (d?: boolean) => cx("flex h-8 cursor-default items-center gap-2.5 rounded-sm px-2 text-sm outline-none data-[disabled]:opacity-40 data-[highlighted]:bg-white/10", d ? "text-bad" : "text-ink");
const menuCls = "pop z-[80] max-h-[70vh] min-w-48 max-w-80 overflow-y-auto rounded-lg bg-lift p-1.5 shadow-2xl ring-1 ring-line";
const inner = (i: Item) => <>{i.checked !== undefined ? <span className="grid w-4 place-items-center">{i.checked && <Check size={15} className="text-glow" />}</span> : i.icon && <i.icon size={15} className={i.danger ? "" : "text-soft"} />}<span dir="auto" className="min-w-0 flex-1 truncate">{i.label}</span>{i.hint && <span className="text-xs text-faint">{i.hint}</span>}</>;
export function Menu({ items, children, side, align = "end", onOpenChange }: { items: Item[]; children: ReactNode; side?: "top" | "bottom"; align?: "start" | "center" | "end"; onOpenChange?: (o: boolean) => void }) {
  return <DM.Root modal={false} onOpenChange={onOpenChange}><DM.Trigger asChild>{children}</DM.Trigger><DM.Portal><DM.Content side={side} align={align} sideOffset={6} collisionPadding={10} className={menuCls}>
    {items.map((i, k) => i.sep ? <DM.Separator key={k} className="my-1.5 h-px bg-line" /> : i.heading ? <DM.Label key={k} className="px-2 pt-2 pb-1 text-xs text-faint">{i.label}</DM.Label> : <DM.Item key={k} disabled={i.disabled} onSelect={i.run} className={itemCls(i.danger)}>{inner(i)}</DM.Item>)}</DM.Content></DM.Portal></DM.Root>;
}
export function Context({ items, children }: { items: Item[]; children: ReactNode }) {
  return <CM.Root modal={false}><CM.Trigger asChild>{children}</CM.Trigger><CM.Portal><CM.Content collisionPadding={10} className={menuCls}>{items.map((i, k) => i.sep ? <CM.Separator key={k} className="my-1.5 h-px bg-line" /> : <CM.Item key={k} disabled={i.disabled} onSelect={i.run} className={itemCls(i.danger)}>{inner(i)}</CM.Item>)}</CM.Content></CM.Portal></CM.Root>;
}
export function Popover({ trigger, children, side = "top", wide, onOpenChange }: { trigger: ReactNode; children: ReactNode; side?: "top" | "bottom"; wide?: boolean; onOpenChange?: (o: boolean) => void }) {
  return <P.Root onOpenChange={onOpenChange}><P.Trigger asChild>{trigger}</P.Trigger><P.Portal><P.Content side={side} sideOffset={10} collisionPadding={12} className={cx("pop z-[70] max-h-[76vh] overflow-y-auto rounded-lg bg-lift p-4 shadow-2xl ring-1 ring-line outline-none", wide ? "w-[400px]" : "w-80")}>{children}</P.Content></P.Portal></P.Root>;
}
/** Wraps the button that finishes what a popover is for. */
export const PopClose = P.Close;
export function Tabs({ value, onChange, tabs, className }: { value: string; onChange: (v: string) => void; tabs: { id: string; label: string; count?: number }[]; className?: string }) {
  return <T.Root value={value} onValueChange={onChange}><T.List className={cx("flex gap-5", className)}>{tabs.map((t) => <T.Trigger key={t.id} value={t.id} className="relative h-10 whitespace-nowrap text-sm text-soft transition-colors hover:text-ink data-[state=active]:font-medium data-[state=active]:text-ink data-[state=active]:after:absolute data-[state=active]:after:inset-x-0 data-[state=active]:after:bottom-0 data-[state=active]:after:h-0.5 data-[state=active]:after:rounded-full data-[state=active]:after:bg-glow">{t.label}{!!t.count && " "}{!!t.count && <span className="num ms-1.5 text-xs text-faint">{t.count}</span>}</T.Trigger>)}</T.List></T.Root>;
}
export function Input({ className, ...p }: InputHTMLAttributes<HTMLInputElement>) { return <input dir="auto" spellCheck={false} {...p} className={cx("h-9 w-full min-w-0 rounded-md bg-white/6 px-3 text-sm text-ink ring-1 ring-white/10 outline-none ring-inset placeholder:text-faint focus:ring-2 focus:ring-glow", className)} />; }
export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) { return <label className="block"><span className="mb-1.5 block text-sm text-soft">{label}</span>{children}{hint && <span className="mt-1.5 block text-xs text-faint">{hint}</span>}</label>; }
export function Switch({ on, set, label }: { on: boolean; set: (v: boolean) => void; label: string }) { return <Sw.Root aria-label={label} checked={on} onCheckedChange={set} className="h-5 w-9 shrink-0 rounded-full bg-white/18 p-0.5 transition-colors duration-150 data-[state=checked]:bg-glow"><Sw.Thumb className="block size-4 rounded-full bg-white transition-transform duration-150 data-[state=checked]:translate-x-4 rtl:data-[state=checked]:-translate-x-4" /></Sw.Root>; }
export function Row({ title, note, children }: { title: string; note?: ReactNode; children: ReactNode }) { return <div className="flex min-h-14 items-center gap-6 border-b border-line py-3 last:border-0"><div className="min-w-0 flex-1"><div className="text-sm">{title}</div>{note && <div className="mt-0.5 max-w-[62ch] text-xs text-faint">{note}</div>}</div><div className="flex shrink-0 items-center gap-2">{children}</div></div>; }
/** The language of the app. "Same as Windows" follows the system. */
export function LangPick() {
  const lang = useApp((s) => s.prefs.lang), auto = languages.find((l) => l.id === systemLang())!.name;
  return <Pick label={tr("Language")} value={lang} onChange={(l) => void changeLang(l)} options={[{ id: "", label: tr("Same as Windows ({language})", { language: auto }) }, ...languages.map((l) => ({ id: l.id, label: l.name }))]} />;
}
export function Pick({ value, onChange, options, label, className }: { value: string; onChange: (v: string) => void; options: { id: string; label: string }[]; label: string; className?: string }) {
  const none = "\u0000"; // Radix reserves the empty string
  return <Sel.Root value={value || none} onValueChange={(v) => onChange(v === none ? "" : v)}><Sel.Trigger aria-label={label} className={cx("flex h-9 min-w-40 items-center justify-between gap-2 rounded-md bg-white/8 px-3 text-sm hover:bg-white/14", className)}><span className="truncate"><Sel.Value /></span><ChevronDown size={15} className="text-soft" /></Sel.Trigger><Sel.Portal><Sel.Content position="popper" sideOffset={6} className={menuCls}><Sel.Viewport>{options.map((o) => <Sel.Item key={o.id} value={o.id || none} className={itemCls()}><span className="w-4"><Sel.ItemIndicator><Check size={15} className="text-glow" /></Sel.ItemIndicator></span><Sel.ItemText>{o.label}</Sel.ItemText></Sel.Item>)}</Sel.Viewport></Sel.Content></Sel.Portal></Sel.Root>;
}
/** Local while dragging, so the control never waits for the engine. */
export function Slider({ value, set, min = 0, max = 100, step = 1, label, className, live = true }: { value: number; set: (v: number) => void; min?: number; max?: number; step?: number; label: string; className?: string; live?: boolean }) {
  const [v, setV] = useState(value); const [drag, setDrag] = useState(false);
  useEffect(() => { if (!drag) setV(value); }, [value, drag]);
  return <input type="range" aria-label={label} min={min} max={max} step={step} value={v} style={{ "--v": `${((v - min) / (max - min || 1)) * 100}%` } as React.CSSProperties} className={className}
    onPointerDown={() => setDrag(true)} onPointerUp={(e) => { setDrag(false); if (!live) set(Number(e.currentTarget.value)); }} onKeyUp={() => !live && set(v)} onChange={(e) => { const x = Number(e.target.value); setV(x); if (live) set(x); }} />;
}
export const hue = (s: string) => ([...s].reduce((a, c) => (Math.imul(a, 31) + c.codePointAt(0)!) >>> 0, 7) * 137.508) % 360;
export function Avatar({ user, size = 32, ring, dot }: { user: Pick<User, "id" | "display_name" | "avatar" | "online">; size?: number; ring?: boolean; dot?: boolean }) {
  return <span className="relative inline-block shrink-0" style={{ width: size, height: size }}>
    {user.avatar ? <img src={user.avatar} alt="" className="size-full rounded-full object-cover" /> : <span aria-hidden className="grid size-full place-items-center rounded-full font-semibold" style={{ background: `oklch(0.36 0.07 ${hue(user.id)})`, color: `oklch(0.93 0.04 ${hue(user.id)})`, fontSize: size * 0.42 }}>{[...user.display_name][0]?.toUpperCase()}</span>}
    {ring && <span className="absolute -inset-[3px] rounded-full ring-2 ring-good" />}
    {dot && <span className={cx("absolute -end-0.5 -bottom-0.5 size-2.5 rounded-full ring-2 ring-ground", user.online ? "bg-good" : "bg-[#5b5969]")} />}</span>;
}
/** The frame grabbed from the video itself; a quiet type-only plate when there is none. */
export function Art({ media, title, className, children }: { media: string | null | undefined; title: string; className?: string; children?: ReactNode }) {
  const { data, isPending } = useThumb(media);
  return <div className={cx(!className?.includes("absolute") && "relative", "overflow-hidden bg-lift", className)}>{data ? <img src={data} alt="" draggable={false} className="absolute inset-0 size-full object-cover" /> : isPending && media ? <div className="skeleton absolute inset-0 rounded-none" /> : <div dir="auto" className="absolute inset-0 grid place-items-center p-4 text-center text-sm font-medium text-faint" style={{ background: `linear-gradient(160deg, oklch(0.24 0.04 ${hue(title)}), var(--raised))` }}><span className="line-clamp-2">{title}</span></div>}{children}</div>;
}
export function Empty({ icon: I, title, note, children }: { icon: LucideIcon; title: string; note: string; children?: ReactNode }) { return <div className="flex flex-col items-start gap-1 rounded-lg border border-line px-7 py-8"><I size={22} className="mb-2 text-glow" /><div className="text-base font-medium">{title}</div><p className="max-w-[56ch] text-sm text-soft">{note}</p>{children && <div className="mt-4 flex gap-2">{children}</div>}</div>; }
export function Bar({ value, className, tone = "bg-glow" }: { value: number; className?: string; tone?: string }) { return <div className={cx("h-1 overflow-hidden rounded-full bg-white/12", className)}><div className={cx("h-full rounded-full", tone)} style={{ width: `${Math.min(100, Math.max(0, value * 100))}%` }} /></div>; }
export function PageHead({ title, children }: { title: string; children?: ReactNode }) { return <header className="flex items-center gap-4 pt-8 pb-6"><h1 className="flex-1 text-2xl font-semibold tracking-tight">{title}</h1>{children}</header>; }
export const Section = ({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) => <section className="mb-10"><div className="mb-3.5 flex items-center"><h2 className="flex-1 text-base font-medium">{title}</h2>{action}</div>{children}</section>;
/** Shrinks a picked image to a small JPEG in the browser, so originals and their metadata never leave the PC. */
export async function shrink(f: File, w: number, h: number): Promise<string> {
  const b = await createImageBitmap(f), c = document.createElement("canvas"), s = Math.max(w / b.width, h / b.height);
  const contain = w === 0; c.width = contain ? Math.min(1280, b.width) : w; c.height = contain ? Math.round(b.height * c.width / b.width) : h;
  const g = c.getContext("2d")!; if (contain) g.drawImage(b, 0, 0, c.width, c.height); else g.drawImage(b, (w - b.width * s) / 2, (h - b.height * s) / 2, b.width * s, b.height * s);
  return c.toDataURL("image/jpeg", 0.86);
}
