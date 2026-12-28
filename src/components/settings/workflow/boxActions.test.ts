// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes. Run with: bun
// src/components/settings/workflow/boxActions.test.ts
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import { stands } from "./boxActions";
import type { CirclePhase } from "./circleFacts";

const wrong = cases.filter(
  (one) =>
    stands(
      one.steps.split(" ").map((step) => ({ do: step })),
      one.phase as CirclePhase,
    ) !== one.stands,
);
if (wrong.length > 0) {
  console.error(`${wrong.length} of ${cases.length} are otherwise:`, wrong);
  process.exit(1);
}
console.log(`${cases.length} cases, as the core has them`);
