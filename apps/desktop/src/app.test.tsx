import { QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Tooltip } from "radix-ui";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { clock, bestSub, fullTitle, span, can } from "./lib/format";
import type { Media, Room } from "./lib/types";

const calls: { m: string; p: Record<string, unknown> }[] = [];
let answer: (m: string, p: Record<string, unknown>) => unknown = () => ({});
let fire: (e: object) => void = () => {};
beforeAll(() => {
  vi.stubGlobal("fetch", async (u: string, o: { body: string }) => { let m = u.replace("/rpc/", ""), p = JSON.parse(o.body) as Record<string, unknown>; if (m === "api") { m = p.method as string; p = (p.params ?? {}) as Record<string, unknown>; } calls.push({ m, p }); try { return { ok: true, json: async () => answer(m, p) ?? null }; } catch (e) { return { ok: false, json: async () => ({ error: (e as Error).message }) }; } });
  vi.stubGlobal("EventSource", class { set onmessage(f: (m: { data: string }) => void) { fire = (e) => f({ data: JSON.stringify(e) }); } });
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  Element.prototype.scrollIntoView = () => {}; Element.prototype.hasPointerCapture = () => false;
  Object.defineProperty(Element.prototype, "clientHeight", { value: 800 }); Object.defineProperty(Element.prototype, "clientWidth", { value: 1200 });
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", { get(this: HTMLElement) { return this.className.includes?.("overflow-y-auto") ? 800 : 100; } }); Object.defineProperty(HTMLElement.prototype, "offsetWidth", { value: 1200 });
});
const user = (id: string, n: string) => ({ id, username: n.toLowerCase(), display_name: n, avatar: null, status: "", online: true });
const film: Media = { id: "m1", room: "r1", hash: "h1", size: 4_200_000_000, name: "Film.mkv", kind: "video", title: "رحلة الملح", season: null, episode: null, year: 2021, uploader: "u1", created: Date.now(), online_sources: ["u1"], all_sources: ["u1"], subs: [{ id: "s1", lang: "ar", format: "srt", origin: "translated", detail: "", flagged: 3, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null }, { id: "s2", lang: "ar", format: "ass", origin: "embedded", detail: "", flagged: 0, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null }, { id: "s3", lang: "en", format: "srt", origin: "asr", detail: "", flagged: 0, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null }], info: { duration: 7000, width: 3840, height: 2160, vcodec: "hevc", acodec: "eac3", hdr: "HDR10", audio: [], text: [], chapters: 0 }, intro: null, credits: null, rating: null, my_rating: null };
const room = (o: Partial<Room> = {}): Room => ({ id: "r1", name: "Thursday", description: "", artwork: null, temporary: false, has_password: false, member_limit: 20, autoplay: true, smart_pause: true, pause_on_leave: false, my_role: "member", queue: [], server_time: 0, perms: { upload: "member", download: "member", play: "member", pause: "member", seek: "member", queue: "member", delete_media: "moderator", invite: "member", manage: "moderator", voice: "member" }, members: [{ user: user("u1", "Layla"), role: "owner", ready: "ready", progress: 1, in_room: true, in_voice: false, muted: false, deafened: false }, { user: user("u2", "Omar"), role: "member", ready: "buffering", progress: 1, in_room: true, in_voice: false, muted: false, deafened: false }], playback: { media: null, position: 0, paused: true, speed: 1, at: 0, rev: 1, host: "u1", holding: [] }, ...o });
let r: Room, m: Media, signedIn: boolean;
beforeEach(() => { calls.length = 0; r = room(); m = film; signedIn = true; answer = (q) => ({ "subs.sync.list": [], "subs.local": [], "cat.shelf": { items: [], more: false, notes: [] }, "cat.status": { tmdb: false }, "cat.media": { card: null, options: [], asked: false }, "media.frame": null, "conn.status": { current: signedIn ? { fp: "f", name: "Layla's cinema", user: "u2", username: "omar", own: false, up: true, rtt: 5 } : null, hosts: [] }, "settings.get": { settings: { ui: { setup: true } } }, "subs.jobs": [], "room.list": [{ id: "r1", name: "Thursday", description: "", artwork: null, temporary: false, member_count: 2, online: [], unread: 3, now_playing: null, now_playing_media: null, playing: false }], "room.get": r, "watch.open": r, "media.list": [m], "chat.list": [], "dl.list": { items: [], dir: "D:\\Films", free: 9e11 }, "local.files": [], "share.list": [], "friends": [], "party.list": [], "history.list": [], "media.recent": [], "player.tracks": { tracks: [], chapters: [] }, "media.thumb": null } as Record<string, unknown>)[q] ?? {}; });
afterEach(async () => { cleanup(); const s = await import("./lib/state"); s.qc.clear(); s.useApp.setState({ page: { p: "home" }, watching: false, up: false, toasts: [], player: { media: null }, prefs: s.defaults }); });
async function start() { const [{ App }, s] = await Promise.all([import("./main"), import("./lib/state")]); s.startEvents(); render(<QueryClientProvider client={s.qc}><Tooltip.Provider><App /></Tooltip.Provider></QueryClientProvider>); return s; }
async function open() { const s = await start(); await userEvent.click(await screen.findByRole("button", { name: /My Rooms, 3/ })); await userEvent.click(await screen.findByText("3 members", { exact: false }).catch(() => screen.findByText("2 members"))); await screen.findByRole("heading", { name: "رحلة الملح" }).catch((e: Error) => { throw new Error("TEXT " + document.body.textContent + calls.map((c) => c.m).join() + e.message.slice(0, 80)); }); return s; }

