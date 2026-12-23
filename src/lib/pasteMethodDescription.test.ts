// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/pasteMethodDescription.test.ts
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { pasteMethodDescriptionKey } from "./pasteMethodDescription";

const LOCALES = fileURLToPath(new URL("../i18n/locales/", import.meta.url));

const read = (language: string): unknown =>
  JSON.parse(readFileSync(`${LOCALES}${language}/translation.json`, "utf8"));

const english = read("en");
const languages = readdirSync(LOCALES, { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name);

/** The text under `key` in `locale` (English), or `undefined`. */
const text = (key: string, locale: unknown = english): unknown =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      locale,
    );

const MACOS = "settings.advanced.pasteMethod.descriptionMacos";
const OTHERS = "settings.advanced.pasteMethod.description";
const PASTE_LAST =
  "settings.general.shortcut.bindings.paste_last_transcript.description";

const cases: Array<[string, () => void]> = [
  [
    "macOS gets a text of its own",
    () => assert.equal(pasteMethodDescriptionKey("macos"), MACOS),
  ],
  [
    "Windows keeps Handy's key",
    () => assert.equal(pasteMethodDescriptionKey("windows"), OTHERS),
  ],
  [
    "Linux keeps Handy's key",
    () => assert.equal(pasteMethodDescriptionKey("linux"), OTHERS),
  ],
  [
    "an unknown system keeps Handy's key",
    () => assert.equal(pasteMethodDescriptionKey("unknown"), OTHERS),
  ],
  [
    "every key has an English text",
    () => {
      for (const os of ["macos", "windows", "linux", "unknown"] as const) {
        const value = text(pasteMethodDescriptionKey(os));
        assert.equal(typeof value, "string", `${os}: no text`);
        assert.ok((value as string).trim().length > 0, `${os}: empty text`);
      }
    },
  ],
  [
    // macOS offers only the clipboard (Cmd+V) and None.
    "the macOS text explains its two options and not Direct",
    () => {
      const value = String(text(pasteMethodDescriptionKey("macos")));
      assert.match(value, /Clipboard \(Cmd\+V\)/);
      assert.match(value, /None/);
      assert.match(value, /Accessibility/);
      assert.doesNotMatch(value, /Direct/);
    },
  ],
  [
    // Without Accessibility DanyWhere's input source comes first and a
    // macOS service only after it, so neither text names the service.
    "neither the paste method nor Paste Last Transcript names a macOS service",
    () => {
      for (const key of [MACOS, PASTE_LAST]) {
        assert.doesNotMatch(String(text(key)), /macOS service/i, key);
      }
    },
  ],
  [
    // No language has another reason to write "macOS" in these two texts.
    "nor do they in any other language",
    () => {
      assert.ok(languages.length > 1, "no other language found");
      const naming = languages.flatMap((language) => {
        const locale = read(language);
        return [MACOS, PASTE_LAST]
          .filter((key) => /macOS/i.test(String(text(key, locale))))
          .map((key) => `${language}: ${key}`);
      });
      assert.equal(naming.length, 0, `${naming.length}: ${naming.join(", ")}`);
    },
  ],
  [
    "the Windows/Linux text explains every option offered there",
    () => {
      const value = String(text(pasteMethodDescriptionKey("windows")));
      for (const option of [
        "Clipboard (Ctrl+V)",
        "Ctrl+Shift+V",
        "Shift+Insert",
        "Direct",
        "External Script (Linux only)",
        "None",
      ]) {
        assert.ok(value.includes(option), `does not name ${option}`);
      }
      assert.doesNotMatch(value, /Accessibility/);
    },
  ],
];

let failed = 0;
for (const [name, check] of cases) {
  try {
    check();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}: ${(error as Error).message.split("\n")[0]}`);
  }
}
if (failed > 0) {
  console.error(
    `pasteMethodDescription: ${failed} of ${cases.length} checks failed`,
  );
  process.exit(1);
}
console.log(`pasteMethodDescription: all ${cases.length} checks passed`);
