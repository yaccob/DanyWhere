// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/computePlace.test.ts
// DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
// könnte"): where a dictation's text was computed while a DanyWhere server
// was set. The step of a transcription says it (`VersionStep.server`); the
// row's sign, the step's line and the time's tooltip read it here.
import assert from "node:assert/strict";
import type { HistoryVersion, StepServer, VersionStep } from "@/bindings";
import {
  computePlace,
  placePhraseKey,
  placed,
  placedStep,
  serverName,
  serverRole,
  transcriptIndex,
  transcriptStep,
} from "./computePlace";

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

const step = (
  by: VersionStep["by"],
  fields: Partial<VersionStep> = {},
): VersionStep => ({ by, at: null, prompt_name: null, ...fields });

const version = (text: string, ...steps: VersionStep[]): HistoryVersion => ({
  text,
  steps,
});

const ran: StepServer = { name: "trooper-frankfurt", part: "ran", sent: true };
const here = (part: StepServer["part"], sent = false): StepServer => ({
  name: "trooper-frankfurt",
  part,
  ...(sent ? { sent } : {}),
});

/** A translator that shows its key and what it was given. */
const t = (key: string, options?: Record<string, unknown>): string =>
  `${key}(${Object.entries(options ?? {})
    .map(([name, value]) => `${name}=${String(value)}`)
    .join(",")})`;

// ---- the sign of a row ---------------------------------------------------------

check("a step made without a server set has no place to show", () => {
  assert.equal(computePlace(undefined), null);
  assert.equal(computePlace(null), null);
});

check("a step the server computed is the server's", () => {
  assert.equal(computePlace(ran), "server");
});

check("a step this computer computed for the server's sake says so", () => {
  // The server didn't answer, or failed the run: something went wrong.
  assert.equal(computePlace(here("unreachable")), "here_instead");
  assert.equal(computePlace(here("failed", true)), "here_instead");
});

check("a step that was this computer's anyway is this computer's", () => {
  // Nothing went wrong: the server doesn't offer the model, or wasn't asked.
  assert.equal(computePlace(here("not_offered")), "here");
  assert.equal(computePlace(here("not_asked")), "here");
});

// ---- the words -------------------------------------------------------------------

check("every part of a server has a phrase of its own", () => {
  assert.equal(placePhraseKey(ran), "onServer");
  assert.equal(placePhraseKey(here("unreachable")), "hereUnreachable");
  assert.equal(placePhraseKey(here("failed")), "hereFailed");
  assert.equal(placePhraseKey(here("not_offered")), "hereNotOffered");
  assert.equal(placePhraseKey(here("not_asked")), "hereNotAsked");
});

check("a server that computed a step without a known name is unnamed", () => {
  assert.equal(placePhraseKey({ part: "ran", sent: true }), "onServerUnnamed");
  assert.equal(
    placePhraseKey({ name: "  ", part: "ran", sent: true }),
    "onServerUnnamed",
  );
  assert.equal(serverName({ name: "  " }), null);
  assert.equal(serverName({ name: null }), null);
  assert.equal(serverName(undefined), null);
  assert.equal(serverName(ran), "trooper-frankfurt");
});

check("a transcription is named with where it was computed", () => {
  assert.equal(
    placed(t, "Transcribed with Parakeet Ultra", ran),
    "settings.history.versions.step.onServer(step=Transcribed with Parakeet Ultra,server=trooper-frankfurt)",
  );
  assert.equal(
    placed(t, "Transcribed", here("failed", true)),
    "settings.history.versions.step.hereFailed(step=Transcribed,server=trooper-frankfurt)",
  );
});

