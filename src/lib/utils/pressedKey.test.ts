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

// Generated keyboards against a second description of the plugin: a name is
// right when the plugin's own search ends at the key pressed.
const PLACES = [
  ...new Set(table.layouts.flatMap(({ keys }) => keys.map((k) => k.code))),
];
let seed = 674;
const below = (n: number) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return Math.floor((seed / 2147483648) * n);
};
const SIGNS = "`-=[]\\;,./";
const NAMES = [..."abcdefghijklmnopqrstuvwxyz0123456789", ...SIGNS];
const SAID = [...NAMES, ..."ABYZ!@ßöÜ+ыΩ", "Dead", "Process", "Unidentified"];

// Windows: `key_to_vk` of global-hotkey, with the values of WinUser.h.
const WIN_USER_H: Record<string, number> = {
  "=": 0xbb,
  ",": 0xbc,
  "-": 0xbd,
  ".": 0xbe,
  ";": 0xba,
  "/": 0xbf,
  "`": 0xc0,
  "[": 0xdb,
  "\\": 0xdc,
  "]": 0xdd,
  "'": 0xde,
};
const registered = (name: string) =>
  WIN_USER_H[name] ?? name.toUpperCase().charCodeAt(0);
const TAKEN = [...NAMES, "'"].map(registered);
for (let i = 0; i < 20000; i += 1) {
  const keyCode = i < 256 ? i : 1 + below(255);
  if (keyCode === 0 || keyCode === 229) continue;
  const code = PLACES[below(PLACES.length)];
  const key = SAID[below(SAID.length)];
  const got = pressedKey(event({ code, key, keyCode }), "windows", {});
  const what = `virtual key ${keyCode} at ${code} (${key})`;
  same(`${what} refused`, got.refused, !TAKEN.includes(keyCode));
  if (!got.refused) same(what, registered(got.name), keyCode);
}

// X11: the first key with the capital letter or the sign in any column.
for (let i = 0; i < 400; i += 1) {
  const columns = 1 + below(6);
  const rows = PLACES.map(() =>
    Array.from({ length: columns }, () => NAMES[below(NAMES.length)]),
  );
  const ends = (name: string) => rows.findIndex((row) => row.includes(name));
  const names = Object.fromEntries(
    PLACES.map((code, at) => [code, NAMES.filter((n) => ends(n) === at)]),
  );
  for (const [at, code] of PLACES.entries()) {
    for (const says of rows[at]) {
      const key = below(2) ? says : says.toUpperCase();
      const got = pressedKey(event({ code, key }), "linux", names);
      const what = `keyboard ${i}, ${code} (${key})`;
      same(`${what} refused`, got.refused, !names[code]?.length);
      if (got.refused) continue;
      same(what, ends(got.name), at);
      // A letter that takes this key is the one shown for it.
      if (/[a-z]/.test(says) && ends(says) === at)
        same(`${what} says it`, got.name, says);
    }
  }
}

assert.equal(
  failures.length,
  0,
  `${failures.length} of ${total} failed:\n${failures.join("\n")}`,
);
console.log(`pressedKey: all ${total} checks passed`);
