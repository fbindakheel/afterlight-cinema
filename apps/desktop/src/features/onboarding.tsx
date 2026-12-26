import { useState } from "react";
import { ArrowLeft, ArrowRight, Languages, TriangleAlert, X } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { api, rpc } from "../lib/bridge";
import type { Conn, HostUsed } from "../lib/types";
import { act, qc, useApp, useConn } from "../lib/state";
import { Button, Dialog, Field, Input, LangPick, cx } from "../components/ui";
import { tr, tx } from "../lib/i18n";
import { Codes, Qr } from "./security";

export function Mark({ size = 26 }: { size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden><defs><linearGradient id="mk" x1="0" x2="1"><stop stopColor="var(--glow)" stopOpacity="0" /><stop offset=".5" stopColor="var(--glow)" /><stop offset="1" stopColor="var(--glow)" stopOpacity="0" /></linearGradient></defs><path d="M7 20.5a9 9 0 0 1 18 0" fill="none" stroke="var(--glow)" strokeWidth="2.6" strokeLinecap="round" /><path d="M12 20.5a4 4 0 0 1 8 0Z" fill="var(--glow)" /><rect x="1" y="24" width="30" height="2" fill="url(#mk)" /></svg>;
}
function Account({ existing, submit, busy, button }: { existing?: boolean; submit: (v: { username: string; display_name: string; password: string }) => void; busy: boolean; button: string }) {
  const [display_name, setD] = useState(""), [username, setU] = useState(""), [password, setP] = useState("");
  return <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); submit({ username, display_name, password }); }}>
    {!existing && <Field label={tr("Your name")}><Input autoFocus required maxLength={40} value={display_name} onChange={(e) => setD(e.target.value)} placeholder={tr("What friends see")} /></Field>}
    <Field label={tr("Username")}><Input required autoFocus={existing} minLength={3} maxLength={24} pattern="[A-Za-z0-9_.\-]+" value={username} onChange={(e) => setU(e.target.value)} dir="ltr" /></Field>
    <Field label={tr("Password")} hint={existing ? undefined : tr("At least 8 characters. It's stored only on the host's computer, as a one-way hash.")}><Input required type="password" minLength={8} value={password} onChange={(e) => setP(e.target.value)} dir="ltr" /></Field>
    <Button type="submit" tone="solid" size="lg" className="w-full" disabled={busy}>{busy ? tr("One moment") : button}</Button></form>;
}
/** The second step of a sign-in, for accounts that have it on. */
function Second({ busy, submit }: { busy: boolean; submit: (code: string) => void }) {
  const [code, set] = useState("");
  return <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); submit(code); }}><Field label={tr("Code from your authenticator app")} hint={tr("If your phone is lost, enter one of your recovery codes.")}><Input autoFocus dir="ltr" autoComplete="one-time-code" value={code} onChange={(e) => set(e.target.value)} /></Field><Button type="submit" tone="solid" size="lg" className="w-full" disabled={busy || code.trim().length < 6}>{busy ? tr("One moment") : tr("Sign in")}</Button></form>;
}
/** Who answers at an address, for the person to compare. */
interface Knock { addr: string; fp: string; sure: boolean; code: string | null; known: { name: string; username: string; signed: boolean } | null; before: { name: string; fp: string } | null }
/** In groups of four, because nobody compares 64 letters in a row. */
export const groups = (fp: string) => fp.match(/.{1,4}/g)?.join(" ") ?? fp;
const isCode = (s: string) => /^[a-z0-9]{4}(-[a-z0-9]{4}){3}$/i.test(s.trim());
const isLink = (s: string) => /\/join\//.test(s);
export function Fingerprint({ fp }: { fp: string }) { return <div dir="ltr" className="num grid grid-cols-4 gap-x-4 gap-y-1 rounded-lg bg-white/4 p-4 text-center text-[15px] ring-1 ring-line select-text sm:grid-cols-8">{groups(fp).split(" ").map((g, i) => <span key={i}>{g}</span>)}</div>; }

