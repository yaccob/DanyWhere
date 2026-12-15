// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/contextReach.test.ts
//
// DanyWhere: whether context can go along with a dictation that ends with
// an end, hold or instruction shortcut of a level (`contextReach`), against
// the table the core's test of what a dictation sends reads too
// (`dictation_snapshot::tests::context_goes_along_as_the_settings_page_says`).
import assert from "node:assert/strict";
import type { PostProcessMode } from "../bindings";
import table from "../../src-tauri/crates/danywhere-core/src/context_reach_cases.json";
import { contextReach } from "./endKeys";

const instructionKeys = (which: string) => {
  switch (which) {
    case "none":
      return [];
    case "without_keys":
      return [{ shortcut: "" }];
    case "with_keys":
      return [{ shortcut: "tab" }];
    default:
      throw new Error(`instruction_shortcut ${which}`);
  }
};

assert.ok(table.cases.length > 30, `too few cases: ${table.cases.length}`);
let wrong = 0;
for (const c of table.cases) {
  const got = contextReach(
    c.mode as PostProcessMode,
    c.kind as "end" | "hold" | "instruction",
    { post_processes: c.post_processes },
    instructionKeys(c.instruction_shortcut),
  );
  if (got !== c.expected) {
    wrong += 1;
    console.error(`${JSON.stringify(c)}: got ${got}`);
  }
}
assert.equal(wrong, 0, `${wrong} of ${table.cases.length} cases differ`);

// A combination of white space only is none.
assert.equal(
  contextReach("with_instruction_key", "end", { post_processes: false }, [
    { shortcut: "  " },
  ]),
  "never",
);
// A mode not known counts as "Never".
assert.equal(
  contextReach(null, "instruction", { post_processes: true }, [
    { shortcut: "tab" },
  ]),
  "never",
);
console.log(`contextReach: all ${table.cases.length + 2} checks passed`);
