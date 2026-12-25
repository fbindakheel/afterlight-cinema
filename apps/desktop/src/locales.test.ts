import { expect, test } from "vitest";
// @ts-expect-error a plain script, so it also runs without a build
import { codes, faults } from "../scripts/locales.mjs";
import { languages } from "./lib/i18n";

test("every language in the picker has a complete file, and the other way round", () => {
  expect(codes().sort()).toEqual(languages.map((l) => l.id).filter((c) => c !== "en").sort());
});
test.each(codes() as string[])("%s says everything, with every blank filled", (code) => expect(faults(code)).toEqual([]));
