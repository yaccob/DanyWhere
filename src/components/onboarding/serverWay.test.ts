// DanyWhere: the rules of the onboarding's choice between DanyWhere's server
// and this computer (sidecar qa/2026-12-11_1340_onboarding-mit-server-skizze.md):
// which of the server's models the app takes for the languages (232, and the
// user's words of ~14:02 and ~14:11: the first model of one fixed order,
// Whisper before Parakeet Ultra, that the server offers and that speaks
// every language chosen; Whisper isn't in the room's offer while it loses
// text), and what the choice starts on (230 b).
import {
  SERVER_MODEL_ORDER,
  consoleSite,
  localModelRunsHere,
  preselectedWay,
  serverModelFor,
} from "./serverWay";

const WHISPER = "whisper-large-v3-turbo";
const PARAKEET = "parakeet-ultra";
const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";

const failures: string[] = [];
const check = (ok: boolean, what: string) => {
  if (!ok) failures.push(what);
};
const same = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);

/** The model's id and the missing languages, for comparing. */
const pickOf = (
  languages: string[],
  offered: string[],
  order: readonly string[] = SERVER_MODEL_ORDER,
) => {
  const pick = serverModelFor(languages, offered, order);
  return { model: pick.model?.id ?? null, missing: pick.missing };
};

const expectPick = (
  languages: string[],
  offered: string[],
  model: string | null,
  missing: string[],
  order: readonly string[] = SERVER_MODEL_ORDER,
) => {
  const got = pickOf(languages, offered, order);
  check(
    same(got, { model, missing }),
    `${languages.join("+")} with [${offered.join(", ")}] in the order [${order.join(", ")}]: expected ${JSON.stringify({ model, missing })}, got ${JSON.stringify(got)}`,
  );
};

// The order is set in one place: Whisper, then Parakeet Ultra.
check(
  same(SERVER_MODEL_ORDER, [WHISPER, PARAKEET]),
  `the order: ${JSON.stringify(SERVER_MODEL_ORDER)}`,
);

// The choice follows the order and nothing else: the same offer in another
// order gives another model.
expectPick(["de"], [WHISPER, PARAKEET], PARAKEET, [], [PARAKEET, WHISPER]);
expectPick(["ja"], [WHISPER, PARAKEET], WHISPER, [], [PARAKEET, WHISPER]);
// A model outside the order is never taken, even if it speaks them.
expectPick(["de"], [WHISPER], null, ["de"], [PARAKEET]);

// Whisper where the server offers it and it speaks every language chosen.
expectPick(["de"], [WHISPER, PARAKEET], WHISPER, []);
expectPick(["de"], [PARAKEET, WHISPER], WHISPER, []);
expectPick(["ja"], [WHISPER, PARAKEET], WHISPER, []);
expectPick(["de", "ja"], [WHISPER, PARAKEET], WHISPER, []);
// Without Whisper in the offer, the next model that speaks them.
expectPick(["de"], [PARAKEET], PARAKEET, []);
expectPick(["de", "en"], [PARAKEET], PARAKEET, []);
// No model of the offer writes Japanese: none, and Japanese is missing.
expectPick(["ja"], [PARAKEET], null, ["ja"]);
expectPick(["de", "ja"], [PARAKEET], null, ["ja"]);
expectPick(["ja", "ko"], [PARAKEET], null, ["ja", "ko"]);
// Nemotron only shows the words; it is never the model that writes text.
expectPick(["ja"], [NEMOTRON], null, ["ja"]);
expectPick(["de"], [NEMOTRON, PARAKEET], PARAKEET, []);
// An offer without any model writes none of them.
expectPick(["de"], [], null, ["de"]);
// Sharplight also lists Whisper under a catalog name; only the app's own
// names count, so the choice stays with Parakeet Ultra (the user's word of
// ~14:11: Whisper isn't taken while it loses text).
expectPick(
  ["de"],
  ["catalog.whisper-large-v3-turbo.Q8_0", PARAKEET],
  PARAKEET,
  [],
);
// An id the catalog doesn't know is no model.
expectPick(["de"], ["not-in-the-catalog", PARAKEET], PARAKEET, []);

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
