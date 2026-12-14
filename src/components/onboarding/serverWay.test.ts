// DanyWhere: the rules of the onboarding's choice between DanyWhere's server
// and this computer (sidecar qa/2026-12-11_1340_onboarding-mit-server-skizze.md):
// which of the server's models the app takes for the languages (232, and the
// user's 242 a: the server's map beside its API, speech-models.json, says
// which model writes which language, so that the choice changes without an
// update of the app; only a model the server lists counts, and the app's own
// map lets Parakeet Ultra alone write, the user's word of ~14:11), and what
// the choice starts on (230 b).
import type { MapModel, ModelChoice, SpeechModelMap } from "@/bindings";
import {
  chosenWayOf,
  consoleSite,
  localModelRunsHere,
  preselectedWay,
  serverModelFor,
  speechModelsRunHere,
} from "./serverWay";

const WHISPER = "whisper-large-v3-turbo";
const PARAKEET = "parakeet-ultra";
const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";
const QWEN = "Qwen3-ASR-1.7B";

const failures: string[] = [];
const check = (ok: boolean, what: string) => {
  if (!ok) failures.push(what);
};
const same = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);

const model = (
  name: string,
  catalog_id: string,
  what: Partial<MapModel> = {},
): MapModel => ({
  name,
  catalog_id,
  whole: true,
  live: false,
  takes_prompt: false,
  translates: false,
  ...what,
});

/** A map as the backend hands it over, the models it names first. */
const mapOf = (
  models: MapModel[],
  defaultWhole: string[],
  languages: Record<string, ModelChoice> = {},
): SpeechModelMap => ({
  models,
  default: { whole: defaultWhole, live: [NEMOTRON] },
  languages,
  from_server: true,
});

const ALL = [
  model(PARAKEET, PARAKEET),
  model(WHISPER, WHISPER, { takes_prompt: true, translates: true }),
  model(NEMOTRON, NEMOTRON, { whole: false, live: true }),
  model("qwen3-asr-1.7b", QWEN, { takes_prompt: true }),
];
/** Today's room: Parakeet writes, Whisper isn't the default. */
const TODAY = mapOf(ALL, [PARAKEET]);

/** The model's id and the missing languages, for comparing. */
const pickOf = (
  languages: string[],
  offered: string[],
  map: SpeechModelMap | null,
) => {
  const pick = serverModelFor(languages, offered, map);
  return { model: pick.model?.id ?? null, missing: pick.missing };
};

const expectPick = (
  what: string,
  languages: string[],
  offered: string[],
  map: SpeechModelMap | null,
  model: string | null,
  missing: string[],
) => {
  const got = pickOf(languages, offered, map);
  check(
    same(got, { model, missing }),
    `${what}: ${languages.join("+")} with [${offered.join(", ")}]: expected ${JSON.stringify({ model, missing })}, got ${JSON.stringify(got)}`,
  );
};

// Today's room: Parakeet writes its languages; Whisper, though offered, is
// in no order of the map.
expectPick("today", ["de"], [WHISPER, PARAKEET], TODAY, PARAKEET, []);
expectPick("today", ["de", "en"], [PARAKEET], TODAY, PARAKEET, []);
expectPick("today", ["ja"], [WHISPER, PARAKEET], TODAY, null, ["ja"]);
expectPick("today", ["de", "ja"], [PARAKEET], TODAY, null, ["ja"]);
expectPick("today", ["ja", "ko"], [PARAKEET], TODAY, null, ["ja", "ko"]);
// The default's order counts among the models that speak the language.
const WHISPER_FIRST = mapOf(ALL, [WHISPER, PARAKEET]);
expectPick(
  "whisper first",
  ["de"],
  [PARAKEET, WHISPER],
  WHISPER_FIRST,
  WHISPER,
  [],
);
expectPick(
  "whisper first",
  ["ja"],
  [PARAKEET, WHISPER],
  WHISPER_FIRST,
  WHISPER,
  [],
);
expectPick("whisper first", ["de"], [PARAKEET], WHISPER_FIRST, PARAKEET, []);
// A language's own entry: Japanese by Qwen, the rest by the default.
const JAPANESE = mapOf(ALL, [PARAKEET], {
  ja: { whole: ["qwen3-asr-1.7b"], live: [NEMOTRON] },
});
expectPick("ja own", ["ja"], [PARAKEET, QWEN], JAPANESE, QWEN, []);
expectPick("ja own", ["de"], [PARAKEET, QWEN], JAPANESE, PARAKEET, []);
// Its own entry only, not the default besides: Parakeet doesn't stand in.
expectPick("ja own", ["ja"], [PARAKEET], JAPANESE, null, ["ja"]);
// A name of its own entry the server doesn't list is never taken (242 a).
expectPick(
  "ja unlisted",
  ["ja"],
  [PARAKEET],
  mapOf(ALL.slice(0, 1), [PARAKEET], {
    ja: { whole: ["qwen3-asr-1.7b"] },
  }),
  null,
  ["ja"],
);
// Its own entry isn't checked against the catalog's languages: the file's
// word counts (Parakeet for Japanese, which its catalog entry lacks).
expectPick(
  "file's word",
  ["ja"],
  [PARAKEET],
  mapOf(ALL, [PARAKEET], {
    ja: { whole: [PARAKEET] },
  }),
  PARAKEET,
  [],
);
// An empty entry is none, even where the default would speak it.
expectPick(
  "empty entry",
  ["de"],
  [PARAKEET],
  mapOf(ALL, [PARAKEET], {
    de: { whole: [] },
  }),
  null,
  ["de"],
);
// Two languages: the model that writes both, in the first one's order.
const BOTH = mapOf(ALL, [PARAKEET], {
  ja: { whole: [QWEN.toLowerCase(), WHISPER] },
  de: { whole: [WHISPER, PARAKEET] },
});
expectPick("both", ["de", "ja"], [PARAKEET, WHISPER, QWEN], BOTH, WHISPER, []);
expectPick("both", ["ja", "de"], [PARAKEET, WHISPER, QWEN], BOTH, WHISPER, []);
expectPick("both", ["de", "ja"], [PARAKEET, QWEN], BOTH, null, ["ja"]);
// A model of the map that writes no text (Nemotron only shows the words).
expectPick("live only", ["ja"], [NEMOTRON], mapOf(ALL, [NEMOTRON]), null, [
  "ja",
]);
// A catalog id the app doesn't know is no model.
expectPick(
  "unknown",
  ["de"],
  ["not-in-the-catalog"],
  mapOf([model("x", "not-in-the-catalog")], ["x"]),
  null,
  ["de"],
);
// Without a map the server's way has no model.
expectPick("no map", ["de"], [PARAKEET], null, null, ["de"]);
// A language code as the app may give it with a region finds its entry.
expectPick("region", ["ja-JP"], [QWEN], JAPANESE, QWEN, []);

