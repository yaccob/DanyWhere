// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/localModelOffer.test.ts
//
// DanyWhere: the local model offer by computer and language (sidecar qa
// 2026-12-04_1800, part D): which model the menu greys out and why, the
// lines it shows from the numbers in any number of languages, and what the
// setup reads of the offer. Texts are the real English and German locales.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type {
  LocalModelOffer,
  LocalModelStatus,
  OfferedLanguage,
  OfferedModel,
} from "@/bindings";
import {
  fitText,
  localModelBlock,
  localModelListed,
  localOfferOf,
  offerLines,
  offeredModel,
  suggestedForText,
  type Translate,
} from "./localModelOffer";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

/** `t` over a real locale file, with `{{name}}` filled in. */
const translator = (language: string): Translate => {
  const tree = JSON.parse(
    readFileSync(
      new URL(
        `../../i18n/locales/${language}/translation.json`,
        import.meta.url,
      ),
      "utf8",
    ),
  );
  return (key, options = {}) => {
    let node: unknown = tree;
    for (const part of key.split(".")) {
      node = (node as Record<string, unknown> | undefined)?.[part];
    }
    if (typeof node !== "string") return key;
    return node.replace(/\{\{(\w+)\}\}/g, (_, name: string) =>
      String(options[name] ?? `{{${name}}}`),
    );
  };
};
const en = translator("en");
const de = translator("de");

const language = (
  code: string,
  instructions: number | null,
  more: Partial<OfferedLanguage> = {},
): OfferedLanguage => ({
  language: code,
  instructions,
  cleanup: instructions === null ? null : 1,
  seconds: instructions === null ? null : 1.9,
  level:
    instructions === null
      ? null
      : instructions >= 0.7
        ? "well"
        : instructions >= 0.5
          ? "partly"
          : "hardly",
  cleans_up: instructions !== null,
  measured: instructions !== null,
  own_numbers: instructions !== null,
  replaced_by: null,
  ...more,
});

const model = (
  id: string,
  languages: OfferedLanguage[],
  more: Partial<OfferedModel> = {},
): OfferedModel => ({
  model_id: id,
  rank: 1,
  fit: "gpu",
  fits: true,
  offered: true,
  suitable: true,
  languages,
  shortage: null,
  ...more,
});

const status = (more: Partial<LocalModelStatus> = {}): LocalModelStatus => ({
  model_id: "gemma-4-12b",
  name: "Gemma 4 12B",
  size_bytes: 6_975_879_296,
  suggested: true,
  downloaded: false,
  partial_bytes: 0,
  downloading: false,
  download_id: "local-llm:gemma-4-12b",
  unavailable: null,
  free_disk_bytes: null,
  activity: { state: "idle" },
  ...more,
});

const offer = (
  models: OfferedModel[],
  more: Partial<LocalModelOffer> = {},
): LocalModelOffer => ({
  models,
  suggested: models.find((m) => m.fits && m.suitable)?.model_id ?? null,
  default_model: "gemma-4-12b",
  user_languages: models[0]?.languages.map((l) => l.language) ?? ["en"],
  prompt_languages: ["en"],
  ...more,
});

// --- a model for the graphics only (Gemma 4 26B-A4B on this computer)

const large = (more: Partial<OfferedModel> = {}): OfferedModel =>
  model("gemma-4-26b-a4b-local", [language("de", null)], {
    rank: 3,
    suitable: false,
    ...more,
  });

check("on the processor only, a model for the graphics says so", () => {
  const onCpu = large({ fit: "cpu", fits: false, offered: false });
  assert.equal(localModelBlock(status(), onCpu), "graphics");
  assert.equal(
    fitText(onCpu, "graphics", en),
    "too little graphics memory on this computer",
  );
  assert.equal(
    fitText(onCpu, "graphics", de),
    "zu wenig Grafikspeicher auf diesem Computer",
  );
  // Not judged: too little memory, as for any model the rule rules out.
  const unjudged = large({
    fit: "too_little_memory",
    fits: false,
    offered: false,
  });
  assert.equal(localModelBlock(status(), unjudged), "memory");
  // On the graphics it fits as any model does.
  assert.equal(localModelBlock(status(), large()), null);
  assert.equal(fitText(large(), null, en), "fits this computer");
});