// Seen in WebKit in Arabic (2026-12-08): after the Latin name, the time that
// follows the phrase ("…, 10:31") was drawn before the name.
check(
  "in a language written from right to left the server's name is a run of its own",
  () => {
    assert.equal(
      placed(t, "تم التفريغ باستخدام Parakeet Ultra", ran),
      "settings.history.versions.step.onServer(step=تم التفريغ باستخدام Parakeet Ultra,server=\u2068trooper-frankfurt\u2069)",
    );
    assert.equal(
      placed(t, "תומלל עם Parakeet Ultra", ran),
      "settings.history.versions.step.onServer(step=תומלל עם Parakeet Ultra,server=\u2068trooper-frankfurt\u2069)",
    );
    // A name not known stays none.
    assert.equal(
      placed(t, "تم التفريغ", { part: "unreachable" }),
      "settings.history.versions.step.hereUnreachable(step=تم التفريغ,server=)",
    );
  },
);

check("a transcription made without a server set is named as before", () => {
  assert.equal(
    placed(t, "Transcribed with Whisper", undefined),
    "Transcribed with Whisper",
  );
  assert.equal(
    placed(t, "Transcribed with Whisper", null),
    "Transcribed with Whisper",
  );
});

// ---- a post-processing ------------------------------------------------------------
// DanyWhere (user, 2026-12-08, "63: a"): the step of a post-processing says
// what a DanyWhere server had to do with it, in the form a transcription
// says where it was computed. A model of the server's own ran it (the step
// has no provider); the server asked the profile's provider for it (the
// step names that provider); or the server was to and didn't, and the
// profile's provider post-processed from this computer.

const STEP = "settings.history.versions.step";

/** The step of a post-processing: by the server's own model without a
 * provider, else by `provider`. */
const polished = (
  server: StepServer | null | undefined,
  provider: string | null = null,
): VersionStep =>
  step("ai", {
    prompt_name: "Grammar",
    provider,
    model: provider === null ? "gemma-4-12b" : "claude-fable-5-2",
    server,
  });

check("a model of the server's own post-processed on the server", () => {
  assert.equal(serverRole(polished(ran)), "own_model");
  assert.equal(
    placedStep(t, "Post-processed with “Grammar”", polished(ran)),
    `${STEP}.onServer(step=Post-processed with “Grammar”,server=trooper-frankfurt)`,
  );
  // A provider's id of blanks is none.
  assert.equal(serverRole(polished(ran, "  ")), "own_model");
});

check("a provider the server asked post-processed through the server", () => {
  assert.equal(serverRole(polished(ran, "anthropic")), "forwarded");
  assert.equal(
    placedStep(t, "Post-processed with “Grammar”", polished(ran, "anthropic")),
    `${STEP}.viaServer(step=Post-processed with “Grammar”,server=trooper-frankfurt)`,
  );
});

check("a server that post-processed without a known name is unnamed", () => {
  const unnamed: StepServer = { part: "ran", sent: true };
  assert.equal(
    placedStep(t, "Post-processed", polished(unnamed)),
    `${STEP}.onServerUnnamed(step=Post-processed,server=)`,
  );
  assert.equal(
    placedStep(t, "Post-processed", polished(unnamed, "anthropic")),
    `${STEP}.viaServerUnnamed(step=Post-processed,server=)`,
  );
});

check(
  "the profile's provider post-processed where the server was to and didn't",
  () => {
    for (const [part, phrase] of [
      ["unreachable", "providerUnreachable"],
      ["failed", "providerFailed"],
      ["not_offered", "providerNotOffered"],
    ] as const) {
      const made = polished(here(part, part === "failed"), "anthropic");
      assert.equal(serverRole(made), "provider_instead", part);
      assert.equal(
        placedStep(t, "Post-processed with “Grammar”", made),
        `${STEP}.${phrase}(step=Post-processed with “Grammar”,server=trooper-frankfurt)`,
        part,
      );
    }
  },
);

check(
  "a post-processing never says this computer computed it for the server",
  () => {
    // The profile's provider may be anywhere: only the line "Sent" says
    // whether the text stayed on this computer.
    for (const part of ["unreachable", "failed", "not_offered"] as const) {
      const said = placedStep(t, "made", polished(here(part), "anthropic"));
      assert.equal(/\.here[A-Z]/u.test(said), false, said);
    }
  },
);

