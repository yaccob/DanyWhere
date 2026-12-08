// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/stepLine.test.ts
// DanyWhere: the sentence History names a step with, in the locales' own
// words. Seen in WebKit in Arabic (2026-12-08, and so since the sentence got
// its time): after a Latin name, the model's or a prompt's, the time that
// ends the sentence was drawn before the name ("… with 09:40 ,Parakeet
// Ultra" for the eye), because the name takes the digits into its run.
import assert from "node:assert/strict";
import type { HistoryVersion, VersionStep } from "@/bindings";
import ar from "@/i18n/locales/ar/translation.json";
import en from "@/i18n/locales/en/translation.json";
import he from "@/i18n/locales/he/translation.json";
import type { Translate } from "@/lib/displayNames";
import { stepLine } from "./stepLine";

let checks = 0;
let failures = 0;
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

/** A locale's own text for a key, with what it was given put in. */
const translator =
  (locale: unknown): Translate =>
  (key, options = {}) => {
    const text = key
      .split(".")
      .reduce<unknown>(
        (node, part) => (node as Record<string, unknown> | undefined)?.[part],
        locale,
      );
    assert.equal(typeof text, "string", `no text for ${key}`);
    return (text as string).replace(/\{\{(\w+)\}\}/g, (_, name: string) =>
      String(options[name]),
    );
  };

const step = (
  by: VersionStep["by"],
  fields: Partial<VersionStep> = {},
): VersionStep => ({ by, at: 1_000, prompt_name: null, ...fields });

const entry = (...steps: VersionStep[]) => ({
  versions: [{ text: "text", steps } satisfies HistoryVersion],
  timestamp: 1,
});

/** The step's sentence in `locale`, with the model's name and a time as
 * that language writes them. */
const line = (
  locale: unknown,
  time: string,
  made: ReturnType<typeof entry>,
  stepIndex = 0,
) =>
  stepLine(made, 0, stepIndex, {
    t: translator(locale),
    speechModel: () => "Parakeet Ultra",
    time: () => time,
  });

/** `text` as a run with a direction of its own (first strong isolate, pop
 * directional isolate). */
const ownRun = (text: string) => `\u2068${text}\u2069`;

const transcribed = entry(step("transcription", { model: "parakeet-ultra" }));
const onServer = entry(
  step("transcription", {
    model: "parakeet-ultra",
    server: { name: "trooper-frankfurt", part: "ran", sent: true },
  }),
);
const postProcessed = entry(
  step("transcription", { model: "parakeet-ultra" }),
  step("ai", { prompt_name: "Grammar" }),
);

check("a sentence written from left to right stays as it was", () => {
  assert.equal(
    line(en, "9:40 AM", transcribed),
    "Transcribed with Parakeet Ultra, 9:40 AM",
  );
  assert.equal(
    line(en, "9:40 AM", onServer),
    "Transcribed with Parakeet Ultra on the server trooper-frankfurt, 9:40 AM",
  );
  assert.equal(
    line(en, "9:40 AM", postProcessed, 1),
    "Post-processed with “Grammar”, 9:40 AM",
  );
});

check("in Arabic the time after the model's name is a run of its own", () => {
  assert.equal(
    line(ar, "09:40 ص", transcribed),
    `تم التفريغ باستخدام Parakeet Ultra، ${ownRun("09:40 ص")}`,
  );
});

check("in Hebrew the time after the model's name is a run of its own", () => {
  assert.equal(
    line(he, "9:40", transcribed),
    `תומלל עם Parakeet Ultra, ${ownRun("9:40")}`,
  );
});

check("so is the time after a prompt's name", () => {
  assert.equal(
    line(ar, "09:40 ص", postProcessed, 1),
    `تمت المعالجة اللاحقة باستخدام «Grammar»، ${ownRun("09:40 ص")}`,
  );
});

check("and the time after a server's name, itself a run of its own", () => {
  assert.equal(
    line(ar, "09:40 ص", onServer),
    `تم التفريغ باستخدام Parakeet Ultra على الخادم ${ownRun("trooper-frankfurt")}، ${ownRun("09:40 ص")}`,
  );
});

check("a step without a time gets no run", () => {
  const edited = entry(
    step("transcription", { model: "parakeet-ultra" }),
    step("user", { at: null }),
  );
  assert.equal(line(ar, "09:40 ص", edited, 1), "عدّلتها بنفسك");
});

if (failures > 0) {
  console.error(`stepLine: ${failures} of ${checks} check(s) failed`);
  process.exit(1);
}
console.log(`stepLine: all ${checks} checks passed`);
