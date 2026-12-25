import { locale, useLang } from "./i18n";

/** What one recap picture says. Drawn here, on this PC, from text alone: nothing is fetched and nothing is sent. */
export interface CardText { kicker: string; big: string; under: string; rows: { label: string; value: string }[]; bars?: { values: number[]; names: string[] }; foot: string; list?: boolean }
const W = 1080, H = 1350, M = 84, sans = '"Hanken Grotesk Variable","Readex Pro Variable","Segoe UI","Yu Gothic UI","Malgun Gothic","Microsoft YaHei UI",sans-serif';

/** Shortens to what fits, by whole characters, so no letter is cut in half. */
function fit(g: CanvasRenderingContext2D, s: string, max: number) {
  if (g.measureText(s).width <= max) return s;
  const parts = [...new Intl.Segmenter(locale(), { granularity: "grapheme" }).segment(s)].map((x) => x.segment);
  while (parts.length && g.measureText(parts.join("") + "…").width > max) parts.pop();
  return parts.join("").trimEnd() + "…";
}
export async function drawCard(c: CardText, accent: string): Promise<HTMLCanvasElement> {
  await Promise.all([`700 200px ${sans}`, `400 34px ${sans}`].map((f) => document.fonts.load(f, c.big + c.kicker + c.rows.map((r) => r.label + r.value).join(""))));
  const el = document.createElement("canvas"); el.width = W; el.height = H;
  const g = el.getContext("2d")!, rtl = useLang.getState().rtl, start = rtl ? W - M : M, end = rtl ? M : W - M, dir = rtl ? -1 : 1;
  g.direction = rtl ? "rtl" : "ltr"; g.textBaseline = "alphabetic";
  g.fillStyle = "#000"; g.fillRect(0, 0, W, H);
  // The app's one mark: the last light off a screen, along the bottom edge.
  const light = g.createRadialGradient(W / 2, H, 0, W / 2, H, 760); light.addColorStop(0, `${accent}59`); light.addColorStop(1, `${accent}00`); g.fillStyle = light; g.fillRect(0, H - 760, W, 760);
  const edge = g.createLinearGradient(0, 0, W, 0); edge.addColorStop(0, `${accent}00`); edge.addColorStop(0.3, accent); edge.addColorStop(0.7, accent); edge.addColorStop(1, `${accent}00`); g.fillStyle = edge; g.fillRect(0, H - 6, W, 6);
  const say = (s: string, x: number, y: number, size: number, weight: number, color: string, align: CanvasTextAlign, max = W - 2 * M) => { g.font = `${weight} ${size}px ${sans}`; g.fillStyle = color; g.textAlign = align; g.fillText(fit(g, s, max), x, y); };
  say(c.kicker, start, M + 34, 34, 500, accent, "start");
  let size = 210; g.font = `700 ${size}px ${sans}`; while (size > 70 && g.measureText(c.big).width > W - 2 * M) { size -= 6; g.font = `700 ${size}px ${sans}`; }
  let y = M + 100 + size * 0.86; say(c.big, start, y, size, 700, "#ecebf2", "start"); y += 66; say(c.under, start, y, 38, 400, "#a9a7b8", "start"); y += 84;
  if (c.bars) {
    const top = Math.max(1, ...c.bars.values), step = (W - 2 * M) / c.bars.values.length, tall = 230;
    c.bars.values.forEach((v, i) => { const h = v ? Math.max(4, (v / top) * tall) : 0, w = step * 0.6, x = start + dir * (step * i + step / 2) - w / 2; g.fillStyle = accent; g.beginPath(); g.roundRect(x, y + tall - h, w, h, [6, 6, 0, 0]); g.fill(); say(c.bars!.names[i]!, x + w / 2, y + tall + 38, 22, 400, "#a9a7b8", "center", step - 4); });
    g.fillStyle = "#ffffff2e"; g.fillRect(M, y + tall, W - 2 * M, 2); y += tall + 104;
  }
  const room = H - M - 60 - y, gap = Math.min(92, room / Math.max(1, c.rows.length));
  c.rows.forEach((r, i) => {
    const at = y + gap * i + 40; g.font = `600 38px ${sans}`; const w = Math.min(g.measureText(r.value).width, (W - 2 * M) * (c.list ? 0.25 : 0.62));
    say(r.value, end, at, 38, 600, "#ecebf2", "end", (W - 2 * M) * (c.list ? 0.25 : 0.62)); say(r.label, start, at, c.list ? 38 : 34, 400, c.list ? "#ecebf2" : "#a9a7b8", "start", W - 2 * M - w - 40);
    if (i < c.rows.length - 1) { g.fillStyle = "#24212f"; g.fillRect(M, at + gap / 2 - 13, W - 2 * M, 2); }
  });
  say(c.foot, start, H - M + 14, 28, 400, "#a9a7b8", "start");
  return el;
}