check("a post-processing no server was to run is named as before", () => {
  for (const server of [undefined, null]) {
    assert.equal(serverRole(polished(server, "anthropic")), null);
    assert.equal(
      placedStep(
        t,
        "Post-processed with “Grammar”",
        polished(server, "anthropic"),
      ),
      "Post-processed with “Grammar”",
    );
  }
  // A server that wasn't asked had nothing to do with it.
  assert.equal(serverRole(polished(here("not_asked"), "local")), null);
  assert.equal(
    placedStep(t, "Post-processed", polished(here("not_asked"), "local")),
    "Post-processed",
  );
});

check(
  "a transcription is placed as it was, an edit of the user's never",
  () => {
    const heard = step("transcription", {
      model: "parakeet-ultra",
      server: ran,
    });
    assert.equal(serverRole(heard), null);
    assert.equal(
      placedStep(t, "Transcribed with Parakeet Ultra", heard),
      placed(t, "Transcribed with Parakeet Ultra", ran),
    );
    assert.equal(
      placedStep(
        t,
        "Transcribed",
        step("transcription", { server: here("not_offered") }),
      ),
      `${STEP}.hereNotOffered(step=Transcribed,server=trooper-frankfurt)`,
    );
    assert.equal(
      placedStep(t, "Transcribed", step("transcription")),
      "Transcribed",
    );
    assert.equal(
      placedStep(t, "Edited by you", step("user", { server: ran })),
      "Edited by you",
    );
  },
);

check(
  "in a language written from right to left the server's name of a post-processing is a run of its own",
  () => {
    assert.equal(
      placedStep(
        t,
        "تمت المعالجة اللاحقة باستخدام «Grammar»",
        polished(ran, "anthropic"),
      ),
      `${STEP}.viaServer(step=تمت المعالجة اللاحقة باستخدام «Grammar»,server=\u2068trooper-frankfurt\u2069)`,
    );
  },
);

// ---- the entry's transcript ------------------------------------------------------

check("the transcript is the version the speech model made last", () => {
  const first = version("raw", step("transcription", { at: 1_000 }));
  const polished = version("Clean.", step("ai", { at: 2_000 }));
  const again = version("raw again", step("transcription", { at: 9_000 }));
  assert.equal(transcriptIndex({ versions: [first, polished] }), 0);
  assert.equal(transcriptIndex({ versions: [first, polished, again] }), 2);
  // Wherever the user moved it.
  assert.equal(transcriptIndex({ versions: [again, polished, first] }), 0);
});

check("a transcription without a time counts as the oldest", () => {
  const untimed = version("old", step("transcription"));
  const timed = version("new", step("transcription", { at: 5 }));
  assert.equal(transcriptIndex({ versions: [timed, untimed] }), 0);
  // Of equal times, the higher one.
  assert.equal(transcriptIndex({ versions: [untimed, untimed] }), 1);
});

check(
  "an entry whose transcriptions were all deleted has no transcript",
  () => {
    assert.equal(
      transcriptIndex({ versions: [version("mine", step("user", { at: 1 }))] }),
      null,
    );
    assert.equal(transcriptIndex({ versions: [] }), null);
    assert.equal(transcriptStep({ versions: [] }), null);
  },
);

check(
  "a version the user edited after the model made it is still its transcript",
  () => {
    const edited = version(
      "raw, mine",
      step("transcription", { at: 1_000, server: ran }),
      step("user", { at: 2_000 }),
    );
    assert.equal(transcriptIndex({ versions: [edited] }), 0);
    assert.deepEqual(transcriptStep({ versions: [edited] }), {
      index: 0,
      step: edited.steps[0],
    });
  },
);

if (failures > 0) {
  console.error(`computePlace: ${failures} of ${checks} check(s) failed`);
  process.exit(1);
}
console.log(`computePlace: all ${checks} checks passed`);
