import { skipAt } from "./lib/skip";
import { demand, netText, standing } from "./features/watch";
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
const film: Media = { id: "m1", room: "r1", hash: "h1", size: 4_200_000_000, name: "Film.mkv", kind: "video", title: "رحلة الملح", season: null, episode: null, year: 2021, uploader: "u1", created: Date.now(), online_sources: ["u1"], all_sources: ["u1"], subs: [{ id: "s1", lang: "ar", format: "srt", origin: "translated", detail: "", flagged: 3, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null, part: null }, { id: "s2", lang: "ar", format: "ass", origin: "embedded", detail: "", flagged: 0, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null, part: null }, { id: "s3", lang: "en", format: "srt", origin: "asr", detail: "", flagged: 0, cues: 90, by: "", rev: 1, pieces: [], shift: 0, confidence: null, part: null }], info: { duration: 7000, width: 3840, height: 2160, vcodec: "hevc", acodec: "eac3", hdr: "HDR10", audio: [], text: [], chapters: 0 }, intro: null, credits: null, marks: { intro_sure: null, credits_sure: null, credits_end: null, intro_by_hand: false, credits_by_hand: false }, rating: null, my_rating: null };
// No "rules" here, as from a host that hasn't been updated: the app fills them in.
const room = (o: Partial<Room> = {}): Room => ({ id: "r1", name: "Thursday", description: "", artwork: null, temporary: false, has_password: false, ask: false, member_limit: 20, autoplay: true, smart_pause: true, pause_on_leave: false, my_role: "member", queue: [], server_time: 0, perms: { upload: "member", download: "member", play: "member", pause: "member", seek: "member", queue: "member", delete_media: "moderator", invite: "member", manage: "moderator", voice: "member" }, members: [{ user: user("u1", "Layla"), role: "owner", ready: "ready", progress: 1, in_room: true, in_voice: false, muted: false, deafened: false, watch: { how: null, stage: "", speed: 0, eta: null }, lost: null, net: null }, { user: user("u2", "Omar"), role: "member", ready: "buffering", progress: 1, in_room: true, in_voice: false, muted: false, deafened: false, watch: { how: null, stage: "", speed: 0, eta: null }, lost: null, net: null }], playback: { media: null, position: 0, paused: true, speed: 1, at: 0, rev: 1, host: "u1", holding: [], lobby: false, starters: [], by_hand: false }, ...o } as Room);
let r: Room, m: Media, signedIn: boolean;
beforeEach(() => { calls.length = 0; r = room(); m = film; signedIn = true; answer = (q) => ({ "subs.sync.list": [], "subs.local": [], "cat.shelf": { items: [], more: false, notes: [] }, "cat.status": { tmdb: false }, "cat.media": { card: null, options: [], asked: false }, "media.frame": null, "conn.status": { current: signedIn ? { fp: "f", name: "Layla's cinema", user: "u2", username: "omar", own: false, up: true, rtt: 5 } : null, hosts: [] }, "settings.get": { settings: { ui: { setup: true } } }, "subs.jobs": [], "room.list": [{ id: "r1", name: "Thursday", description: "", artwork: null, temporary: false, member_count: 2, online: [], unread: 3, now_playing: null, now_playing_media: null, playing: false }], "room.get": r, "watch.open": r, "media.list": [m], "chat.list": [], "dl.list": { items: [], dir: "D:\\Films", free: 9e11 }, "local.files": [], "library.list": [], "watch.state": { media: null }, "dl.asks": [], "net.now": { net: { kind: "" }, tailscale: { state: "missing" } }, "share.list": [], "friends": [], "party.list": [], "history.list": [], "media.recent": [], "player.tracks": { tracks: [], chapters: [] }, "media.thumb": null } as Record<string, unknown>)[q] ?? {}; });
afterEach(async () => { cleanup(); const s = await import("./lib/state"); s.qc.clear(); s.useApp.setState({ page: { p: "home" }, watching: false, up: false, toasts: [], player: { media: null }, watch: { media: null }, solo: null, prefs: s.defaults }); });
async function start() { const [{ App }, s] = await Promise.all([import("./app"), import("./lib/state")]); s.startEvents(); render(<QueryClientProvider client={s.qc}><Tooltip.Provider><App /></Tooltip.Provider></QueryClientProvider>); return s; }
async function open() { const s = await start(); await userEvent.click(await screen.findByRole("button", { name: /My Rooms, 3/ })); await userEvent.click(await screen.findByText("3 members", { exact: false }).catch(() => screen.findByText("2 members"))); await screen.findByRole("heading", { name: "رحلة الملح" }).catch((e: Error) => { throw new Error("TEXT " + document.body.textContent + calls.map((c) => c.m).join() + e.message.slice(0, 80)); }); return s; }

