import type { Marks, Media } from "./types";

/** What can be skipped right now. `to` is a time in the film; without it, the next title starts. */
export interface Skip { label: string; to: number | null }
/** Below this, a found opening is offered with a question mark. */
export const SURE = 70;
const none: Marks = { intro_sure: null, credits_sure: null, credits_end: null, intro_by_hand: false, credits_by_hand: false };
/** A host with an older version doesn't send them. */
export const marksOf = (m: Media) => m.marks ?? none;
export function skipAt(m: Media | undefined, pos: number, hasNext: boolean): Skip | null {
  if (!m) return null; const k = marksOf(m), ask = (hand: boolean, sure: number | null) => (!hand && sure !== null && sure < SURE ? "?" : "");
  if (m.intro && pos >= m.intro[0] && pos < m.intro[1] - 1) return { label: `Skip intro${ask(k.intro_by_hand, k.intro_sure)}`, to: m.intro[1] };
  if (m.credits === null || pos < m.credits) return null;
  if (k.credits_end !== null) return pos < k.credits_end - 1 ? { label: `Skip credits${ask(k.credits_by_hand, k.credits_sure)}`, to: k.credits_end } : null;
  return hasNext ? { label: "Next episode", to: null } : null;
}