/** Handles links and addresses, new hosts, known hosts and rooms with a password, in one place. */
export function JoinFlow({ onDone, given }: { onDone: () => void; given?: Clicked }) {
  const [link, setLink] = useState(given?.link ?? ""), [step, setStep] = useState<"link" | "confirm" | "account" | "password" | "second" | "waiting">("link"), [existing, setEx] = useState(false), [pw, setPw] = useState(""), [busy, setBusy] = useState(false);
  const [acc, setAcc] = useState<object>({}), [at, setAt] = useState<Knock | null>(null), [code, setCode] = useState(""), { data: conn } = useConn(), moving = conn?.current?.name;
  const done = async () => { await qc.invalidateQueries(); onDone(); };
  const go = async (extra: object = {}, to = at, room = code) => {
    setBusy(true); setAcc(extra);
    try {
      const where = to ? { addr: to.addr, fp: to.fp, code: room } : { link };
      // An account that is known here signs in where it did before, on whichever address answers.
      const back = to?.known && !to.known.signed && existing && !room && "username" in extra;
      const r = back ? await rpc<{ needs?: string; id?: string; waiting?: boolean }>("conn.login", { fp: to.fp, ...extra }) : await rpc<{ needs?: string; id?: string; waiting?: boolean }>("conn.join", { ...where, existing, room_password: pw || null, ...extra });
      if (r.needs === "two") await done(); else if (r.needs) setStep(r.needs === "second" ? "second" : "account"); else if (r.waiting) { await qc.invalidateQueries(); setStep("waiting"); } else { await done(); if (r.id) useApp.getState().go({ p: "room", id: r.id, host: qc.getQueryData<Conn>(["conn"])?.current?.fp }); }
    } catch (e) { const m = (e as Error).message; if (String((e as Error).cause).includes("needs a password")) setStep("password"); else useApp.getState().toast(m, true); } finally { setBusy(false); }
  };
  /** An address says nothing about who is there, so that comes first. A link brings its own proof. */
  const look = async () => {
    if (isLink(link) || isCode(link)) { setAt(null); return go({}, null); }
    setBusy(true); const k = await act(() => rpc<Knock>("conn.look", { text: link })); setBusy(false);
    if (!k) return;
    setAt(k); setCode(k.code ?? ""); setEx(!!k.known);
    if (k.known?.signed || (k.sure && k.code)) return go({}, k, k.code ?? "");
    setStep(k.known || k.sure ? "account" : "confirm");
  };
  const rejoin = async (h: HostUsed) => {
    if (h.signed) { setBusy(true); const r = await act(async () => { await rpc("conn.switch", { fp: h.fp }); return true; }); setBusy(false); if (r) await done(); return; }
    setAt({ addr: h.addr ?? "", fp: h.fp, sure: true, code: null, known: { name: h.name, username: h.username, signed: false }, before: null }); setCode(""); setEx(true); setStep("account");
  };
  if (step === "confirm" && at) return <div className="space-y-4 text-sm">{at.before && <div role="alert" className="flex gap-3 rounded-lg bg-bad/12 p-4 ring-1 ring-bad/40"><TriangleAlert size={18} className="mt-0.5 shrink-0 text-bad" /><div><p className="font-medium">{tr("This is a different server than last time")}</p><p className="mt-1 text-soft">{tx("At this address you used to reach {name}. If its owner didn't set it up again, somebody may be pretending to be them. Ask them before you continue.", { name: <bdi>{at.before.name}</bdi> })}</p></div></div>}
    <p>{tx("A server answers at {address}. Is it the right one?", { address: <bdi dir="ltr" className="num font-medium">{at.addr}</bdi> })}</p><p className="text-soft">{tr("Compare this fingerprint with the one its owner sees in Server Hub or sent you, by a way you trust. Your name and password are only sent after you confirm.")}</p><Fingerprint fp={at.fp} />
    <div className="flex gap-2"><Button tone={at.before ? "danger" : "solid"} size="lg" className="flex-1" onClick={() => setStep("account")}>{tr("It's the same")}</Button><Button size="lg" onClick={() => { setAt(null); setStep("link"); }}>{tr("It's different")}</Button></div></div>;
  if (step === "account") return <><p className="mb-5 text-sm text-soft">{existing ? tr("Sign in with the account you already have on this host.") : tr("This is your first time on this host, so create an account there.")}</p>
    {at && !at.code && <div className="mb-4"><Field label={tr("Room or setup code")} hint={existing ? tr("Only for a room you aren't in yet.") : tr("From your invitation. If the server is yours and new, Server Hub shows its setup code.")}><Input value={code} onChange={(e) => setCode(e.target.value)} placeholder="XXXX-XXXX-XXXX-XXXX" dir="ltr" /></Field></div>}
    <Account key={String(existing)} existing={existing} busy={busy || (!!at && !existing && !isCode(code))} button={existing ? tr("Sign in and join") : tr("Create account and join")} submit={(v) => void go(v)} /><button className="mt-4 text-sm text-soft hover:text-ink" onClick={() => setEx(!existing)}>{existing ? tr("I need a new account") : tr("I already have an account here")}</button></>;
  if (step === "second") return <Second busy={busy} submit={(second) => void go({ ...acc, second })} />;
  if (step === "waiting") return <div className="space-y-4 text-sm" role="status"><p className="text-base">{tr("You're at the door.")}</p><p className="text-soft">{tr("Someone who runs the room has to let you in. It opens here by itself, so you can close this.")}</p><Button tone="solid" onClick={onDone}>{tr("Close")}</Button></div>;
  if (step === "password") return <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); void go(acc); }}><Field label={tr("Room password")}><Input autoFocus type="password" value={pw} onChange={(e) => setPw(e.target.value)} dir="ltr" /></Field><Button type="submit" tone="solid" size="lg" className="w-full" disabled={busy || !pw}>{tr("Join room")}</Button></form>;
  if (given) return <div className="space-y-4 text-sm"><p className="text-base">{given.own ? tr("This invitation is for a room on your own PC.") : given.host ? <>{tx("Join a room in {host}?", { host: <b dir="auto" className="font-medium">{given.host}</b> })}</> : tr("Join a room on a host you haven't met before?")}</p>
    {!given.host && <p className="text-soft">{tx("Only continue if you know who sent it. Joining connects your PC to theirs at {address}, and they'll see your address, as in any direct connection.", { address: <bdi dir="ltr" className="num text-ink">{given.at}</bdi> })}</p>}{!given.here && moving && <p className="text-soft">{tr("You'll leave {name}. You can switch back at any time.", { name: moving })}</p>}
    <div className="flex gap-2 pt-1"><Button tone="solid" size="lg" className="flex-1" autoFocus disabled={busy} onClick={() => void go()}>{busy ? tr("Finding the host") : tr("Join")}</Button><Button size="lg" disabled={busy} onClick={onDone}>{tr("Not now")}</Button></div></div>;
  const used = conn?.hosts.filter((h) => !h.own && h.fp !== conn.current?.fp) ?? [];
  return <><form className="space-y-4" onSubmit={(e) => { e.preventDefault(); void look(); }}><Field label={tr("Invitation, address or room code")} hint={tr("An address looks like 100.101.102.103 or cinema.example.ts.net. Codes work once you've joined that host before.")}><Input autoFocus value={link} onChange={(e) => setLink(e.target.value)} onPaste={(e) => { const t = e.clipboardData.getData("text"); if (/[\r\n]/.test(t)) { e.preventDefault(); setLink(t); } }} placeholder="afterlight://join/…" dir="ltr" /></Field><Button type="submit" tone="solid" size="lg" className="w-full" disabled={busy || !link.trim()}>{busy ? tr("Finding the host") : tr("Continue")}</Button></form>
    {used.length > 0 && <div className="mt-7"><h2 className="mb-1 text-sm text-soft">{tr("Servers you've used")}</h2><ul className="divide-y divide-line">{used.map((h) => <li key={h.fp} className="flex items-center gap-2 py-2.5 text-sm"><div className="min-w-0 flex-1"><div dir="auto" className="truncate font-medium">{h.name}</div><div className="truncate text-xs text-faint"><bdi>{h.username}</bdi> · <bdi dir="ltr" className="num">{h.addr}</bdi></div></div><Button size="sm" disabled={busy} onClick={() => void rejoin(h)}>{h.signed ? tr("Join again") : tr("Sign in")}</Button><button aria-label={tr("Take {name} off this list", { name: h.name })} className="grid size-8 place-items-center rounded-md text-faint hover:bg-white/10 hover:text-ink" onClick={() => void act(async () => { await rpc("conn.forget", { fp: h.fp }); await qc.invalidateQueries({ queryKey: ["conn"] }); })}><X size={15} /></button></li>)}</ul></div>}</>;
}
/** The owner of a server that runs by itself can do nothing before this. */
export function OwnerTwo() {
  const [password, setP] = useState(""), [made, setMade] = useState<{ key: string; qr: string[] } | null>(null), [code, setC] = useState(""), [codes, setCodes] = useState<string[] | null>(null), [busy, setBusy] = useState(false), { data: conn } = useConn(), others = conn?.hosts.filter((h) => h.fp !== conn.current?.fp && (h.signed || h.own)) ?? [];
  const run = async (f: () => Promise<void>) => { setBusy(true); await act(f); setBusy(false); };
  const submit = () => run(async () => { if (!made) setMade(await api("two.begin", { password })); else { useApp.setState({ twoHold: true }); setCodes((await api<{ codes: string[] }>("two.confirm", { code })).codes); } });
  return <div className="lit grid h-full place-items-center overflow-y-auto bg-ground p-8"><div className="z-10 w-full max-w-[460px]"><h1 className="mb-3 text-2xl font-semibold tracking-tight">{codes ? tr("Your recovery codes") : tr("Protect the owner's account")}</h1>
    {codes ? <Codes codes={codes} onClose={() => { useApp.setState({ twoHold: false }); void qc.invalidateQueries(); }} /> : <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); void submit(); }}><p className="text-sm text-soft">{tr("You own this server, so signing in to it needs a second step: a code from a free authenticator app on your phone. Nothing else works until it's on.")}</p>
      {!made ? <Field label={tr("Your password")}><Input autoFocus type="password" dir="ltr" value={password} onChange={(e) => setP(e.target.value)} /></Field> : <><p className="text-sm text-soft">{tr("Scan this with an authenticator app, such as Google Authenticator, Microsoft Authenticator, Aegis or 2FAS.")}</p><Qr rows={made.qr} /><p className="text-xs text-faint">{tr("Can't scan it? Type this key into the app:")} <bdi dir="ltr" className="num break-all text-soft select-text">{made.key}</bdi></p><Field label={tr("Code from the app")}><Input autoFocus dir="ltr" inputMode="numeric" autoComplete="one-time-code" value={code} onChange={(e) => setC(e.target.value)} /></Field></>}
      <Button type="submit" tone="solid" size="lg" className="w-full" disabled={busy || (made ? code.trim().length < 6 : !password)}>{busy ? tr("One moment") : tr("Continue")}</Button>{others[0] && <button type="button" className="text-sm text-soft hover:text-ink" onClick={() => void act(() => rpc("conn.switch", { fp: others[0]!.fp }))}>{tr("Back to {name}", { name: others[0].name })}</button>}</form>}</div></div>;
}
/** An invitation that was clicked in a browser or a chat. It asks before anything is contacted. */
interface Clicked { n: number; link: string; host: string | null; known: boolean; own: boolean; here: boolean; at: string; bad?: boolean }
let answered = 0;
export function ClickedInvite() {
  const { data } = useQuery({ queryKey: ["invite"], queryFn: async () => { const c = await rpc<Clicked | null>("invite.waiting"); return c && c.n > answered ? c : null; } });
  // Numbered, because a look already on its way may still bring this one back, and a new one may have been clicked meanwhile.
  const close = (n: number) => { answered = Math.max(answered, n); qc.setQueryData<Clicked | null>(["invite"], (c) => (c && c.n > n ? c : null)); void rpc("invite.dismiss", { n }); };
  if (!data?.link && !data?.bad) return null;
  return <Dialog open onClose={() => close(data.n)} title={data.bad ? tr("That invitation doesn't work") : tr("You're invited")}>{data.bad ? <div className="space-y-4 text-sm"><p className="text-soft">{tr("The link is damaged or incomplete, so nothing was opened. Ask your friend to copy it again.")}</p><Button tone="solid" onClick={() => close(data.n)}>{tr("Close")}</Button></div> : <JoinFlow key={data.n} given={data} onDone={() => close(data.n)} />}</Dialog>;
}
export function JoinDialog({ open, onClose }: { open: boolean; onClose: () => void }) { return <Dialog open={open} onClose={onClose} title={tr("Join a room")}>{open && <JoinFlow onDone={onClose} />}</Dialog>; }