// What the choice starts on (230 b): the server where this computer has no
// GPU or doesn't run DanyWhere's own model, else this computer; this
// computer wherever the server doesn't write a language chosen.
const starts = (
  tier: "accelerated" | "cpu",
  local: boolean,
  missing: string[],
  way: "server" | "local",
) =>
  check(
    preselectedWay({
      tier,
      localModelRunsHere: local,
      serverMissing: missing,
    }) === way,
    `${tier}, own model ${local ? "runs" : "doesn't run"}, missing [${missing.join(", ")}]: expected ${way}`,
  );
starts("accelerated", true, [], "local");
starts("cpu", true, [], "server");
starts("accelerated", false, [], "server");
starts("cpu", false, [], "server");
starts("cpu", false, ["ja"], "local");
starts("accelerated", true, ["ja"], "local");

// 172 a: where speech models don't run (an Intel Mac, no AVX2), the choice
// starts on the server's way, also where the server lacks a language.
for (const missing of [[], ["ja"]])
  check(
    preselectedWay({
      tier: "accelerated",
      localModelRunsHere: true,
      serverMissing: missing,
      speechHere: false,
    }) === "server",
    `no speech models here, missing [${missing.join(", ")}]: expected server`,
  );
check(speechModelsRunHere("yes"), "yes: speech models run here");
check(!speechModelsRunHere("intel_mac"), "an Intel Mac runs none");
check(!speechModelsRunHere("without_avx2"), "a processor without AVX2 neither");
check(speechModelsRunHere(null), "unknown yet: as before");

// The way the choice goes.
const goes = (
  wanted: "server" | "local",
  lacks: string | null,
  here: boolean,
  expected: "server" | "local",
) =>
  check(
    chosenWayOf({ wanted, serverLacks: lacks, speechHere: here }) === expected,
    `wanted ${wanted}, server lacks ${lacks ?? "nothing"}, speech here ${here}: expected ${expected}`,
  );
goes("server", null, true, "server");
goes("local", null, true, "local");
goes("server", "Japanese", true, "local");
goes("local", null, false, "server");
goes("server", "Japanese", false, "server");
goes("local", "Japanese", false, "server");

// DanyWhere's own model runs here where the settings list its provider.
check(
  localModelRunsHere([{ id: "openai" }, { id: "local" }]),
  "the provider local means the own model runs here",
);
check(
  !localModelRunsHere([{ id: "openai" }, { id: "apple_intelligence" }]),
  "without the provider local it doesn't",
);
check(!localModelRunsHere(undefined), "without settings it doesn't");

// The console is named by its host.
check(
  consoleSite("https://account.danywhere.net") === "account.danywhere.net",
  `the console's site: ${consoleSite("https://account.danywhere.net")}`,
);
check(
  consoleSite("https://account.danywhere.net/realms/x/") ===
    "account.danywhere.net",
  "a path is left out",
);
check(consoleSite("not a url") === "not a url", "no URL stays as it is");

if (failures.length) {
  console.error(`serverWay: ${failures.length} checks failed`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log("serverWay: all checks passed");
