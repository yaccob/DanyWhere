// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/memoryTexts.test.ts
//
// DanyWhere: whether a local model fits this computer is Sharplight's word
// per computer since the offer by computer and language (sidecar qa
// 2026-12-04_1800, part D), so a fixed amount of memory in a text was no
// longer true everywhere ("needs 16 GB, this Mac has 32 GB" where
// Sharplight said no). The user decided on 2026-12-04 20:38 that the fixed
// "16 GB" leaves the texts: the setup's texts may name this computer's
// memory (`{{memory}}`), never a limit of their own. This reads every
// locale's setup texts and fails on a figure of 16 in any script's digits,
// and on a memory text that lost this computer's amount.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = join(fileURLToPath(import.meta.url), "..");
const LOCALES = join(HERE, "../../i18n/locales");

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

type Tree = { [key: string]: Tree | string };

/** Every text under `tree` with its dotted key. */
const textsOf = (tree: Tree, prefix: string): [string, string][] =>
  Object.entries(tree).flatMap(([key, value]) =>
    typeof value === "string"
      ? [[`${prefix}.${key}`, value] as [string, string]]
      : textsOf(value, `${prefix}.${key}`),
  );

/** The setup's texts of the locale `code`. */
const setupTexts = (code: string): [string, string][] => {
  const tree = JSON.parse(
    readFileSync(join(LOCALES, code, "translation.json"), "utf8"),
  ) as Tree;
  const setup = ((tree.settings as Tree).postProcessing as Tree).setup as Tree;
  return textsOf(setup, "settings.postProcessing.setup");
};

/** 16 standing alone, in Latin, Arabic-Indic, Persian, Devanagari or
 * full-width digits. */
const SIXTEEN =
  /(?<![0-9٠-٩۰-۹०-९０-９])(16|١٦|۱۶|१६|１６)(?![0-9٠-٩۰-۹०-९０-９])/;

const locales = readdirSync(LOCALES).sort();

check("the locales are found", () => {
  assert.ok(locales.includes("en") && locales.includes("de"));
  assert.ok(locales.length >= 28, `only ${locales.length}`);
});

check("no setup text names a fixed amount of 16", () => {
  const named = locales.flatMap((code) =>
    setupTexts(code)
      .filter(([, text]) => SIXTEEN.test(text))
      .map(([key]) => `${code} ${key}`),
  );
  assert.deepEqual(named, []);
});

/** The texts that say this computer lacks memory: they keep its amount. */
const THIS_COMPUTERS_MEMORY = [
  "settings.postProcessing.setup.q3.tooLittleMemoryMac",
  "settings.postProcessing.setup.q3.tooLittleMemory",
  "settings.postProcessing.setup.local.unavailableBodyMac",
  "settings.postProcessing.setup.local.unavailableBody",
];

check("a text on too little memory names this computer's", () => {
  const lacking = locales.flatMap((code) => {
    const texts = new Map(setupTexts(code));
    return THIS_COMPUTERS_MEMORY.filter(
      (key) => !texts.get(key)?.includes("{{memory}}"),
    ).map((key) => `${code} ${key}`);
  });
  assert.deepEqual(lacking, []);
});

check("English: needs more memory than this computer has", () => {
  const texts = new Map(setupTexts("en"));
  assert.equal(
    texts.get("settings.postProcessing.setup.q3.this_computer"),
    "On this computer (slower, needs a lot of memory)",
  );
  assert.equal(
    texts.get("settings.postProcessing.setup.q3.tooLittleMemoryMac"),
    "On this computer: needs more memory than this Mac has ({{memory}}).",
  );
  assert.equal(
    texts.get("settings.postProcessing.setup.local.unavailableBody"),
    "A model on this computer needs more memory than this computer has ({{memory}}). A server of your own works, for example your company's.",
  );
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`postProcessSetup/memoryTexts: all ${total} checks passed`);
