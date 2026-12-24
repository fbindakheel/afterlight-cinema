import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { rpc, type SubJob } from "../lib/bridge";
import { useApp } from "../lib/state";
import { ago, bytes } from "../lib/format";
import { Bar, Button, Section } from "../components/ui";

export interface Health { translator: string; engine: "ollama" | "builtin"; state: "ready" | "off" | "blocked" | "silent" | "error" | "missing"; error: string | null; version: string | null; address: string | null; model: string | null; installed: boolean; loaded: boolean; size: number | null; gpu: number | null; device: string | null; last_ok: number | null; last_ms: number; last_error: string | null; last_error_at: number | null; cut: number }
interface Tried { source: string; text: string; model: string; device: string | null; ms: number }

export const deviceName = (d: string) => (d === "cuda" ? "GPU" : d === "part" ? "Partly on the GPU" : "Processor");
export const doingText = (j: SubJob) => (j.doing === "loading" ? `Loading ${j.model ?? "the model"}. The first time can take a minute or two.` : "Ollama closed the connection or stopped. Reconnecting; the finished lines are kept.");
const seconds = (ms: number) => `${ms < 9950 ? (ms / 1000).toFixed(1) : Math.round(ms / 1000)} s`;

/** Plain facts about the translator, one per line. The tone says whether it needs attention. */
export function facts(h: Health, now = Date.now()): { label: string; text: string; tone?: "good" | "live" | "bad" }[] {
  const ollama = h.engine === "ollama", up = h.state === "ready";
  const part = h.size && h.gpu != null ? h.gpu / h.size : null;
  return [
    { label: "Runs in", text: ollama ? `Ollama${h.version ? ` ${h.version}` : ""}` : "Afterlight's own engine" },
    ollama ? { label: "Connection", text: up ? `Connected at ${h.address}, inside this PC only` : { off: "Not running", blocked: "Not allowed", silent: "Not answering" }[h.state as string] ?? "Not working", tone: up ? "good" : "bad" } : { label: "Connection", text: up ? "Not needed" : "Engine not installed", tone: up ? undefined : "bad" },
    { label: "Model", text: !h.model ? "None found" : ollama && !up ? h.model : `${h.model}, ${h.installed ? "downloaded" : "not downloaded"}`, tone: up && !h.installed ? "bad" : undefined },
    ...(ollama ? [{ label: "In memory", text: h.loaded ? `Loaded, ${bytes(h.size ?? 0)}` : "Not loaded. It loads when needed." }] : []),
    { label: "Graphics card", ...(ollama ? (part == null ? { text: "Known once the model is loaded" } : part >= 0.95 ? { text: "Used for the whole model", tone: "good" as const } : part > 0 ? { text: `Holds ${Math.round(part * 100)}% of the model. The rest runs on the processor, which is slower.`, tone: "live" as const } : { text: "Not used. Translation runs on the processor and will be slow.", tone: "live" as const }) : { text: h.device ? (h.device === "cuda" ? "Used" : "Not used") : "Known after the first translation" }) },
    { label: "Last answer", text: h.last_ok ? `${ago(h.last_ok, now)}${h.last_ms ? `, took ${seconds(h.last_ms)}` : ""}` : "None since Afterlight opened" },
    ...(h.cut ? [{ label: "Runaway answers", text: `${h.cut} stopped. The model kept writing without end, so those lines were asked again.`, tone: "live" as const }] : []),
    ...(h.last_error ? [{ label: "Last problem", text: `${h.last_error} (${ago(h.last_error_at ?? now, now)})`, tone: "bad" as const }] : []),
  ];
}

export function Translator({ choice }: { choice: string }) {
  const { data: h } = useQuery({ queryKey: ["ai", "health", choice], queryFn: () => rpc<Health>("ai.diagnose"), refetchInterval: 5000 }), qc = useQueryClient();
  const job = useApp((s) => Object.values(s.jobs).find((j) => j.stage.startsWith("translating"))), [busy, setBusy] = useState(false), [r, setR] = useState<{ ok?: Tried; error?: string } | null>(null);
  const test = async () => { setBusy(true); setR(null); try { setR({ ok: await rpc<Tried>("ai.test") }); } catch (e) { setR({ error: (e as Error).message }); } setBusy(false); void qc.invalidateQueries({ queryKey: ["ai"] }); };
  return <Section title="Translator status" action={<Button size="sm" disabled={busy} onClick={() => void test()}>{busy ? "Testing" : "Test translation connection"}</Button>}>
    {h && <dl className="grid grid-cols-[9rem_1fr] gap-x-6 gap-y-2 py-2 text-sm">{facts(h).filter((f) => !r?.error || f.label !== "Last problem").map((f) => <div key={f.label} className="contents"><dt className="text-faint">{f.label}</dt><dd className={f.tone === "good" ? "text-good" : f.tone === "live" ? "text-live" : f.tone === "bad" ? "text-bad" : ""}>{f.text}</dd></div>)}</dl>}
    {h?.error && <p className="mt-2 max-w-[70ch] text-sm text-soft">{h.error}</p>}
    {job && <div className="mt-3 max-w-md"><div className="flex text-sm"><span dir="auto" className="min-w-0 flex-1 truncate">Translating {job.title}</span><span className="num text-soft">{Math.round((job.progress ?? 0) * 100)}%</span></div><Bar value={job.progress ?? 0} className="mt-1.5" />{job.doing && <p className="mt-2 text-xs text-live">{doingText(job)}</p>}</div>}
    <div aria-live="polite">{busy && <p className="mt-3 text-sm text-soft">Translating one sample line. If the model has to load first, this can take a minute or two.</p>}
      {r?.ok && <div className="mt-3 max-w-[70ch] rounded-md bg-white/5 p-3.5 text-sm"><p className="text-good">It works. {r.ok.model} answered in {seconds(r.ok.ms)}{r.ok.device ? `. ${deviceName(r.ok.device)}` : ""}.</p><p dir="ltr" className="mt-2 text-soft">{r.ok.source}</p><p dir="rtl" className="mt-1">{r.ok.text}</p></div>}
      {r?.error && <p className="mt-3 max-w-[70ch] text-sm text-bad">{r.error}</p>}</div>
  </Section>;
}
