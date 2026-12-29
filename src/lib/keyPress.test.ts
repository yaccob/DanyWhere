// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/keyPress.test.ts
//
// DanyWhere: the window's copy of whether two combinations are the same
// press (`key_sides::same_press`) and exactly the same combination
// (`key_sides::identical_press`), against the cases the core's test reads
// too; and which keys DanyWhere can press itself (`key_codes::can_be_pressed`),
// against that rule's table.
import assert from "node:assert/strict";
import table from "../../src-tauri/crates/danywhere-core/src/key_sides_cases.json";
import sent from "../../src-tauri/crates/danywhere-core/src/key_combo/sent_keys_cases.json";
import { canBePressed, identicalPress, mainKeyOf, samePress } from "./keyPress";

assert.ok(table.cases.length > 50, `too few cases: ${table.cases.length}`);
let wrong = 0;
const check = (
  rule: string,
  got: boolean,
  expected: boolean,
  c: (typeof table.cases)[number],
) => {
  if (got === expected) return;
  wrong += 1;
  console.error(
    `${rule} ${JSON.stringify(c.a)} ${JSON.stringify(c.b)}: got ${got}`,
  );
};
for (const c of table.cases) {
  check("samePress", samePress(c.a, c.b), c.same_press, c);
  check("samePress (b first)", samePress(c.b, c.a), c.same_press, c);
  check("identicalPress", identicalPress(c.a, c.b), c.identical_press, c);
  check(
    "identicalPress (b first)",
    identicalPress(c.b, c.a),
    c.identical_press,
    c,
  );
}
for (const { a, b, one } of table.one_key) {
  if ((mainKeyOf(a) === mainKeyOf(b)) === one) continue;
  wrong += 1;
  console.error(`one key, ${a} and ${b}: expected ${one}`);
}
const pressed = [
  ...sent.keys.flatMap(({ key, alone, with_fn }) => [
    { keys: key, sent: alone },
    { keys: `fn+${key}`, sent: with_fn },
  ]),
  ...sent.combinations,
];
for (const { keys, sent } of pressed) {
  if (canBePressed(keys) === sent) continue;
  wrong += 1;
  console.error(`canBePressed ${JSON.stringify(keys)}: expected ${sent}`);
}

assert.equal(wrong, 0, `${wrong} checks differ`);

console.log(`keyPress: ${table.cases.length + pressed.length} cases OK`);
