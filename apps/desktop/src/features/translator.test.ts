import { expect, test } from "vitest";
import { facts, type Health } from "./translator";

const h: Health = { translator: "gemma4", engine: "ollama", state: "ready", error: null, version: "0.40", address: "127.0.0.1:11434", model: "Gemma 4 12B", installed: true, loaded: true, size: 100, gpu: 100, device: null, last_ok: 1000, last_ms: 2100, last_error: null, last_error_at: null, cut: 0 };
const say = (p: Partial<Health>) => Object.fromEntries(facts({ ...h, ...p }, 2000).map((f) => [f.label, f.text]));

test("says what each part of the translator is doing", () => {
  expect(say({}).Connection).toContain("127.0.0.1:11434");
  expect(say({})["Last answer"]).toBe("just now, took 2.1 s");
  expect(say({ gpu: 60 })["Graphics card"]).toContain("60%");
  expect(say({ gpu: 0 })["Graphics card"]).toContain("processor");
  expect(say({ cut: 2 })["Runaway answers"]).toContain("2 stopped");
});
test("never blames the firewall for something else", () => {
  for (const state of ["off", "silent", "error"] as const) expect(JSON.stringify(facts({ ...h, state, installed: false, loaded: false }))).not.toMatch(/firewall/i);
  expect(say({ state: "off" }).Connection).toBe("Not running");
  expect(say({ installed: false }).Model).toContain("not downloaded");
});
