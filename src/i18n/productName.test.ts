// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/productName.test.ts
//
// The locale files name the app "DanyWhere" themselves; nothing replaces a
// name when they load. "Handy" stays only where a text is about the project
// DanyWhere began as: the About page's credit and its donation row.
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { BRAND_NAME, UPSTREAM_NAME } from "../lib/constants/branding";

/** The keys whose text is about Handy, not about the running app. */
const UPSTREAM_REFERENCE_KEYS: ReadonlySet<string> = new Set([
  // The Donate button funds Handy.
  "settings.about.supportDevelopment.description",
  // About page row saying DanyWhere grew out of Handy and thanking its
  // makers, with a link to it.
  "settings.about.basedOn.title",
  "settings.about.basedOn.description",
  "settings.about.basedOn.button",
]);

const flatten = (
  node: Record<string, unknown>,
  prefix = "",
): [string, unknown][] =>
  Object.entries(node).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return value && typeof value === "object"
      ? flatten(value as Record<string, unknown>, path)
      : [[path, value] as [string, unknown]];
  });

const localesDir = fileURLToPath(new URL("locales", import.meta.url));
let strings = 0;
const namingHandy: string[] = [];

for (const lang of readdirSync(localesDir)) {
  const texts = new Map(
    flatten(
      JSON.parse(
        readFileSync(join(localesDir, lang, "translation.json"), "utf8"),
      ),
    ),
  );

  // Outside the exception keys no text names Handy, in any spelling and
  // inside a longer word too ("HANDY_DISABLE_UPDATER", "Handys").
  for (const [key, value] of texts) {
    if (typeof value !== "string" || UPSTREAM_REFERENCE_KEYS.has(key)) {
      continue;
    }
    strings += 1;
    if (/handy/i.test(value)) {
      namingHandy.push(`${lang}: ${key}: ${value}`);
    }
  }

  // Every exception key still names Handy.
  for (const key of UPSTREAM_REFERENCE_KEYS) {
    const value = texts.get(key);
    assert.ok(
      typeof value === "string" && value.includes(UPSTREAM_NAME),
      `${lang}: exception ${key} no longer names ${UPSTREAM_NAME}: ${value}`,
    );
  }

  // The About page tells the two projects apart: donations go to Handy, not
  // to DanyWhere ("help us" would suggest otherwise), and a row credits Handy
  // as the base with a link.
  for (const key of [
    "settings.about.supportDevelopment.description",
    "settings.about.basedOn.description",
  ]) {
    const value = texts.get(key);
    assert.ok(
      typeof value === "string" &&
        value.includes(BRAND_NAME) &&
        value.includes(UPSTREAM_NAME),
      `${lang}: ${key} must name both ${BRAND_NAME} and ${UPSTREAM_NAME}: ${value}`,
    );
  }
}

assert.ok(
  namingHandy.length === 0,
  `${namingHandy.length} of ${strings} texts name Handy:\n${namingHandy.slice(0, 20).join("\n")}`,
);

console.log(`product name: all checks passed (${strings} texts)`);
