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

check("the catalog's ids are found", () => {
  const ids = catalogIds();
  assert.ok(ids.includes("gemma-4-12b"), `found ${JSON.stringify(ids)}`);
  assert.ok(!ids.includes("test-a"), "the test models count too");
});

check("every catalog model has an English description", () => {
  const missing = catalogIds().filter((id) => {
    const text = englishAt(localModelDescriptionKey(id));
    return typeof text !== "string" || text.trim() === "";
  });
  assert.deepEqual(missing, []);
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
