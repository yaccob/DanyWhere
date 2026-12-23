// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/trayHistory.test.ts
//
// Two texts say how to copy a dictation that wasn't inserted: the notice after
// a spoken instruction that failed, and the setting "Dictation Shortcut Also
// Inserts" of a Mac without Accessibility. Both lead to the tray menu's line
// that opens History, where each entry has a copy button, since the shortcut
// that copies ("End Without Inserting") has no combination out of the box on
// macOS and Linux. They name that line, and the shortcut that inserts, exactly
// as the same language names them, so a line that is renamed or goes takes its
// mentions along.
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const dir = fileURLToPath(new URL("locales/", import.meta.url));

const valueAt = (tree: Tree, path: string): string => {
  let node: unknown = tree;
  for (const part of path.split(".")) node = (node as Tree)[part];
  assert.equal(typeof node, "string", `${path} is a text`);
  return node as string;
};

const PASTE_LAST =
  "settings.general.shortcut.bindings.paste_last_transcript.name";

/** Each text with the names it has to hold. */
const NAMES_IN: [string, string[]][] = [
  ["errors.instructionTranscriptionFailed", ["tray.openHistory", PASTE_LAST]],
  ["settings.general.dictationKeyInserts.description", ["tray.openHistory"]],
];

const locales = readdirSync(dir).sort();
assert.equal(locales.length, 28);

const missing: string[] = [];
for (const locale of locales) {
  const tree = JSON.parse(
    readFileSync(`${dir}${locale}/translation.json`, "utf8"),
  ) as Tree;
  for (const [key, names] of NAMES_IN) {
    const text = valueAt(tree, key);
    for (const name of names) {
      const said = valueAt(tree, name);
      if (!text.includes(said))
        missing.push(`${locale}: ${key} doesn't name "${said}"`);
    }
  }
}

assert.deepEqual(missing, []);
console.log(`ok: ${locales.length} locales name the tray's line to History`);
