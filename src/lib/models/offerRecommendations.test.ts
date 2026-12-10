import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { CURATED_ASR, type MachineTier } from "./catalog";
import { NEVER_SUGGESTED, picksForOffer } from "./offerPicks";

// What onboarding's model step recommends for the common language choices,
// with DanyWhere's offer as the backend's selection lists it.
const selection = readFileSync(
  new URL(
    "../../../src-tauri/crates/danywhere-core/src/model_selection.toml",
    import.meta.url,
  ),
  "utf8",
);
const offeredIds = new Set(
  [...selection.matchAll(/^id\s*=\s*"([^"]+)"/gm)].map((m) => m[1]),
);

const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";

/** The 17 language choices the offer was decided with on 2026-11-05. */
const CHOICES: string[][] = [
  ["de"],
  ["en"],
  ["de", "en"],
  ["fr"],
  ["es"],
  ["it"],
  ["pl"],
  ["pt"],
  ["uk"],
  ["nl"],
  ["ru"],
  ["sv"],
  ["tr"],
  ["ja"],
  ["zh"],
  ["ar"],
  ["hi"],
];
const TIERS: MachineTier[] = ["accelerated", "cpu"];

// The same function the model step and the Models page take their picks from.
const picksWith = (ids: Set<string>, languages: string[], tier: MachineTier) =>
  picksForOffer(
    languages,
    tier,
    CURATED_ASR.filter((m) => ids.has(m.id)),
  );

const recommendedWith = (
  ids: Set<string>,
  languages: string[],
  tier: MachineTier,
) => picksWith(ids, languages, tier).find((p) => p.role === "pick")?.model.id;

const failures: string[] = [];
const check = (ok: boolean, what: string) => {
  if (!ok) failures.push(what);
};

// Nemotron Streaming is on offer for its live preview in many languages.
check(offeredIds.has(NEMOTRON), `${NEMOTRON} is on offer`);
check(
  CURATED_ASR.some((m) => m.id === NEMOTRON),
  `${NEMOTRON} is a curated model of the catalog`,
);

// It is never what onboarding recommends, in any role: on FLEURS it makes
// about twice the errors of the models recommended today, and nobody decided
// to trade that for the preview. The recommendations stay what they are
// without it.
const withNemotron = new Set([...offeredIds, NEMOTRON]);
const withoutNemotron = new Set(
  [...offeredIds].filter((id) => id !== NEMOTRON),
);
for (const languages of CHOICES) {
  for (const tier of TIERS) {
    const label = `${languages.join("+")} on ${tier}`;
    const picks = picksWith(withNemotron, languages, tier);
    check(
      picks.every((p) => p.model.id !== NEMOTRON),
      `${label}: Nemotron has no role (it is "${picks.find((p) => p.model.id === NEMOTRON)?.role}")`,
    );
    const before = recommendedWith(withoutNemotron, languages, tier);
    const after = recommendedWith(withNemotron, languages, tier);
    check(
      !!after && after === before,
      `${label}: recommended stays ${before} (it is ${after})`,
    );
  }
}

// Whisper large-v3-turbo is what onboarding recommends out of the box, for
// every language choice on every machine (the user, 2026-12-10).
const WHISPER_TURBO = "whisper-large-v3-turbo";
check(offeredIds.has(WHISPER_TURBO), `${WHISPER_TURBO} is on offer`);
for (const languages of CHOICES) {
  for (const tier of TIERS) {
    const recommended = recommendedWith(offeredIds, languages, tier);
    check(
      recommended === WHISPER_TURBO,
      `${languages.join("+")} on ${tier}: recommended is ${WHISPER_TURBO} (it is ${recommended})`,
    );
  }
}

// A model held back from the suggestions has to be on offer, or the entry is
// a leftover.
for (const id of NEVER_SUGGESTED)
  check(offeredIds.has(id), `${id} is held back but not on offer`);

assert.equal(
  failures.length,
  0,
  `${failures.length} check(s) failed:\n  ${failures.join("\n  ")}`,
);
console.log(
  `offerRecommendations: all checks passed (${CHOICES.length} language choices, ${TIERS.length} tiers)`,
);
