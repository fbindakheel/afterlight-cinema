import { create } from "zustand";
import { onEvent, rpc } from "./bridge";
import { qc, toast, useApp } from "./state";
import type { Room } from "./types";
import { tr } from "./i18n";

/** Peer-to-peer Opus voice. The host only relays connection setup; audio never passes through it. */
interface Peer { pc: RTCPeerConnection; audio: HTMLAudioElement; meter?: AnalyserNode; polite: boolean; making: boolean; ice: RTCIceCandidateInit[] }
interface V { room: string | null; muted: boolean; deafened: boolean; speaking: Record<string, boolean>; volumes: Record<string, number>; quality: Record<string, number>; failed: Record<string, boolean>; level: number }
export const useVoice = create<V>(() => ({ room: null, muted: false, deafened: false, speaking: {}, volumes: {}, quality: {}, failed: {}, level: 0 }));

const peers = new Map<string, Peer>();
let me = "", mic: MediaStream | null = null, raw: MediaStream | null = null, ctx: AudioContext | null = null, meter: AnalyserNode | null = null, loop = 0, tick = 0, held = false, off: (() => void) | null = null;
let gain = 1, sent = 1, talkMs = 0, quietMs = 0, lastOpen = 0;
const prefs = () => useApp.getState().prefs;
const send = (v: object) => void rpc("ws", v).catch(() => {});

function level(a: AnalyserNode) { const b = new Float32Array(a.fftSize); a.getFloatTimeDomainData(b); let s = 0; for (const x of b) s += x * x; return Math.min(100, Math.sqrt(s / b.length) * 400); }
function announce() { const v = useVoice.getState(); if (v.room) send({ t: "voice", room: v.room, on: true, muted: v.muted, deafened: v.deafened }); }
export const micConstraints = (): MediaTrackConstraints => { const p = prefs(); return { deviceId: p.mic ? { exact: p.mic } : undefined, noiseSuppression: p.noise, echoCancellation: p.echo, autoGainControl: p.gain, channelCount: 1 }; };

function connect(id: string) {
  const old = peers.get(id); if (old) return old;
  const p = prefs(), ice: RTCIceServer[] = [];
  if (p.stun) ice.push({ urls: p.stun });
  if (p.turn) ice.push({ urls: p.turn, username: p.turnUser, credential: p.turnPass });
  const pc = new RTCPeerConnection({ iceServers: ice, bundlePolicy: "max-bundle" });
  const peer: Peer = { pc, audio: new Audio(), polite: me > id, making: false, ice: [] };
  peers.set(id, peer);
  const room = useVoice.getState().room!;
  const signal = (data: object) => send({ t: "signal", room, to: id, data });
  pc.onnegotiationneeded = async () => { try { peer.making = true; await pc.setLocalDescription(); signal({ sdp: pc.localDescription }); } catch { /* superseded */ } finally { peer.making = false; } };
  pc.onicecandidate = (e) => { if (e.candidate) signal({ ice: e.candidate.toJSON() }); };
  pc.onconnectionstatechange = () => {
    useVoice.setState((s) => ({ failed: { ...s.failed, [id]: pc.connectionState === "failed" } }));
    if (pc.connectionState === "failed") pc.restartIce();
  };
  pc.ontrack = (e) => {
    const st = e.streams[0]!;
    peer.audio.srcObject = st; applyOutput(id, peer); void peer.audio.play().catch(() => {});
    peer.meter = ctx!.createAnalyser(); peer.meter.fftSize = 512; ctx!.createMediaStreamSource(st).connect(peer.meter);
  };
  for (const t of mic!.getTracks()) pc.addTrack(t, mic!);
  return peer;
}
function applyOutput(id: string, p: Peer) {
  const v = useVoice.getState();
  p.audio.volume = v.deafened ? 0 : Math.min(1, (v.volumes[id] ?? 100) / 100);
  const sink = prefs().speaker; const a = p.audio as HTMLAudioElement & { setSinkId?: (s: string) => Promise<void> };
  if (sink && a.setSinkId) void a.setSinkId(sink).catch(() => {});
}
function drop(id: string) { const p = peers.get(id); if (!p) return; p.pc.close(); p.audio.srcObject = null; peers.delete(id); useVoice.setState((s) => { const x = { ...s.speaking }; delete x[id]; return { speaking: x }; }); }
async function onSignal(from: string, d: { sdp?: RTCSessionDescriptionInit; ice?: RTCIceCandidateInit }) {
  const p = connect(from), { pc } = p;
  if (d.sdp) {
    const clash = d.sdp.type === "offer" && (p.making || pc.signalingState !== "stable");
    if (clash && !p.polite) return;
    await pc.setRemoteDescription(d.sdp);
    for (const c of p.ice.splice(0)) await pc.addIceCandidate(c).catch(() => {});
    if (d.sdp.type === "offer") { await pc.setLocalDescription(); send({ t: "signal", room: useVoice.getState().room, to: from, data: { sdp: pc.localDescription } }); }
  } else if (d.ice) { if (pc.remoteDescription) await pc.addIceCandidate(d.ice).catch(() => {}); else p.ice.push(d.ice); }
}

