// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes: which actions a box can have (`steps`) and
// what is recorded once they ran (`runs`), and which steps end a recording
// (`ends`).
// Run with: bun src/components/settings/workflow/boxActions.test.ts
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import { endsARecording, phaseThrough, stands } from "./boxActions";
import type { CirclePhase } from "./circleFacts";

/** The steps `does` names; the key handed on is F8, as in the core's test. */
const stepsIn = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((step) =>
      step === "pass_key" ? { do: step, key: "f8" } : { do: step },
    );

const here = cases.flatMap((one) => ("phase" in one ? [one] : []));
const wrong = here.filter((one) => {
  const [steps, phase] = [stepsIn(one.steps!), one.phase as CirclePhase];
  return (
    stands(steps, phase) !== one.stands ||
    (one.stands && phaseThrough(steps, phase) !== one.runs)
  );
});
const ends = cases.flatMap((one) => ("ends" in one ? [one] : []));
const otherwise = [
  ...wrong,
  ...ends.filter((one) => endsARecording(stepsIn(one.steps!)) !== one.ends),
];
const all = here.length + ends.length;
if (here.length === 0 || ends.length === 0 || otherwise.length > 0) {
  console.error(
    `${otherwise.length} of ${all} are otherwise:`,
    JSON.stringify(otherwise, null, 1),
  );
  process.exit(1);
}
console.log(`${all} cases, as the core has them`);
