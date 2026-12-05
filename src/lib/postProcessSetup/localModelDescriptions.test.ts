// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/localModelDescriptions.test.ts
//
// DanyWhere: the model menu of the provider "DanyWhere (local)" says what
// each model is good for (user, 2026-12-04: "bitte eine Beschreibung für
// jedes Modell"). The models come from the backend's catalog file
// (`src-tauri/crates/danywhere-core/data/local-models.toml`, read by the
// core's `local_models` since 2026-12-04; `local_llm/catalog.rs` before),
// their texts from the locales: this reads the catalog's ids and fails when
// one has no English description, so a model added to the catalog can't go
// without one. `check:translations` then asks for it in every other locale.
//
// Since the menu shows a line from the measured numbers under each model
// (sidecar qa 2026-12-04_1800, part D), a description says only what the
// numbers don't (user, 2026-12-04 20:38): never "Recommended", as the offer
// may suggest another model, and nothing about spoken instructions, which
// the numbers' line says per language. A model with nothing left to say is
// listed in `WITHOUT_TEXT`, on purpose, so a new catalog model still needs a
// decision.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { localModelDescriptionKey } from "./localModels";

const HERE = join(fileURLToPath(import.meta.url), "..");
const ROOT = join(HERE, "../../..");
const english = JSON.parse(
  readFileSync(join(ROOT, "src/i18n/locales/en/translation.json"), "utf8"),
);
const catalog = readFileSync(
  join(ROOT, "src-tauri/crates/danywhere-core/data/local-models.toml"),
  "utf8",
);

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

/** The ids of the models the catalog offers: the `id = "…"` of every
 * `[[model]]` table (a measurement names its model as `model = "…"`). */
const catalogIds = (): string[] =>
  catalog
    .split(/^\[\[model\]\]\s*$/m)
    .slice(1)
    .map((table) => /^id\s*=\s*"([^"]+)"/m.exec(table)?.[1])
    .filter((id): id is string => id !== undefined);

/** The English text at `key`, if there is one. */
const englishAt = (key: string): unknown =>
  key
    .split(".")
    .reduce<unknown>(
      (tree, part) =>
        tree && typeof tree === "object"
          ? (tree as Record<string, unknown>)[part]
          : undefined,
      english,
    );

const DESCRIPTIONS = "settings.postProcessing.setup.local.models";

/** Catalog models whose description was dropped on purpose: what it said,
 * the measured numbers and the menu's size and fit say now. Gemma 4 12B:
 * "Recommended" no longer holds where the offer suggests another model,
 * how well it follows spoken instructions is the numbers' line, and that
 * Gemma 4 E4B is twice as fast already stands under that one. */
const WITHOUT_TEXT = new Set(["gemma-4-12b"]);

/** Words a description must not use: what the numbers or the offer say. */
const NUMBERS_SAY = [/recommended/i, /instruction/i];

/** Every English description, by its key segment. */
const englishDescriptions = (): Record<string, string> => {
  const texts = englishAt(DESCRIPTIONS);
  assert.ok(texts && typeof texts === "object", `${DESCRIPTIONS} missing`);
  return Object.fromEntries(
    Object.entries(texts as Record<string, { description?: unknown }>).map(
      ([segment, entry]) => [segment, String(entry.description ?? "")],
    ),
  );
};

check("the catalog's ids are found", () => {
  const ids = catalogIds();
  assert.ok(ids.includes("gemma-4-12b"), `found ${JSON.stringify(ids)}`);
  assert.ok(!ids.includes("test-a"), "the test models count too");
});

check(
  "every catalog model has an English description, or none on purpose",
  () => {
    const missing = catalogIds().filter((id) => {
      if (WITHOUT_TEXT.has(id)) return false;
      const text = englishAt(localModelDescriptionKey(id));
      return typeof text !== "string" || text.trim() === "";
    });
    assert.deepEqual(missing, []);
  },
);

check("a model without a text on purpose has none", () => {
  const described = [...WITHOUT_TEXT].filter(
    (id) => englishAt(localModelDescriptionKey(id)) !== undefined,
  );
  assert.deepEqual(described, []);
});

check("a model without a text on purpose is in the catalog", () => {
  const ids = new Set(catalogIds());
  assert.deepEqual(
    [...WITHOUT_TEXT].filter((id) => !ids.has(id)),
    [],
  );
});

check("no description says what the numbers or the offer say", () => {
  const saying = Object.entries(englishDescriptions())
    .filter(([, text]) => NUMBERS_SAY.some((word) => word.test(text)))
    .map(([segment, text]) => `${segment}: ${text}`);
  assert.deepEqual(saying, []);
});

check("Gemma 4 E4B: only that it is twice as fast as Gemma 4 12B", () => {
  assert.equal(
    englishAt(localModelDescriptionKey("gemma-4-e4b")),
    "Twice as fast as Gemma 4 12B",
  );
});

check("no two catalog models share a description key", () => {
  const keys = catalogIds().map(localModelDescriptionKey);
  assert.equal(new Set(keys).size, keys.length);
});

check("no English description of a model the catalog lacks", () => {
  const known = new Set(catalogIds().map(localModelDescriptionKey));
  const texts = englishAt(DESCRIPTIONS);
  assert.ok(texts && typeof texts === "object", `${DESCRIPTIONS} missing`);
  const orphans = Object.keys(texts as object)
    .map((segment) => `${DESCRIPTIONS}.${segment}.description`)
    .filter((key) => !known.has(key));
  assert.deepEqual(orphans, []);
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(
  `postProcessSetup/localModelDescriptions: all ${total} checks passed`,
);
