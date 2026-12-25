// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/utils/keyNames.test.ts
//
// DanyWhere: key combinations shown as the system names them (user,
// 2026-11-22, design question 3a and point 6 no. 3 and 4 after ideas 1
// to 3). On macOS the symbols on the keys (⌃⌥⇧⌘, ↩), written together as
// the menus do; on Windows and Linux the names on the keys, translated and
// joined with "+" ("Strg+Umschalt+V"). A side shows only where it is kept.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import de from "../../i18n/locales/de/translation.json";
import en from "../../i18n/locales/en/translation.json";
import macNames from "../../../src-tauri/crates/danywhere-core/src/key_combo/mac_names_cases.json";
import {
  clipboardPasteKeys,
  ENGLISH_KEY_NAMES,
  formatKeyCombination,
  keycapLabel,
  keycapLabels,
  type KeyNameT,
  type OSType,
} from "./keyboard";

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

/** `t` over a locale file, as i18next does it: the key when it is missing. */
const translator =
  (locale: unknown): KeyNameT =>
  (key, options = {}) => {
    const text = key
      .split(".")
      .reduce<unknown>(
        (node, part) => (node as Record<string, unknown> | undefined)?.[part],
        locale,
      );
    if (typeof text !== "string") return key;
    return text.replace(/\{\{(\w+)\}\}/g, (_, name: string) =>
      String(options[name] ?? ""),
    );
  };
const deT = translator(de);
const enT = translator(en);

const shown = (keys: string, os: OSType, t?: KeyNameT) =>
  formatKeyCombination(keys, os, t);

// ---- macOS -------------------------------------------------------------

check("macOS writes the modifier symbols together", () => {
  assert.equal(shown("ctrl+option+d", "macos", deT), "⌥⌃D");
  assert.equal(shown("ctrl+option+shift+d", "macos", deT), "⌥⌃⇧D");
  assert.equal(shown("command+k", "macos", enT), "⌘K");
});

// DanyWhere (user, 2026-11-24): ⌥ before ⌃, so the first symbol already
// told an end with post-processing (⌥⌃↩), and since 2026-11-26 one that
// doesn't send (⌥↩); the rest as macOS's menus do.
check("macOS puts ⌥ first, then ⌃⇧⌘ as its menus do", () => {
  assert.equal(shown("ctrl+option+return", "macos", deT), "⌥⌃↩");
  assert.equal(shown("command+shift+option+ctrl+k", "macos", deT), "⌥⌃⇧⌘K");
  assert.equal(shown("command+shift+k", "macos", deT), "⇧⌘K");
  assert.equal(shown("shift+ctrl+x", "macos", deT), "⌃⇧X");
});

check("macOS shows Return, Tab, Delete and the arrows as symbols", () => {
  assert.equal(shown("ctrl+return", "macos", deT), "⌃↩");
  assert.equal(shown("ctrl+enter", "macos", deT), "⌃↩");
  assert.equal(shown("option+tab", "macos", deT), "⌥⇥");
  assert.equal(shown("command+delete", "macos", deT), "⌘⌫");
  assert.equal(shown("ctrl+up", "macos", deT), "⌃↑");
  assert.equal(shown("command+f5", "macos", deT), "⌘F5");
});

check("macOS names the space bar in the language of the interface", () => {
  assert.equal(shown("option+space", "macos", deT), "⌥ Leertaste");
  assert.equal(shown("option+space", "macos", enT), "⌥ Space");
  assert.equal(shown("fn+space", "macos", deT), "fn Leertaste");
});

check("macOS writes Escape as on the key", () => {
  assert.equal(shown("escape", "macos", deT), "esc");
  assert.equal(shown("f13", "macos", deT), "F13");
});

check("macOS shows a kept side in words", () => {
  assert.equal(shown("option_right", "macos", deT), "⌥ rechts");
  assert.equal(shown("option_right", "macos", enT), "Right ⌥");
  assert.equal(shown("ctrl_left+option_left", "macos", deT), "⌥ links ⌃ links");
  assert.equal(shown("ctrl_left+return", "macos", deT), "⌃ links ↩");
});

check("macOS names each case the tray's line is checked against too", () => {
  assert.ok(macNames.cases.length > 50);
  for (const { keys, en, de } of macNames.cases) {
    assert.equal(shown(keys, "macos", enT), en, `${keys} in English`);
    assert.equal(shown(keys, "macos", deT), de, `${keys} in German`);
  }
});

// ---- Windows and Linux -------------------------------------------------

check("Windows and Linux name the keys in the interface's language", () => {
  assert.equal(shown("ctrl+shift+v", "windows", deT), "Strg+Umschalt+V");
  assert.equal(shown("ctrl+shift+v", "linux", enT), "Ctrl+Shift+V");
  assert.equal(shown("ctrl+space", "linux", deT), "Strg+Leertaste");
  assert.equal(shown("ctrl+return", "windows", deT), "Strg+Eingabe");
  assert.equal(shown("ctrl+enter", "linux", deT), "Strg+Eingabe");
  assert.equal(shown("alt+shift+l", "windows", deT), "Alt+Umschalt+L");
});