export function Onboarding() {
  const [mode, setMode] = useState<"" | "host" | "join" | "back">(""), [busy, setBusy] = useState(false);
  const { data } = useConn();
  const [fp, setFp] = useState(""), [back, setBack] = useState<object | null>(null);
  const login = async (v: object) => { setBusy(true); const r = await act(() => rpc<{ needs?: string }>("conn.login", { fp, ...v })); if (r?.needs) setBack(v); setBusy(false); };
  const hosts = data?.hosts ?? [];
  const choice = (id: "host" | "join", t: string, n: string) => <button key={id} onClick={() => setMode(id)} className="group flex w-full items-center gap-5 border-t border-line py-5 text-start last:border-b"><span className="flex-1"><span className="block text-lg font-medium">{t}</span><span className="mt-1 block max-w-[46ch] text-sm text-soft">{n}</span></span><ArrowRight size={20} className="text-faint transition-transform duration-150 group-hover:translate-x-1 rtl:group-hover:-translate-x-1 group-hover:text-glow" /></button>;
  return <div className="lit grid h-full place-items-center overflow-y-auto bg-ground p-8"><div className="z-10 w-full max-w-[460px]">
    <div className="mb-9 flex items-center gap-3"><Mark size={34} /><span className="text-lg font-semibold tracking-tight">{tr("Afterlight Cinema")}</span></div>
    {mode === "" && <div className="pop"><h1 className="mb-7 text-3xl leading-tight font-semibold tracking-tight text-balance">{tr("Movie night, in your own private room.")}</h1>
      {choice("host", tr("Host from this PC"), tr("Your computer keeps the rooms, for free. Friends can join while Afterlight is open here."))}{choice("join", tr("Join a friend"), tr("Paste their invitation, or type the address of their server."))}
      {hosts.length > 0 && <button className="mt-6 text-sm text-soft hover:text-ink" onClick={() => { setFp(hosts[0]!.fp); setMode("back"); }}>{tr("Sign back in to a host")}</button>}
      <div className="mt-9 flex items-center gap-3 text-sm text-faint"><Languages size={16} aria-hidden /><LangPick /></div></div>}
    {mode !== "" && <div className="pop"><button onClick={() => { setMode(""); setBack(null); }} className="mb-5 inline-flex items-center gap-1.5 text-sm text-soft hover:text-ink"><ArrowLeft size={15} />{tr("Back")}</button>
      {mode === "host" && <><h1 className="mb-5 text-2xl font-semibold tracking-tight">{tr("Set up your account")}</h1><Account busy={busy} button={tr("Start hosting")} submit={async (v) => { setBusy(true); await act(() => rpc("conn.host", v)); setBusy(false); }} /><p className="mt-4 text-xs text-faint">{tr("Your PC stays closed to others until you choose who can reach it, in the next step.")}</p></>}
      {mode === "join" && <><h1 className="mb-5 text-2xl font-semibold tracking-tight">{tr("Join a friend")}</h1><JoinFlow onDone={() => {}} /></>}
      {mode === "back" && <><h1 className="mb-5 text-2xl font-semibold tracking-tight">{tr("Welcome back")}</h1><div className="mb-5 space-y-1">{hosts.map((h) => <button key={h.fp} onClick={() => setFp(h.fp)} className={cx("flex w-full justify-between rounded-md px-3 py-2.5 text-sm", fp === h.fp ? "bg-white/12" : "text-soft hover:bg-white/6")}><span dir="auto">{h.name}</span><span className="text-faint">{h.username}</span></button>)}</div>{back ? <Second busy={busy} submit={(second) => void login({ ...back, second })} /> : <Account key={fp} existing busy={busy} button={tr("Sign in")} submit={(v) => void login(v)} />}</>}
    </div>}</div></div>;
}
