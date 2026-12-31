// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/appendText.test.ts
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import type { AppendKey, AppendPart } from "../bindings";
import {
  NO_KEY,
  appendKeyLabel,
  describeAppend,
  keySlotOptions,
  keysWithChoice,
} from "./appendText";
import en from "../i18n/locales/en/translation.json";
import de from "../i18n/locales/de/translation.json";

type Tree = { [key: string]: unknown };

/** i18next's lookup and {{name}} interpolation, enough for these strings. */
const translator =
  (tree: Tree) =>
  (key: string, options: Record<string, unknown> = {}): string => {
    const found = key
      .split(".")
      .reduce<unknown>(
        (node, part) =>
          node && typeof node === "object" ? (node as Tree)[part] : undefined,
        tree,
      );
    if (typeof found !== "string") return `MISSING ${key}`;
    return found.replace(/\{\{(\w+)\}\}/g, (_, name: string) =>
      String(options[name]),
    );
  };

const t = translator(en as Tree);
const tDe = translator(de as Tree);

const space: AppendPart = { kind: "space" };
const enter: AppendPart = { kind: "key", key: "enter" };

/** What `KeyPlatform::offered_keys` offers on each system (append_text.rs). */
const MAC_KEYS: AppendKey[] = [
  "enter",
  "shift_enter",
  "cmd_enter",
  "ctrl_enter",
  "tab",
];
const PC_KEYS: AppendKey[] = ["enter", "shift_enter", "ctrl_enter", "tab"];

