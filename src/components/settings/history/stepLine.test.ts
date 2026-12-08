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
import de from "@/i18n/locales/de/translation.json";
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

// ---- a post-processing a DanyWhere server had to do with ------------------------
// DanyWhere (user, 2026-12-08, "63: a"): the step of a post-processing says
// what a DanyWhere server had to do with it, in the form a transcription
// says where it was computed.

type Server = NonNullable<VersionStep["server"]>;
const RAN: Server = { name: "trooper-frankfurt", part: "ran", sent: true };

/** A dictation and its post-processing with "Grammar": by a model of the
 * server's own (no provider), or by `provider`. */
const polished = (
  server: Server | undefined,
  provider: string | null = null,
  more: Partial<VersionStep> = {},
) =>
  entry(
    step("transcription", { model: "parakeet-ultra" }),
    step("ai", {
      prompt_name: "Grammar",
      provider,
      model: provider === null ? "gemma-4-12b" : "claude-fable-5-2",
      server,
      ...more,
    }),
  );

check("a post-processing by the server's own model says the server", () => {
  assert.equal(
    line(en, "10:31 AM", polished(RAN), 1),
    "Post-processed with “Grammar” on the server trooper-frankfurt, 10:31 AM",
  );
  assert.equal(
    line(en, "10:31 AM", polished({ part: "ran", sent: true }), 1),
    "Post-processed with “Grammar” on the server, 10:31 AM",
  );
});

check(
  "one the server handed on to the profile's provider went through it",
  () => {
    assert.equal(
      line(en, "10:31 AM", polished(RAN, "anthropic"), 1),
      "Post-processed with “Grammar” through the server trooper-frankfurt, 10:31 AM",
    );
    assert.equal(
      line(
        en,
        "10:31 AM",
        polished({ part: "ran", sent: true }, "anthropic"),
        1,
      ),
      "Post-processed with “Grammar” through the server, 10:31 AM",
    );
  },
);

check(
  "one the server was to run and didn't names the profile's provider and why",
  () => {
    const said = (part: Server["part"]) =>
      line(
        en,
        "10:31 AM",
        polished({ name: "trooper-frankfurt", part }, "anthropic"),
        1,
      );
    assert.equal(
      said("unreachable"),
      "Post-processed with “Grammar” by the provider set in the profile, because the server didn't answer, 10:31 AM",
    );
    assert.equal(
      said("failed"),
      "Post-processed with “Grammar” by the provider set in the profile, because the server couldn't do it, 10:31 AM",
    );
    assert.equal(
      said("not_offered"),
      "Post-processed with “Grammar” by the provider set in the profile, because the server doesn't offer the chosen post-processing, 10:31 AM",
    );
  },
);

check(
  "the server comes after the instruction and the selected text, before the time",
  () => {
    assert.equal(
      line(
        en,
        "10:31 AM",
        polished(RAN, null, {
          spoken_instruction: true,
          instruction: "auf Englisch",
          selection: "context",
        }),
        1,
      ),
      "Post-processed with “Grammar” + spoken instruction + selected text on the server trooper-frankfurt, 10:31 AM",
    );
    assert.equal(
      line(
        en,
        "10:31 AM",
        polished({ part: "unreachable" }, "anthropic", {
          instruction: "kürzer",
        }),
        1,
      ),
      "Post-processed with “Grammar” + your instruction by the provider set in the profile, because the server didn't answer, 10:31 AM",
    );
  },
);

check("a post-processing no server was to run is named as before", () => {
  assert.equal(
    line(en, "10:31 AM", polished(undefined, "anthropic"), 1),
    "Post-processed with “Grammar”, 10:31 AM",
  );
  // A server that wasn't asked had nothing to do with it.
  assert.equal(
    line(
      en,
      "10:31 AM",
      polished({ name: "trooper-frankfurt", part: "not_asked" }, "local"),
      1,
    ),
    "Post-processed with “Grammar”, 10:31 AM",
  );
});

check("in German", () => {
  assert.equal(
    line(de, "10:31", polished(RAN), 1),
    "Nachbearbeitet mit „Grammar“ auf dem Server trooper-frankfurt, 10:31",
  );
  assert.equal(
    line(de, "10:31", polished(RAN, "anthropic"), 1),
    "Nachbearbeitet mit „Grammar“ über den Server trooper-frankfurt, 10:31",
  );
  assert.equal(
    line(de, "10:31", polished({ part: "unreachable" }, "anthropic"), 1),
    "Nachbearbeitet mit „Grammar“ von dem im Profil eingestellten Anbieter, weil der Server nicht antwortete, 10:31",
  );
  assert.equal(
    line(de, "10:31", polished({ part: "failed", sent: true }, "anthropic"), 1),
    "Nachbearbeitet mit „Grammar“ von dem im Profil eingestellten Anbieter, weil der Server es nicht konnte, 10:31",
  );
  assert.equal(
    line(de, "10:31", polished({ part: "not_offered" }, "anthropic"), 1),
    "Nachbearbeitet mit „Grammar“ von dem im Profil eingestellten Anbieter, weil der Server die gewählte Nachbearbeitung nicht anbietet, 10:31",
  );
});

check(
  "in Arabic the server's name of a post-processing and the time are runs of their own",
  () => {
    assert.equal(
      line(ar, "09:40 ص", polished(RAN), 1),
      `تمت المعالجة اللاحقة باستخدام «Grammar» على الخادم ${ownRun("trooper-frankfurt")}، ${ownRun("09:40 ص")}`,
    );
    assert.equal(
      line(ar, "09:40 ص", polished(RAN, "anthropic"), 1),
      `تمت المعالجة اللاحقة باستخدام «Grammar» عبر الخادم ${ownRun("trooper-frankfurt")}، ${ownRun("09:40 ص")}`,
    );
  },
);

if (failures > 0) {
  console.error(`stepLine: ${failures} of ${checks} check(s) failed`);
  process.exit(1);
}
console.log(`stepLine: all ${checks} checks passed`);