describe("formatting", () => {
  it("reads naturally", () => { expect(clock(3725)).toBe("1:02:05"); expect(clock(65)).toBe("1:05"); expect(span(5400)).toBe("1 h 30 min"); expect(fullTitle({ title: "A", season: 2, episode: 5 })).toBe("A · S2 E5"); });
  it("prefers the file's own subtitles over machine translation", () => { expect(bestSub(film, "ar")?.id).toBe("s2"); expect(bestSub(film, "fr")).toBeUndefined(); });
  it("offers to skip only at the right moment, and admits when it isn't sure", () => {
    const x: Media = { ...film, intro: [60, 150], credits: 1300 }, at = (v: Media, t: number, next = false) => skipAt(v, t, next)?.label, k = film.marks;
    expect(at(x, 59)).toBeUndefined(); expect(skipAt(x, 60, false)).toEqual({ label: "Skip intro", to: 150 }); expect(at(x, 149.5)).toBeUndefined();
    expect(at({ ...x, marks: { ...k, intro_sure: 62 } }, 70)).toBe("Skip intro?"); expect(at({ ...x, marks: { ...k, intro_sure: 82 } }, 70)).toBe("Skip intro"); expect(at({ ...x, marks: { ...k, intro_sure: 62, intro_by_hand: true } }, 70)).toBe("Skip intro");
    expect(at(x, 1310)).toBeUndefined(); expect(skipAt(x, 1310, true)).toEqual({ label: "Next episode", to: null });
    const after = { ...x, marks: { ...k, credits_end: 1380, credits_sure: 90 } }; expect(skipAt(after, 1310, true)).toEqual({ label: "Skip credits", to: 1380 }); expect(at(after, 1390, true)).toBeUndefined();
    expect(at({ ...x, marks: undefined } as unknown as Media, 70)).toBe("Skip intro");
  });
  it("ranks roles", () => { expect(can("member", "moderator")).toBe(false); expect(can("owner", "moderator")).toBe(true); });
});
const net = (kind: string, speed: number | null) => ({ kind, rtt: 18, jitter: 2, speed, drops: 0, at: 0 });
describe("watching together", () => {
  const [a, b] = room().members as [Room["members"][0], Room["members"][0]];
  it("says how each person is getting on", () => {
    const st = (o: object) => standing({ ...b, ...o })[0];
    expect(st({ watch: { how: null, stage: "choosing", speed: 0, eta: null }, ready: "idle" })).toBe("Choosing how to watch");
    expect(st({ watch: { how: "download", stage: "downloading", speed: 1, eta: 1 }, ready: "downloading", progress: 0.414 })).toBe("Downloading 41%");
    expect(st({ in_room: false, lost: Date.now() - 5000 })).toBe("Reconnecting"); expect(st({ in_room: false, lost: Date.now() - 90_000 })).toBe("Disconnected");
    expect(standing({ ...a, ready: "ready" }, true)[0]).toBe("Watching");
  });
  it("shows only measured values", () => { expect(netText(net("tailscale-direct", 65e6 / 8))).toBe("Tailscale, direct · 18 ms · 65 Mbps"); expect(netText(net("lan", null))).toBe("Home network · 18 ms"); expect(netText(null)).toBe(""); });
  it("adds up what the host has to send, leaving out home and own copies", () => {
    const r2 = room({ members: [a, { ...b, net: net("public", 5e6), watch: { ...b.watch, how: "stream" } }, { ...b, net: net("lan", 9e7), watch: { ...b.watch, how: "stream" } }, { ...b, net: net("public", 2e6), watch: { ...b.watch, how: "local" } }] });
    expect(demand(r2, film)).toEqual({ need: film.size / 7000, best: 5e6, streams: 1 }); expect(demand(room(), film)).toBeNull();
  });
});
describe("app", () => {
  it("doesn't ask again about an invitation that was answered while the list was being refreshed", async () => {
    const link = { n: 1, link: "afterlight://join/abc", host: "Layla's cinema", known: true, own: false, here: true, at: "" }, usual = answer; let waiting: object | null = link, late: (() => void) | undefined;
    answer = (q, p) => { if (q === "invite.dismiss") { waiting = null; return {}; } if (q !== "invite.waiting") return usual(q, p); const now = waiting; return late === undefined ? now : new Promise((done) => { late = () => done(now); }); };
    await start(); await screen.findByText("You're invited"); late = () => {}; await act(async () => fire({ t: "invite" })); await waitFor(() => expect(calls.filter((c) => c.m === "invite.waiting").length).toBeGreaterThan(1));
    await userEvent.click(screen.getByRole("button", { name: "Not now" })); await act(async () => { late!(); await new Promise((d) => setTimeout(d, 30)); });
    expect(screen.queryByText("You're invited")).toBeNull(); expect(calls.find((c) => c.m === "invite.dismiss")?.p).toEqual({ n: 1 });
    waiting = { ...link, n: 2 }; late = undefined; await act(async () => fire({ t: "invite" })); await screen.findByText("You're invited");
  });
  it("asks for the second step, and says so when someone has to be let in", async () => {
    signedIn = false; const base = answer; answer = (q, p) => (q === "conn.join" ? (!p.username ? { needs: "account" } : p.second !== "123456" ? { needs: "second" } : { waiting: true }) : base(q, p));
    await start(); await userEvent.click(await screen.findByText("Join a friend")); await userEvent.type(screen.getByLabelText(/Invitation, address/), "afterlight://join/abc"); await userEvent.click(screen.getByRole("button", { name: "Continue" })); await userEvent.click(await screen.findByText("I already have an account here"));
    await userEvent.type(screen.getByLabelText("Username"), "omar"); await userEvent.type(screen.getByLabelText(/Password/), "long enough"); await userEvent.click(screen.getByRole("button", { name: "Sign in and join" })); await userEvent.type(await screen.findByLabelText(/Code from your authenticator app/), "123456"); await userEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByText("You're at the door.")).toBeTruthy(); expect(calls.filter((c) => c.m === "conn.join").at(-1)?.p).toMatchObject({ username: "omar", password: "long enough", second: "123456" });
  });
  it("lets people in only when someone who runs the room says so", async () => {
    r = room({ my_role: "owner", ask: true }); const base = answer; answer = (q, p) => (q === "room.knocks" ? [{ user: user("u9", "Noor"), at: Date.now() }] : base(q, p)); await open();
    await userEvent.click(await screen.findByRole("button", { name: "Let in" })); expect(calls.find((c) => c.m === "room.admit")?.p).toEqual({ room: "r1", user: "u9", yes: true });
  });
  it("asks for an account when a link is from a new host", async () => {
    signedIn = false; const base = answer; answer = (q, p) => (q === "conn.join" ? (p.username ? { id: "r1" } : { needs: "account" }) : base(q, p));
    await start(); await userEvent.click(await screen.findByText("Join a friend")); await userEvent.type(screen.getByLabelText(/Invitation, address/), "afterlight://join/abc"); await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await userEvent.type(await screen.findByLabelText("Your name"), "Omar"); await userEvent.type(screen.getByLabelText("Username"), "omar"); await userEvent.type(screen.getByLabelText(/Password/), "long enough"); await userEvent.click(screen.getByRole("button", { name: "Create account and join" }));
    await waitFor(() => expect(calls.filter((c) => c.m === "conn.join").at(-1)?.p).toMatchObject({ link: "afterlight://join/abc", username: "omar", existing: false }));
  });
  it("creates a room", async () => { const base = answer; answer = (q, p) => (q === "room.create" ? { id: "r1" } : base(q, p)); await start(); await userEvent.click((await screen.findAllByRole("button", { name: "Create room" }))[0]!); await userEvent.type(screen.getByLabelText("Room name"), "عائلة"); await userEvent.click(screen.getAllByRole("button", { name: "Create room" }).at(-1)!); await waitFor(() => expect(calls.find((c) => c.m === "room.create")?.p.name).toBe("عائلة")); await screen.findByRole("heading", { name: "رحلة الملح" }); });
  it("shows media facts, Arabic titles with their own direction, and starts playback for everyone", async () => { await open(); const h = screen.getByRole("heading", { name: "رحلة الملح" }); expect(h.getAttribute("dir")).toBe("auto"); for (const t of ["4K", "HDR10", "HEVC", "4.2 GB"]) expect(screen.getByText(t)).toBeTruthy(); await userEvent.click(screen.getByRole("button", { name: /for everyone/ })); await waitFor(() => expect(calls.find((c) => c.m === "play")?.p).toEqual({ action: "load", args: { media: "m1" } })); });
  it("says who to wait for when a file is unavailable", async () => { m = { ...film, online_sources: [] }; await open(); expect(screen.getByText(/Unavailable until Layla is online/)).toBeTruthy(); expect((screen.getByRole("button", { name: "Download original" }) as HTMLButtonElement).disabled).toBe(true); });
  it("respects permissions", async () => { r = room({ perms: { ...room().perms, play: "moderator", upload: "owner" } }); await open(); expect(screen.queryByRole("button", { name: /for everyone/ })).toBeNull(); expect(screen.queryByRole("button", { name: "Share files" })).toBeNull(); });
  it("asks for this PC's basics once, then opens the app", async () => {
    const base = answer; answer = (q, p) => q === "settings.get" ? { settings: { ui: {}, asr_model: "x" }, download_dir: "C:/Films", data_dir: "" } : q === "ai.status" ? { models: [], installs: {} } : q === "host.status" ? { running: true, reach: "lan" } : q === "security.status" ? { networks: [{ key: "k", name: "Home", adapter: "Wi-Fi", ip: "192.168.1.5", kind: "private", public: false, open: true }], listening: [], firewall: {}, tailscale_hosting: true, internet: false } : base(q, p);
    const { App } = await import("./app"); const { qc, useApp, defaults } = await import("./lib/state"); qc.clear(); useApp.setState({ up: true, prefs: defaults, page: { p: "home" }, watching: false });
    render(<QueryClientProvider client={qc}><Tooltip.Provider><App /></Tooltip.Provider></QueryClientProvider>);
    expect(await screen.findByText("C:/Films")).toBeTruthy(); expect(await screen.findByText("Home network only")).toBeTruthy(); expect((await screen.findByRole("switch", { name: "Reachable from Home" })).getAttribute("aria-checked")).toBe("true"); await userEvent.click(screen.getByRole("switch", { name: "Reachable from the internet" })); expect(await screen.findByText("Open this PC to the internet?")).toBeTruthy(); expect(calls.some((c) => c.m === "net.open")).toBe(false); await userEvent.click(screen.getByRole("button", { name: "Keep it closed" }));
    await userEvent.click(screen.getByRole("button", { name: "Done" })); await waitFor(() => expect(screen.queryByText("Set up this PC")).toBeNull()); expect(useApp.getState().prefs.setup).toBe(true);
  });
  it("asks how to watch, says why a way is closed, and offers the measured suggestion", async () => {
    const way = (ok: boolean, why: string | null = null) => ({ ok, why }), base = answer;
    answer = (q, p) => q === "watch.options" ? { ways: { stream: way(true), download: way(true), progressive: way(false, "This is a disc image."), local: way(true) }, rate: 600_000, speed: 8_125_000, measuring: false, eta: 516, have: 0, free: 9e11, approval: "needed", found: [{ path: "D:/x.mkv", name: "x.mkv", size: film.size, exact: true }], best: "stream", level: "excellent", advice: "Your connection can comfortably stream this movie at original quality.", current: null, online: true } : base(q, p);
    await open(); const pb = { ...r.playback, media: "m1", paused: true, lobby: true, rev: 2 }; r = { ...r, playback: pb };
    act(() => { fire({ t: "watch", media: "m1", stage: "choosing", how: null }); fire({ t: "playback", room: "r1", playback: pb }); });
    await screen.findByRole("heading", { name: "Choose how to watch" }); expect(await screen.findByText(/comfortably stream/)).toBeTruthy(); expect(screen.getByText("65 Mbps")).toBeTruthy(); expect(screen.getByText("4.8 Mbps")).toBeTruthy();
    expect(screen.getByText("This is a disc image.")).toBeTruthy(); expect((screen.getByRole("button", { name: "Download while watching" }) as HTMLButtonElement).disabled).toBe(true); expect(screen.getByText(/the host has to allow it/)).toBeTruthy(); expect(screen.getByText("Suggested")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: /x\.mkv/ })); await waitFor(() => expect(calls.find((c) => c.m === "watch.local")?.p).toEqual({ path: "D:/x.mkv" }));
    await userEvent.click(screen.getByLabelText("Always do this without asking")); await userEvent.click(screen.getByRole("button", { name: "Stream now" })); await waitFor(() => expect(calls.find((c) => c.m === "watch.how")?.p).toEqual({ how: "stream", remember: true }));
    act(() => fire({ t: "watch", media: "m1", stage: "buffering", how: "stream" })); expect(await screen.findByText(/Starts when everyone is ready/)).toBeTruthy(); expect(screen.queryByRole("heading", { name: "Choose how to watch" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Start now" })); await waitFor(() => expect(calls.some((c) => c.m === "play" && c.p.action === "play")).toBe(true));
  });
  it("stays in the room just joined when the news of the new host comes late, and leaves it for another host", async () => {
    const s = await open(); act(() => s.useApp.getState().go({ p: "room", id: "r1", host: "aa" }));
    act(() => fire({ t: "conn", fp: "aa" })); expect(s.useApp.getState().page.p).toBe("room"); expect(await screen.findByRole("heading", { name: "رحلة الملح" })).toBeTruthy();
    const n = calls.filter((c) => c.p.room === "r1").length; act(() => fire({ t: "changed", part: "media", room: "r1" })); await waitFor(() => expect(calls.filter((c) => c.p.room === "r1").length).toBeGreaterThan(n));
    act(() => fire({ t: "conn", fp: "bb" })); expect(s.useApp.getState().page.p).toBe("home");
    act(() => s.useApp.getState().go({ p: "room", id: "r1", host: "aa" })); act(() => fire({ t: "conn" })); expect(s.useApp.getState().page.p).toBe("home");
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
  it("counts down by the room's clock, not this PC's", async () => {
    // This PC's clock is five seconds behind the host's. By the host's clock the film has just started.
    await open(); const pb = { ...r.playback, media: "m1", paused: false, rev: 2, at: Date.now() + 5000, starters: ["u1", "u2"] }; r = { ...r, playback: pb };
    const tick = (o: object) => act(() => fire({ t: "player", media: "m1", position: 0, duration: 7000, paused: false, ready: true, buffering: false, drift: 0, at: Date.now(), starts_in: null, ...o }));
    act(() => fire({ t: "playback", room: "r1", playback: pb })); tick({ position: 0.4 });
    await screen.findByRole("button", { name: "Pause" }); expect(screen.queryByText("Starting together")).toBeNull();
    // Still to come by the host's clock, whatever this PC's clock says.
    const early = { ...pb, rev: 3, at: Date.now() - 60_000 }; r = { ...r, playback: early }; act(() => fire({ t: "playback", room: "r1", playback: early })); tick({ paused: true, starts_in: 4200 });
    expect(await screen.findByText("Starting together")).toBeTruthy(); expect(screen.getByRole("timer").textContent).toMatch(/^[45]$/);
    tick({ paused: false, starts_in: null }); await waitFor(() => expect(screen.queryByText("Starting together")).toBeNull());
  });
});