check("Windows and Linux order the modifiers Ctrl, Alt, Shift, Win", () => {
  assert.equal(shown("shift+ctrl+x", "windows", enT), "Ctrl+Shift+X");
  assert.equal(shown("alt+ctrl+x", "linux", enT), "Ctrl+Alt+X");
  assert.equal(shown("super+shift+k", "linux", enT), "Shift+Super+K");
  assert.equal(shown("super+k", "windows", enT), "Win+K");
});

check("Windows and Linux name the editing keys as printed on them", () => {
  assert.equal(shown("escape", "windows", deT), "Esc");
  assert.equal(shown("ctrl+pageup", "windows", deT), "Strg+Bild auf");
  assert.equal(shown("ctrl+forwarddelete", "windows", deT), "Strg+Entf");
  // handy-keys (Windows) calls Backspace "delete", Tauri (Linux) the Delete key.
  assert.equal(shown("ctrl+delete", "windows", deT), "Strg+Rücktaste");
  assert.equal(shown("ctrl+delete", "linux", deT), "Strg+Entf");
  assert.equal(shown("ctrl+backspace", "linux", deT), "Strg+Rücktaste");
  assert.equal(shown("ctrl+home", "windows", deT), "Strg+Pos1");
});

check("a kept side shows in words off macOS too", () => {
  assert.equal(shown("alt_left+q", "windows", deT), "Alt links+Q");
  assert.equal(shown("alt_left+q", "windows", enT), "Left Alt+Q");
});

check("keypad keys say so", () => {
  assert.equal(shown("keypad1", "windows", deT), "Ziffernblock 1");
  assert.equal(shown("numpad 1", "linux", deT), "Ziffernblock 1");
  assert.equal(shown("keypad1", "macos", enT), "Keypad 1");
});

check("the English names without a translation are the locale's", () => {
  assert.deepEqual(ENGLISH_KEY_NAMES, (en as Record<string, unknown>).keyNames);
});

check("without a translation the names are English", () => {
  assert.equal(shown("ctrl+shift+v", "windows"), "Ctrl+Shift+V");
  assert.equal(shown("option+space", "macos"), "⌥ Space");
  assert.equal(shown("pageup", "linux"), "Page Up");
});

// ---- Paste method ------------------------------------------------------

check("the clipboard paste names its keys like a shortcut", () => {
  assert.equal(shown(clipboardPasteKeys("macos"), "macos", deT), "⌘V");
  assert.equal(shown(clipboardPasteKeys("windows"), "windows", deT), "Strg+V");
  assert.equal(shown(clipboardPasteKeys("linux"), "linux", enT), "Ctrl+V");
});

check("every locale's clipboard paste takes the keys whole", () => {
  const dir = new URL("../../i18n/locales/", import.meta.url);
  for (const locale of readdirSync(dir)) {
    const file = JSON.parse(
      readFileSync(new URL(`${locale}/translation.json`, dir), "utf8"),
    );
    const text: string =
      file.settings.advanced.pasteMethod.options.clipboard ?? "";
    assert.ok(
      text.includes("{{keys}}") && !text.includes("{{modifier}}"),
      `${locale}: ${text}`,
    );
  }
});

// ---- the keycaps of onboarding and the Append field ---------------------
// They name the keys as the shortcut fields do (qa 2026-11-22_1852, small
// follow-ups): the same words and symbols, in the same order.

check("the keycaps name the space bar in the language of the interface", () => {
  assert.deepEqual(keycapLabels("option+space", "macos", deT), [
    "⌥",
    "Leertaste",
  ]);
  assert.deepEqual(keycapLabels("ctrl+space", "windows", deT), [
    "Strg",
    "Leertaste",
  ]);
});

check("the keycaps show Return as the Mac's symbol", () => {
  assert.deepEqual(keycapLabels("ctrl+return", "macos", deT), ["⌃", "↩"]);
  assert.deepEqual(keycapLabels("super+enter", "macos", enT), ["⌘", "↩"]);
});

check("the keycaps translate the modifiers off macOS", () => {
  assert.deepEqual(keycapLabels("ctrl+shift+v", "windows", deT), [
    "Strg",
    "Umschalt",
    "V",
  ]);
  assert.deepEqual(keycapLabels("super+enter", "windows", enT), [
    "Win",
    "Enter",
  ]);
});

check("the keycaps order the modifiers as the shortcut fields do", () => {
  assert.deepEqual(keycapLabels("shift+ctrl+x", "macos", deT), ["⌃", "⇧", "X"]);
  assert.deepEqual(keycapLabels("ctrl+option+x", "macos", deT), [
    "⌥",
    "⌃",
    "X",
  ]);
});

check("a keycap label reads as the shortcut fields write it", () => {
  for (const [keys, os] of [
    ["ctrl+option+d", "macos"],
    ["option+space", "macos"],
    ["ctrl+shift+v", "windows"],
    ["ctrl+enter", "linux"],
  ] as const) {
    assert.equal(
      keycapLabel(keys, os, deT),
      formatKeyCombination(keys, os, deT),
      `${keys} on ${os}`,
    );
  }
});

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`keyNames: all ${total} checks passed`);
