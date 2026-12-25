import { useQuery } from "@tanstack/react-query";
import { pickFiles, rpc } from "../lib/bridge";
import { act, useApp } from "../lib/state";
import { bytes } from "../lib/format";
import { Button, LangPick, Pick, Row } from "../components/ui";
import { Networks, useSecurity } from "./security";
import { reach, subChoices, useSettings } from "./settings";
import type { Prefs } from "../lib/state";
import { tr } from "../lib/i18n";

/** Shown once, after the first sign-in. Everything here can be changed later in Settings. */
export function Setup() {
  const { settings: s, download_dir, set } = useSettings(), p = useApp((x) => x.prefs), sp = useApp((x) => x.setPrefs);
  const { data: h } = useQuery({ queryKey: ["host"], queryFn: () => rpc<{ running: boolean; reach: string }>("host.status") });
  const { data: sec } = useSecurity();
  const { data: ai } = useQuery({ queryKey: ["ai"], queryFn: () => rpc<{ models: { id: string; bytes: number; installed: boolean }[]; installs: Record<string, { stage: string }> }>("ai.status") });
  const model = ai?.models.find((m) => m.id === s?.asr_model), busy = model && ai?.installs[model.id] && ai.installs[model.id]!.stage !== "failed", net = h?.running ? reach[h.reach] ?? reach.none! : null;
  return <div className="lit grid h-full place-items-center overflow-y-auto bg-ground p-8"><div className="pop z-10 w-full max-w-[640px]">
    <h1 className="text-3xl font-semibold tracking-tight">{tr("Set up this PC")}</h1><p className="mt-2 mb-6 text-sm text-soft">{tr("You can change all of this later in Settings.")}</p>
    <Row title={tr("Language")} note={tr("The app's own texts. Films, chat and reviews stay as they are.")}><LangPick /></Row>
    <Row title={tr("Your subtitles")} note={tr("Only for you. Everyone in a room picks their own.")}><Pick label={tr("Your subtitles")} value={p.subs} onChange={(subs) => sp({ subs: subs as Prefs["subs"] })} options={subChoices} /></Row>
    <Row title={tr("Download folder")} note={<span dir="ltr">{download_dir}</span>}><Button onClick={async () => { const d = await pickFiles({ folder: true }); if (d[0]) set({ download_dir: d[0] }); }}>{tr("Change")}</Button></Row>
    {model && <Row title={tr("Create missing subtitles (optional)")} note={tr("Films that already have subtitles don't need this. Downloads about {bytes}, plus a speech engine of 0.5 GB, or 2.3 GB with GPU support.", { bytes: bytes(model.bytes) })}>{model.installed ? <span className="text-sm text-good">{tr("Installed")}</span> : busy ? <span className="text-sm text-soft">{tr("Downloading in the background")}</span> : <Button onClick={() => void act(() => rpc("ai.install", { id: model.id }))}>{tr("Download")}</Button>}</Row>}
    {net && sec && <div className="border-b border-line py-4"><div className={`text-sm font-medium ${net[2]}`}>{net[0]}</div><p className="mt-1 text-sm text-soft">{tr("Your PC is closed until you open it. Choose where friends come from.")}</p><Networks s={sec} advise /></div>}
    <Button tone="solid" size="lg" className="mt-7 w-full" onClick={() => sp({ setup: true })}>{tr("Done")}</Button></div></div>;
}
