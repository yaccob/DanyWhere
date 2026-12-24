// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/utils/windowKeys.test.ts
//
// DanyWhere: the first and the last step of a key recorded from the window's
// own events: the name stored for it, and how the page shows that name. The
// steps between, from the stored name to the key the system's shortcuts
// take, are the core's test of the same table
// (`key_combo::accelerator::tests`).
import assert from "node:assert/strict";
import table from "../../../src-tauri/crates/danywhere-core/src/key_combo/window_keys_cases.json";
import { formatKeyCombination, recordedKeyName, type OSType } from "./keyboard";

interface Case {
  code: string;
  key?: string;
  os: string[];
  name: string;
  shown: Record<string, string | undefined>;
}

const failures: string[] = [];
let total = 0;
const same = (what: string, got: string, expected: string | undefined) => {
  total += 1;
  if (got !== expected) failures.push(`${what}: ${got}, not ${expected}`);
};

for (const { code, key, os, name, shown } of table.cases as Case[]) {
  for (const system of os as OSType[]) {
    const event = { code, key: key ?? "" } as KeyboardEvent;
    const at = `${system}, ${code}${key ? ` (${key})` : ""}`;
    const stored = recordedKeyName(event, system);
    same(`${at} stored`, stored, name);
    same(`${at} shown`, formatKeyCombination(stored, system), shown[system]);
  }
}
// An event without a code names the two keys the same way.
for (const [key, name] of [
  ["Delete", "forwarddelete"],
  ["Backspace", "backspace"],
] as const) {
  same(key, recordedKeyName({ key } as KeyboardEvent, "windows"), name);
}

assert.ok(total > 300, `too few checks: ${total}`);
assert.equal(
  failures.length,
  0,
  `${failures.length} of ${total} failed:\n${failures.join("\n")}`,
);
console.log(`windowKeys: all ${total} checks passed`);