check(
  "a model not offered is listed only where it is already here or chosen",
  () => {
    const notOffered = large({ fit: "cpu", fits: false, offered: false });
    const id = "gemma-4-26b-a4b-local";
    const here = (more: Partial<LocalModelStatus> = {}) =>
      status({ model_id: id, suggested: false, ...more });
    assert.equal(localModelListed(here(), notOffered, ""), false);
    assert.equal(localModelListed(here(), notOffered, "gemma-4-12b"), false);
    assert.equal(
      localModelListed(here({ downloaded: true }), notOffered, ""),
      true,
    );
    assert.equal(
      localModelListed(here({ partial_bytes: 5 }), notOffered, ""),
      true,
    );
    assert.equal(
      localModelListed(here({ downloading: true }), notOffered, ""),
      true,
    );
    assert.equal(localModelListed(here(), notOffered, ` ${id} `), true);
    // Offered, or before the offer said anything: listed, as every model was.
    assert.equal(localModelListed(here(), large(), ""), true);
    assert.equal(localModelListed(here(), null, ""), true);
    assert.equal(
      localModelListed(status(), model("gemma-4-12b", []), ""),
      true,
    );
  },
);

check(
  "a fitting model nobody measured is no reason to blame the languages",
  () => {
    const twelve = model("gemma-4-12b", [language("de", 0.9)], {
      fit: "too_little_memory",
      fits: false,
    });
    assert.deepEqual(localOfferOf(offer([twelve, large()])), {
      model: null,
      why: "memory",
      languages: [],
    });
  },
);

// --- which entry, and whether the menu greys it out

check("the offer's entry of a model, none before the offer", () => {
  const a = model("a", []);
  assert.equal(offeredModel(offer([a, model("b", [])]), "a"), a);
  assert.equal(offeredModel(offer([a]), "x"), null);
  assert.equal(offeredModel(null, "a"), null);
  assert.equal(offeredModel(offer([a]), null), null);
});

check("the offer decides memory and disk", () => {
  assert.equal(localModelBlock(status(), model("a", [])), null);
  assert.equal(
    localModelBlock(
      status(),
      model("a", [], { fit: "too_little_memory", fits: false }),
    ),
    "memory",
  );
  assert.equal(
    localModelBlock(
      status(),
      model("a", [], { fit: "too_little_disk", fits: false }),
    ),
    "disk",
  );
  // The memory rule said too little, Sharplight said it fits: it fits.
  assert.equal(
    localModelBlock(
      status({ unavailable: "too_little_memory" }),
      model("a", [], { fit: "gpu", fits: true }),
    ),
    null,
  );
});

check("other reasons stay the status's", () => {
  for (const reason of [
    "not_this_platform",
    "processor_too_old",
    "no_helper",
    "does_not_fit",
  ] as const) {
    assert.equal(
      localModelBlock(status({ unavailable: reason }), model("a", [])),
      reason,
    );
  }
});

check("without an offer the status alone, as before", () => {
  assert.equal(localModelBlock(status(), null), null);
  assert.equal(
    localModelBlock(status({ unavailable: "too_little_memory" }), null),
    "memory",
  );
  assert.equal(
    localModelBlock(status({ unavailable: "no_helper" }), null),
    "no_helper",
  );
});

check("the short form of whether it fits", () => {
  assert.equal(fitText(model("a", []), null, en), "fits this computer");
  assert.equal(
    fitText(model("a", [], { fit: "cpu" }), null, en),
    "fits this computer",
  );
  // Only the memory rule let it through: nothing said.
  assert.equal(fitText(model("a", [], { fit: "unknown" }), null, en), null);
  assert.equal(
    fitText(
      model("a", [], { fit: "too_little_memory", fits: false }),
      "memory",
      en,
    ),
    "too little memory on this computer",
  );
  assert.equal(
    fitText(
      model("a", [], { fit: "too_little_disk", fits: false }),
      "disk",
      en,
    ),
    "too little free space on this computer",
  );
  assert.equal(fitText(null, null, en), null);
  assert.equal(
    fitText(null, "memory", en),
    "too little memory on this computer",
  );
  assert.equal(
    fitText(
      model("a", [], { fit: "too_little_memory", fits: false }),
      "memory",
      de,
    ),
    "zu wenig Arbeitsspeicher auf diesem Computer",
  );
});

// --- the lines from the numbers

check("one language, well", () => {
  assert.deepEqual(offerLines(model("a", [language("de", 0.75)]), en, "en"), [
    "Follows spoken instructions well in German",
  ]);
});

check("German and Japanese, as the plan's example", () => {
  const a = model("a", [language("de", 0.75), language("ja", 0.2)]);
  assert.deepEqual(offerLines(a, en, "en"), [
    "Follows spoken instructions well in German and hardly in Japanese",
  ]);
  assert.deepEqual(offerLines(a, de, "de"), [
    "Befolgt gesprochene Anweisungen auf Deutsch gut und auf Japanisch kaum",
  ]);
});

check("six measured languages, grouped by level in the user's order", () => {
  const a = model("a", [
    language("de", 0.9),
    language("en", 0.7),
    language("es", 0.69),
    language("hu", 0.5),
    language("ja", 0.49),
    language("zh", 0),
  ]);
  assert.deepEqual(offerLines(a, en, "en"), [
    "Follows spoken instructions well in German and English, partly in Spanish and Hungarian, and hardly in Japanese and Chinese",
  ]);
  assert.deepEqual(offerLines(a, de, "de"), [
    "Befolgt gesprochene Anweisungen auf Deutsch und Englisch gut, auf Spanisch und Ungarisch teilweise und auf Japanisch und Chinesisch kaum",
  ]);
});