/** Decides whether the mic transmits, who is speaking, and how far to lower the film. Runs only while in voice. */
function step() {
  const p = prefs(), v = useVoice.getState(), now = performance.now(), mine = meter ? level(meter) : 0;
  if (mine > p.vad) lastOpen = now;
  const open = !v.muted && (p.ptt ? held : now - lastOpen < 350);
  for (const t of mic?.getAudioTracks() ?? []) t.enabled = open;
  const speaking: Record<string, boolean> = { [me]: open && mine > p.vad * 0.6 };
  let others = false;
  for (const [id, x] of peers) { const s = !!x.meter && level(x.meter) > 2.5; speaking[id] = s; others ||= s; }
  const changed = Object.keys(speaking).some((k) => speaking[k] !== v.speaking[k]);
  if (changed) useVoice.setState({ speaking });
  if (Math.abs(v.level - mine) > 2) useVoice.setState({ level: mine });
  if (others && !v.deafened) { talkMs += 60; quietMs = 0; } else { quietMs += 60; if (quietMs > 250) talkMs = 0; }
  const goal = p.duck && talkMs >= p.duckMin ? p.duckTo / 100 : 1;
  const rate = 60 / Math.max(60, goal < gain ? p.duckAttack : p.duckRelease) * (1 - p.duckTo / 100 || 1);
  gain = goal < gain ? Math.max(goal, gain - rate) : Math.min(goal, gain + rate);
  if (Math.abs(gain - sent) > 0.015 || (gain !== sent && gain === goal)) { sent = gain; if (useApp.getState().player.media) void rpc("player.set", { key: "duck", value: gain }).catch(() => {}); }
  if (++tick % 50 === 0) for (const [id, x] of peers) void x.pc.getStats().then((r) => r.forEach((s: { type: string; nominated?: boolean; currentRoundTripTime?: number }) => { if (s.type === "candidate-pair" && s.nominated && s.currentRoundTripTime != null) useVoice.setState((q) => ({ quality: { ...q.quality, [id]: Math.round(s.currentRoundTripTime! * 1000) } })); }));
}
const typing = (e: KeyboardEvent) => e.target instanceof HTMLElement && /^(INPUT|TEXTAREA)$/.test(e.target.tagName);
const down = (e: KeyboardEvent) => { if (prefs().ptt && e.code === prefs().pttKey && !typing(e)) held = true; };
const up = (e: KeyboardEvent) => { if (e.code === prefs().pttKey) held = false; };
const blur = () => { held = false; };

export async function joinVoice(room: string, user: string) {
  if (useVoice.getState().room) leaveVoice();
  try { raw = await navigator.mediaDevices.getUserMedia({ audio: micConstraints() }); } catch { toast(tr("Afterlight can't use your microphone. Check Windows Settings, under Privacy, and the device chosen in Settings."), true); return; }
  me = user; ctx = new AudioContext(); meter = ctx.createAnalyser(); meter.fftSize = 512; ctx.createMediaStreamSource(raw).connect(meter);
  mic = new MediaStream(raw.getAudioTracks().map((t) => t.clone())); // gated copy; the original keeps feeding the meter
  useVoice.setState({ room, muted: false, deafened: false, speaking: {}, failed: {}, quality: {} });
  off = onEvent((e) => {
    if (e.t === "signal" && e.room === room) void onSignal(e.from, e.data).catch(() => {});
    else if (e.t === "voice" && e.room === room && e.user !== me) { if (!e.on) drop(e.user); else if (!peers.has(e.user) && me < e.user) connect(e.user); }
    else if (e.t === "link" && e.up) announce();
  });
  window.addEventListener("keydown", down); window.addEventListener("keyup", up); window.addEventListener("blur", blur);
  loop = window.setInterval(step, 60);
  announce();
  for (const m of qc.getQueryData<Room>(["room", room])?.members ?? []) if (m.in_voice && m.user.id !== me && me < m.user.id) connect(m.user.id);
}
export function leaveVoice() {
  const { room } = useVoice.getState(); if (!room) return;
  send({ t: "voice", room, on: false, muted: false, deafened: false });
  off?.(); clearInterval(loop); [...peers.keys()].forEach(drop);
  window.removeEventListener("keydown", down); window.removeEventListener("keyup", up); window.removeEventListener("blur", blur);
  for (const s of [mic, raw]) s?.getTracks().forEach((t) => t.stop());
  void ctx?.close(); mic = raw = null; ctx = null; meter = null; gain = sent = 1; talkMs = 0;
  void rpc("player.set", { key: "duck", value: 1 }).catch(() => {});
  useVoice.setState({ room: null, speaking: {}, level: 0 });
}
export const setMuted = (muted: boolean) => { useVoice.setState({ muted }); announce(); };
export const setDeafened = (deafened: boolean) => { useVoice.setState((s) => ({ deafened, muted: deafened || s.muted })); peers.forEach((p, id) => applyOutput(id, p)); announce(); };
export const setPeerVolume = (id: string, n: number) => { useVoice.setState((s) => ({ volumes: { ...s.volumes, [id]: n } })); const p = peers.get(id); if (p) applyOutput(id, p); };
/** Test hook: how many people audio is really flowing from. */
export const connectedPeers = () => [...peers.values()].filter((p) => p.pc.connectionState === "connected").length;
