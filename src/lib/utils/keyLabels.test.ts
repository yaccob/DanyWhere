// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/utils/keyLabels.test.ts
//
// DanyWhere: a stored combination is shown with what is printed on its keys,
// by the labels the backend reads from the keyboard's layout, and the
// windows' own keys with their letters. The labels are those of the table the
// core's tests hold the program to (`key_combo::key_labels`).
import assert from "node:assert/strict";
import table from "../../../src-tauri/crates/danywhere-core/src/key_combo/key_labels_cases.json";
import { undoKeys } from "../windowKeys";
import { sizeKeys } from "../windowSize";
import { useKeyLabelsStore } from "../../stores/keyLabelsStore";
import {
  clipboardPasteKeys,
  formatKeyCombination,
  formatWindowKeys,
  keycapLabels,
  spokenKeyCombination,
  type OSType,
} from "./keyboard";

const labelsOf = (way: string, layout: string): Record<string, string> => {
  const found = table.cases.find(
    (one) =>
      one.way === way && one.layouts.length === 1 && one.layouts[0] === layout,
  );
  assert.ok(found, `no labels for ${layout}, ${way}`);
  return found.labels as Record<string, string>;
};

const use = (labels: Record<string, string>) =>
  useKeyLabelsStore.setState({ labels });

let checked = 0;
for (const { way, layout, os, stored, text } of table.shown) {
  use(labelsOf(way, layout));
  assert.equal(
    formatKeyCombination(stored, os as OSType),
    text,
    `${stored} on ${layout}, ${way}`,
  );
  checked += 1;
}
assert.ok(checked > 20);

// The same on every surface: the keycaps and the spoken name.
use(labelsOf("macos", "German (Mac)"));
assert.deepEqual(
  keycapLabels("ctrl+option+y", "macos", (key) => key),
  ["⌥", "⌃", "Z"],
);
assert.equal(
  spokenKeyCombination("ctrl+option+;", "macos"),
  "Option+Control+Ö",
);
// Several keys at once, a kept side.
assert.equal(formatKeyCombination("option_right+y+z", "macos"), "Right ⌥ ZY");

// A window's own keys go by the letter, also where that lies elsewhere.
assert.equal(
  undoKeys("macos", (key) => key),
  "⌘Z",
);
assert.equal(formatWindowKeys("ctrl+z", "windows"), "Ctrl+Z");
use(labelsOf("macos", "French (Mac)"));
assert.equal(formatWindowKeys("command+2", "macos"), "⌘2");
assert.equal(formatWindowKeys("command+,", "macos"), "⌘,");
assert.equal(sizeKeys("macos", (key) => key).normal, "⌘0");
assert.equal(formatWindowKeys(clipboardPasteKeys("macos"), "macos"), "⌘V");

// Without a layout, as before.
use({});
assert.equal(formatKeyCombination("ctrl+y", "macos"), "⌃Y");
assert.equal(formatKeyCombination("ctrl+;", "macos"), "⌃;");

console.log(`keyLabels: ${checked} combinations, all as printed`);