describe("formatting", () => {
  it("reads naturally", () => { expect(clock(3725)).toBe("1:02:05"); expect(clock(65)).toBe("1:05"); expect(span(5400)).toBe("1 h 30 min"); expect(fullTitle({ title: "A", season: 2, episode: 5 })).toBe("A · S2 E5"); });
  it("prefers the file's own subtitles over machine translation", () => { expect(bestSub(film, "ar")?.id).toBe("s2"); expect(bestSub(film, "fr")).toBeUndefined(); });
  it("ranks roles", () => { expect(can("member", "moderator")).toBe(false); expect(can("owner", "moderator")).toBe(true); });
});
describe("app", () => {
  it("asks for an account when a link is from a new host", async () => {
    signedIn = false; const base = answer; answer = (q, p) => (q === "conn.join" ? (p.username ? { id: "r1" } : { needs: "account" }) : base(q, p));
    await start(); await userEvent.click(await screen.findByText("Join a friend")); await userEvent.type(screen.getByLabelText(/Invitation link/), "afterlight://join/abc"); await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await userEvent.type(await screen.findByLabelText("Your name"), "Omar"); await userEvent.type(screen.getByLabelText("Username"), "omar"); await userEvent.type(screen.getByLabelText(/Password/), "long enough"); await userEvent.click(screen.getByRole("button", { name: "Create account and join" }));
    await waitFor(() => expect(calls.filter((c) => c.m === "conn.join").at(-1)?.p).toMatchObject({ link: "afterlight://join/abc", username: "omar", existing: false }));
  });
  it("creates a room", async () => { const base = answer; answer = (q, p) => (q === "room.create" ? { id: "r1" } : base(q, p)); await start(); await userEvent.click((await screen.findAllByRole("button", { name: "Create room" }))[0]!); await userEvent.type(screen.getByLabelText("Room name"), "عائلة"); await userEvent.click(screen.getAllByRole("button", { name: "Create room" }).at(-1)!); await waitFor(() => expect(calls.find((c) => c.m === "room.create")?.p.name).toBe("عائلة")); await screen.findByRole("heading", { name: "رحلة الملح" }); });
  it("shows media facts, Arabic titles with their own direction, and starts playback for everyone", async () => { await open(); const h = screen.getByRole("heading", { name: "رحلة الملح" }); expect(h.getAttribute("dir")).toBe("auto"); for (const t of ["4K", "HDR10", "HEVC", "4.2 GB"]) expect(screen.getByText(t)).toBeTruthy(); await userEvent.click(screen.getByRole("button", { name: /for everyone/ })); await waitFor(() => expect(calls.find((c) => c.m === "play")?.p).toEqual({ action: "load", args: { media: "m1" } })); });
  it("says who to wait for when a file is unavailable", async () => { m = { ...film, online_sources: [] }; await open(); expect(screen.getByText(/Unavailable until Layla is online/)).toBeTruthy(); expect((screen.getByRole("button", { name: "Download original" }) as HTMLButtonElement).disabled).toBe(true); });
  it("respects permissions", async () => { r = room({ perms: { ...room().perms, play: "moderator", upload: "owner" } }); await open(); expect(screen.queryByRole("button", { name: /for everyone/ })).toBeNull(); expect(screen.queryByRole("button", { name: "Share files" })).toBeNull(); });
  it("asks for this PC's basics once, then opens the app", async () => {
    const base = answer; answer = (q, p) => q === "settings.get" ? { settings: { ui: {}, asr_model: "x" }, download_dir: "C:/Films", data_dir: "" } : q === "ai.status" ? { models: [], installs: {} } : q === "host.status" ? { running: true, reach: "lan" } : base(q, p);
    const { App } = await import("./main"); const { qc, useApp, defaults } = await import("./lib/state"); qc.clear(); useApp.setState({ up: true, prefs: defaults, page: { p: "home" }, watching: false });
    render(<QueryClientProvider client={qc}><Tooltip.Provider><App /></Tooltip.Provider></QueryClientProvider>);
    expect(await screen.findByText("C:/Films")).toBeTruthy(); expect(await screen.findByText("Home network only")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Done" })); await waitFor(() => expect(screen.queryByText("Set up this PC")).toBeNull()); expect(useApp.getState().prefs.setup).toBe(true);
  });
  it("shows a failure in plain words and keeps the message", async () => { const base = answer; answer = (q, p) => { if (q === "chat.send") throw new Error("The host isn't responding."); return base(q, p); }; await open(); const box = screen.getByLabelText("Message"); await userEvent.type(box, "hello{Enter}"); expect(await screen.findByText("The host isn't responding.")).toBeTruthy(); expect((box as HTMLTextAreaElement).value).toBe("hello"); });
  it("follows the room into the player; keys and personal settings work", async () => {
    const s = await open(); const pb = { ...r.playback, media: "m1", paused: false, rev: 2, at: Date.now() - 5000 }; r = { ...r, playback: pb };
    act(() => { fire({ t: "playback", room: "r1", playback: pb }); fire({ t: "player", media: "m1", position: 100, duration: 7000, paused: false, ready: true, buffering: false, drift: 0.01, at: Date.now() }); });
    await screen.findByRole("button", { name: "Pause" }); expect(screen.getByText("1 of 2 ready")).toBeTruthy();
    await userEvent.keyboard(" "); await waitFor(() => expect(calls.some((c) => c.m === "play" && c.p.action === "pause")).toBe(true));
    await userEvent.keyboard("{ArrowRight}"); await waitFor(() => { const sk = calls.find((c) => c.m === "play" && c.p.action === "seek"); expect((sk?.p.args as { position: number } | undefined)?.position).toBeGreaterThan(109); });
    await waitFor(() => expect(calls.find((c) => c.m === "player.subs")?.p).toMatchObject({ primary: { id: "s2" }, secondary: null }));
    act(() => s.useApp.getState().setPrefs({ subs: "ar+en" })); await waitFor(() => expect(calls.filter((c) => c.m === "player.subs").at(-1)?.p).toMatchObject({ primary: { id: "s2" }, secondary: { id: "s3" } }));
    expect(calls.some((c) => c.m === "play" && ["aid", "sid", "volume"].includes(String(c.p.action)))).toBe(false);
  });
});