const cases: Array<[string, () => void]> = [
  [
    "an empty field says that nothing is appended",
    () => assert.equal(describeAppend([], t, "macos"), "Nothing is appended"),
  ],
  [
    "a space and Enter, as the design's example",
    () => {
      assert.equal(
        describeAppend([space, enter], t, "macos", "en"),
        "Space, then the ↩ key",
      );
      assert.equal(
        describeAppend([space, enter], tDe, "macos", "de"),
        "Leerzeichen, dann Taste ↩",
      );
    },
  ],
  [
    "text, new line and tab are named in their order",
    () =>
      assert.equal(
        describeAppend(
          [
            { kind: "text", text: "MfG" },
            { kind: "new_line" },
            { kind: "tab" },
          ],
          t,
          "macos",
          "en",
        ),
        "“MfG”, then new line, then tab character",
      ),
  ],
  [
    "a key alone starts with a capital letter",
    () =>
      assert.equal(
        describeAppend([{ kind: "key", key: "tab" }], t, "windows", "en"),
        "The Tab key",
      ),
  ],
  [
    "each key press is labelled as the app shows shortcuts on the system",
    () => {
      const labels = (os: "macos" | "windows" | "linux", tr = t) =>
        (
          ["enter", "shift_enter", "cmd_enter", "ctrl_enter", "tab"] as const
        ).map((key) => appendKeyLabel(key, os, tr));
      assert.deepEqual(labels("macos"), ["↩", "⇧↩", "⌘↩", "⌃↩", "⇥"]);
      assert.deepEqual(labels("windows"), [
        "Enter",
        "Shift+Enter",
        "Win+Enter",
        "Ctrl+Enter",
        "Tab",
      ]);
      assert.deepEqual(labels("linux", tDe), [
        "Eingabe",
        "Umschalt+Eingabe",
        "Super+Eingabe",
        "Strg+Eingabe",
        "Tab",
      ]);
    },
  ],
  [
    "the preview names a key press with the same label",
    () => {
      const cmd: AppendPart = { kind: "key", key: "cmd_enter" };
      const ctrl: AppendPart = { kind: "key", key: "ctrl_enter" };
      assert.equal(describeAppend([cmd], t, "macos", "en"), "The ⌘↩ key");
      assert.equal(describeAppend([cmd], tDe, "macos", "de"), "Taste ⌘↩");
      assert.equal(
        describeAppend([space, ctrl], t, "windows", "en"),
        "Space, then the Ctrl+Enter key",
      );
    },
  ],
  // DanyWhere: each key press of the field has a selection of its own, so
  // "Tab, then Enter" can be chosen (user, 2026-12-11, 271 a: "Tab, dann
  // Enter"); one more after the last adds a key press.
  [
    "each key press's selection offers no key press first, then this system's",
    () => {
      const mac = keySlotOptions(MAC_KEYS, [], 0, t, "macos");
      assert.deepEqual(
        mac.map((option) => option.value),
        [NO_KEY, ...MAC_KEYS],
      );
      assert.deepEqual(
        mac.map((option) => option.label),
        ["No key press", "↩", "⇧↩", "⌘↩", "⌃↩", "⇥"],
      );
      const windows = keySlotOptions(PC_KEYS, ["tab"], 1, tDe, "windows");
      assert.deepEqual(
        windows.map((option) => option.label),
        ["Keine Taste", "Eingabe", "Umschalt+Eingabe", "Strg+Eingabe", "Tab"],
      );
      assert.ok(windows.every((option) => !option.description));
    },
  ],
  [
    "a stored key press this system doesn't offer stays as an extra entry of its own selection",
    () => {
      const keys: AppendKey[] = ["tab", "cmd_enter"];
      const second = keySlotOptions(PC_KEYS, keys, 1, tDe, "windows");
      assert.equal(second.length, PC_KEYS.length + 2);
      const kept = second[second.length - 1];
      assert.equal(kept.value, "cmd_enter");
      assert.equal(kept.label, "Win+Eingabe");
      assert.ok(kept.description && !kept.description.startsWith("MISSING"));
      // The first one is offered here: no extra entry.
      assert.equal(
        keySlotOptions(PC_KEYS, keys, 0, tDe, "windows").length,
        PC_KEYS.length + 1,
      );
    },
  ],
  [
    "a chosen key press takes its place; one after the last is added",
    () => {
      assert.deepEqual(keysWithChoice([], 0, "enter"), ["enter"]);
      assert.deepEqual(keysWithChoice(["tab"], 1, "enter"), ["tab", "enter"]);
      assert.deepEqual(keysWithChoice(["tab", "enter"], 0, "shift_enter"), [
        "shift_enter",
        "enter",
      ]);
    },
  ],
  [
    "no key press takes that one out, and the others keep their order",
    () => {
      assert.deepEqual(
        keysWithChoice(["tab", "enter", "ctrl_enter"], 1, NO_KEY),
        ["tab", "ctrl_enter"],
      );
      assert.deepEqual(keysWithChoice(["enter"], 0, NO_KEY), []);
      // The empty selection after the last one adds nothing.
      assert.deepEqual(keysWithChoice(["tab"], 1, NO_KEY), ["tab"]);
    },
  ],
  [
    "every locale describes the text's escapes and no key syntax",
    () => {
      const dir = new URL("../i18n/locales/", import.meta.url);
      const locales = readdirSync(dir);
      assert.equal(locales.length, 28);
      for (const locale of locales) {
        const tree = JSON.parse(
          readFileSync(new URL(`${locale}/translation.json`, dir), "utf8"),
        ) as Tree;
        const translate = translator(tree);
        // Since 2026-11-19 the "Append" field belongs to each end shortcut.
        const description = translate(`settings.endKeys.appendDescription`);
        for (const escape of ["\\s", "\\n", "\\t", "\\\\"]) {
          assert.ok(description.includes(escape), `${locale} ${escape}`);
        }
        assert.doesNotMatch(
          description,
          /\{[A-Za-z+]+\}|\\\{|\\\}|\{\{|MISSING/,
          locale,
        );
        for (const key of [
          "keyNone",
          "keyKept",
          "noAccessibility",
          "thenKey",
        ]) {
          const text = translate(`settings.advanced.appendText.${key}`);
          assert.ok(
            text.trim() && !text.startsWith("MISSING"),
            `${locale} ${key}`,
          );
        }
        const node = ((tree.settings as Tree).advanced as Tree)
          .appendText as Tree;
        for (const gone of ["errors", "notSaved"]) {
          assert.ok(!(gone in node), `${locale} still has ${gone}`);
        }
      }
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
  console.error(`appendText: ${failed} of ${cases.length} checks failed`);
  process.exit(1);
}
console.log(`appendText: all ${cases.length} checks passed`);