check("languages nobody measured are named as such, not given a level", () => {
  const a = model("a", [
    language("de", 0.75),
    language("ko", 0.2, {
      measured: false,
      own_numbers: false,
      replaced_by: "en",
    }),
    language("pt-BR", 0.6, {
      measured: false,
      own_numbers: false,
      replaced_by: "pt",
    }),
  ]);
  assert.deepEqual(offerLines(a, en, "en"), [
    "Follows spoken instructions well in German",
    "Not measured in Korean and Portuguese (Brazil) yet",
  ]);
  assert.deepEqual(offerLines(a, de, "de"), [
    "Befolgt gesprochene Anweisungen auf Deutsch gut",
    "Auf Koreanisch und Portugiesisch (Brasilien) noch nicht gemessen",
  ]);
});

check("only unmeasured languages: just that", () => {
  const a = model("a", [
    language("en", 0.75, {
      measured: false,
      own_numbers: false,
      replaced_by: "de",
    }),
  ]);
  assert.deepEqual(offerLines(a, en, "en"), ["Not measured in English yet"]);
});

check(
  "a language's own numbers with a prompt language stood in still count",
  () => {
    const a = model("a", [
      language("de", 0.75, { measured: false, own_numbers: true }),
    ]);
    assert.deepEqual(offerLines(a, en, "en"), [
      "Follows spoken instructions well in German",
    ]);
  },
);

check("where it cleans up unreliably, it says so", () => {
  const a = model(
    "a",
    [
      language("de", 0.9),
      language("hu", 0.8, { cleans_up: false, cleanup: 0.8 }),
    ],
    { suitable: false },
  );
  assert.deepEqual(offerLines(a, en, "en"), [
    "Follows spoken instructions well in German and Hungarian",
    "Cleans up dictations unreliably in Hungarian",
  ]);
});

check("a language without any numbers counts as not measured", () => {
  const a = model("a", [language("de", null)]);
  assert.deepEqual(offerLines(a, en, "en"), ["Not measured in German yet"]);
});

check("no entry, no lines", () => {
  assert.deepEqual(offerLines(null, en, "en"), []);
});

// --- what the setup reads

check("the setup's model is the offer's suggestion", () => {
  const a = model("gemma-4-e4b", [language("de", 0.42)]);
  assert.deepEqual(localOfferOf(offer([a])), { model: "gemma-4-e4b" });
  assert.equal(localOfferOf(null), undefined);
});

check("none suggested: too little memory", () => {
  const big = model("big", [language("de", 0.9)], {
    fit: "too_little_memory",
    fits: false,
  });
  assert.deepEqual(localOfferOf(offer([big])), {
    model: null,
    why: "memory",
    languages: [],
  });
});

check("none suggested, one would fit the memory but not the disk: disk", () => {
  const big = model("big", [language("de", 0.9)], {
    fit: "too_little_memory",
    fits: false,
  });
  const full = model("full", [language("de", 0.9)], {
    fit: "too_little_disk",
    fits: false,
  });
  assert.deepEqual(localOfferOf(offer([big, full])), {
    model: null,
    why: "disk",
    languages: [],
  });
});

check("none suggested, the fitting ones clean up badly: the languages", () => {
  const a = model(
    "a",
    [
      language("de", 0.9),
      language("hu", 0.8, { cleans_up: false }),
      language("ja", 0.8, { cleans_up: false }),
    ],
    { suitable: false },
  );
  const b = model(
    "b",
    [
      language("de", 0.9),
      language("hu", 0.8),
      language("ja", 0.8, { cleans_up: false }),
    ],
    { suitable: false },
  );
  assert.deepEqual(localOfferOf(offer([a, b])), {
    model: null,
    why: "languages",
    languages: ["ja"],
  });
});

check("the reason for the suggestion names the user's languages", () => {
  const a = model("a", [language("de", 0.75), language("ja", 0.5)]);
  const o = offer([a]);
  assert.equal(
    suggestedForText(o, en, "en"),
    "Suggested for this computer and for dictating in German and Japanese.",
  );
  assert.equal(
    suggestedForText(o, de, "de"),
    "Für diesen Computer und Diktate auf Deutsch und Japanisch vorgeschlagen.",
  );
});

if (failures.length > 0) {
  for (const failure of failures) console.error(`FAIL ${failure}`);
  console.error(
    `postProcessSetup/localModelOffer: ${failures.length} of ${total} checks failed (${total - failures.length} passed)`,
  );
  process.exit(1);
}
console.log(`postProcessSetup/localModelOffer: all ${total} checks passed`);
