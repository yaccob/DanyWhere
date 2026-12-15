import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { CURATED_ASR, groupModels, type MachineTier } from "./catalog";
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

// With a GPU, Whisper large-v3-turbo is what onboarding recommends out of the
// box, for every language choice (the user, 2026-12-10). Without one it takes
// about as long as the dictation itself, so Parakeet Ultra is recommended
// there for every choice it speaks as a whole, and Whisper for the rest.
const WHISPER_TURBO = "whisper-large-v3-turbo";
const PARAKEET_ULTRA = "parakeet-ultra";
check(offeredIds.has(WHISPER_TURBO), `${WHISPER_TURBO} is on offer`);
check(offeredIds.has(PARAKEET_ULTRA), `${PARAKEET_ULTRA} is on offer`);

/** The choices with a language Parakeet Ultra doesn't speak, the last three
 * beside one it does. */
const BEYOND_PARAKEET: string[][] = [
  ["tr"],
  ["ja"],
  ["zh"],
  ["ar"],
  ["hi"],
  ["de", "ja"],
  ["en", "zh"],
  ["de", "en", "tr"],
];
const keyOf = (languages: string[]) => languages.join("+");
const beyondParakeet = new Set(BEYOND_PARAKEET.map(keyOf));
const ALL_CHOICES = [
  ...CHOICES,
  ...BEYOND_PARAKEET.filter((c) => !CHOICES.some((o) => keyOf(o) === keyOf(c))),
];
for (const languages of ALL_CHOICES) {
  for (const tier of TIERS) {
    const expected =
      tier === "cpu" && !beyondParakeet.has(keyOf(languages))
        ? PARAKEET_ULTRA
        : WHISPER_TURBO;
    const recommended = recommendedWith(offeredIds, languages, tier);
    check(
      recommended === expected,
      `${keyOf(languages)} on ${tier}: recommended is ${expected} (it is ${recommended})`,
    );
  }
}

// Each role keeps its word against the model that is recommended: "Faster"
// is faster on this machine, "More accurate" makes fewer errors. One model
// has one role.
for (const languages of ALL_CHOICES) {
  for (const tier of TIERS) {
    const label = `${keyOf(languages)} on ${tier}`;
    const picks = picksWith(offeredIds, languages, tier);
    const rows = groupModels(
      languages,
      tier,
      CURATED_ASR.filter((m) => offeredIds.has(m.id)),
      picks,
    ).picks;
    check(
      new Set(picks.map((p) => p.model.id)).size === picks.length,
      `${label}: a model has two roles`,
    );
    const best = rows.find((r) => r.role === "pick");
    for (const row of rows) {
      if (row.role === "faster")
        check(
          (row.wait ?? Infinity) < (best?.wait ?? 0),
          `${label}: ${row.model.id} is "Faster" with ${row.wait} s against ${best?.wait} s`,
        );
      if (row.role === "accurate")
        check(
          (row.error ?? Infinity) < (best?.error ?? 0),
          `${label}: ${row.model.id} is "More accurate" with ${row.error} % against ${best?.error} %`,
        );
    }
  }
}

// Where Parakeet Ultra isn't on offer, Whisper stays recommended without a GPU.
const withoutParakeet = new Set(
  [...offeredIds].filter((id) => id !== PARAKEET_ULTRA),
);
check(
  recommendedWith(withoutParakeet, ["de"], "cpu") === WHISPER_TURBO,
  `de on cpu without ${PARAKEET_ULTRA} on offer: recommended is ${WHISPER_TURBO}`,
);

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
