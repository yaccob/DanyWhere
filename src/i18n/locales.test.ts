// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/locales.test.ts
import assert from "node:assert";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { LANGUAGE_METADATA } from "./languages";

type Tree = { [key: string]: unknown };

const localesDir = fileURLToPath(new URL("locales", import.meta.url));
const load = (lang: string): Tree =>
  JSON.parse(readFileSync(join(localesDir, lang, "translation.json"), "utf8"));

const leaves = (node: Tree, prefix = ""): [string, string][] =>
  Object.entries(node).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return value && typeof value === "object"
      ? leaves(value as Tree, path)
      : [[path, String(value)] as [string, string]];
  });

const english = new Map(leaves(load("en")));
const locales = readdirSync(localesDir).filter((name) =>
  existsSync(join(localesDir, name, "translation.json")),
);

// Every locale folder has its metadata, and every metadata entry its folder.
for (const lang of locales) {
  assert.ok(LANGUAGE_METADATA[lang], `${lang}: missing in languages.ts`);
}
for (const lang of Object.keys(LANGUAGE_METADATA)) {
  assert.ok(locales.includes(lang), `${lang}: no locale folder`);
}

// Languages added in DanyWhere come with every text of the app: each is
// offered under its own name, has its folder and every English key.
const ADDED = {
  sl: { name: "Slovenian", nativeName: "Slovenščina" },
  hu: { name: "Hungarian", nativeName: "Magyar" },
};
for (const [lang, names] of Object.entries(ADDED)) {
  const meta = LANGUAGE_METADATA[lang];
  const own = locales.includes(lang)
    ? new Map(leaves(load(lang)))
    : new Map<string, string>();
  assert.deepStrictEqual(
    {
      name: meta?.name,
      nativeName: meta?.nativeName,
      folder: locales.includes(lang),
      missing: [...english.keys()].filter((key) => !own.has(key)).length,
      extra: [...own.keys()].filter((key) => !english.has(key)).length,
    },
    { ...names, folder: true, missing: 0, extra: 0 },
    `${lang}: not offered with every text of the app`,
  );
}

// That every language keeps the placeholders of its English source is
// checked by scripts/check-translations.ts, for all of them.

console.log(`locales: ${locales.length} languages, ${english.size} keys`);
