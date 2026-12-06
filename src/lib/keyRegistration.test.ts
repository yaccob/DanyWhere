// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/keyRegistration.test.ts
//
// DanyWhere: the settings page's copy of how a start or hold shortcut
// registers (`key_combo::registration` in the core), against the table the
// core's test reads too.
import assert from "node:assert/strict";
import table from "../../src-tauri/crates/danywhere-core/src/key_combo/registration_cases.json";
import { hasTypingGuard, keyRegistration } from "./keyRegistration";

assert.ok(table.cases.length > 40, `too few cases: ${table.cases.length}`);
let wrong = 0;
for (const c of table.cases) {
  const got = keyRegistration(
    c.kind as "start" | "hold",
    c.combination,
    c.also_start,
    c.platform,
    c.implementation as "tauri" | "handy_keys" | "none",
  );
  if (got !== c.expected) {
    wrong += 1;
    console.error(`${JSON.stringify(c)}: got ${got}`);
  }
}
assert.equal(wrong, 0, `${wrong} of ${table.cases.length} cases differ`);

for (const guarded of [
  "ctrl+space",
  "option+space",
  "command+k",
  "super+k",
  "alt_right+d",
  "lctrl+x",
]) {
  assert.ok(hasTypingGuard(guarded), guarded);
}
for (const bare of ["space", "shift+space", "fn+space", "f5"]) {
  assert.ok(!hasTypingGuard(bare), bare);
}

console.log(`keyRegistration: ${table.cases.length} cases OK`);
