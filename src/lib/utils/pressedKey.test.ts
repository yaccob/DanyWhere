// Standalone assert check. Run with: bun src/lib/utils/pressedKey.test.ts
//
// DanyWhere: the name a field stores for the key pressed, on keyboards that
// aren't English: it has to take that very key. The core's test of the same
// table (`key_combo::pressed_keys`) works out the names from the X server's
// lists.
import assert from "node:assert/strict";
import table from "../../../src-tauri/crates/danywhere-core/src/key_combo/pressed_keys_cases.json";
import { recordedKeyName } from "./keyboard";
import { pressedKey } from "./pressedKey";

const event = (value: Partial<KeyboardEvent>): KeyboardEvent =>
  value as KeyboardEvent;

const failures: string[] = [];
let total = 0;
const same = (what: string, got: unknown, expected: unknown) => {
  total += 1;
  if (got !== expected) failures.push(`${what}: ${got}, not ${expected}`);
};

for (const { name: layout, keys } of table.layouts) {
  const names = Object.fromEntries(keys.map((one) => [one.code, one.names]));
  for (const { code, key, keyCode, linux, windows } of keys) {
    const pressed = event({ code, key, keyCode });
    const at = `${layout}, ${code} (${key})`;
    const x11 = pressedKey(pressed, "linux", names);
    same(`${at} on Linux`, x11.refused ? null : x11.name, linux);
    const win = pressedKey(pressed, "windows", {});
    same(`${at} on Windows`, win.refused ? null : win.name, windows);
    // macOS registers places, and so does a system that told nothing.
    for (const os of ["macos", "linux"] as const) {
      const place = pressedKey(pressed, os, {});
      same(`${at} by place`, place.name, recordedKeyName(pressed, os));
      same(`${at} by place refused`, place.refused, false);
    }
  }
}

// What the field shows of a key it refuses never splits the combination.
same(
  "+",
  pressedKey(event({ code: "BracketRight", key: "+" }), "linux", {
    BracketRight: [],
  }).name,
  "plus",
);
// An input method's key and one without a virtual key go by their place.
for (const keyCode of [0, 229]) {
  const one = event({ code: "KeyY", key: "Process", keyCode });
  same(`virtual key ${keyCode}`, pressedKey(one, "windows", {}).name, "y");
}
// Keys that write nothing keep their names.
for (const [code, name] of [
  ["Numpad7", "keypad7"],
  ["F7", "f7"],
  ["Space", "space"],
  ["ControlLeft", "ctrl"],
] as const) {
  const one = event({ code, key: "", keyCode: 90 });
  same(code, pressedKey(one, "windows", {}).name, name);
  same(code, pressedKey(one, "linux", { KeyY: [] }).name, name);
}

assert.equal(
  failures.length,
  0,
  `${failures.length} of ${total} failed:\n${failures.join("\n")}`,
);
console.log(`pressedKey: all ${total} checks passed`);
