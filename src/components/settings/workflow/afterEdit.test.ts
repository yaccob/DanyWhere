// DanyWhere: in which states no key ends the recording, as the window works it
// out for a workflow that isn't stored yet, held to what the program says of
// stored ones (`WorkflowView.without_end`), in every workflow the tests of the
// page have from it. Run with: bun
// src/components/settings/workflow/afterEdit.test.ts
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { withoutEndIn } from "./afterEdit";
import byHand from "./testdata/byHand.json";
import deadEnds from "./testdata/deadEnds.json";
import states from "./testdata/states.json";

interface Said {
  view: WorkflowView;
  editing: WorkflowEditing;
}
const all = [
  ...Object.entries(byHand.states),
  ...Object.entries(deadEnds),
  ...Object.entries(states),
] as unknown as [string, Said][];

const wrong: string[] = [];
let warned = 0;
for (const [name, { view, editing }] of all) {
  const drawn = view.diagram.states;
  const warnedOf = (view.without_end ?? []).map(({ state }) => state);
  // One the program warns of whichever keys are down in it.
  const said = new Set(
    drawn
      .map(({ circle }) => circle)
      .filter((circle) =>
        drawn.every(
          (state, at) => state.circle !== circle || warnedOf.includes(at),
        ),
      ),
  );
  const own = withoutEndIn(editing.exits).filter((circle) =>
    drawn.some((state) => state.circle === circle),
  );
  warned += said.size;
  if (own.length !== said.size || own.some((circle) => !said.has(circle)))
    wrong.push(`${name}: ${own} instead of ${[...said]}`);
}
if (wrong.length > 0 || warned === 0) {
  console.error(`${wrong.length} of ${all.length} otherwise, ${warned}`, wrong);
  process.exit(1);
}
console.log(`${all.length} workflows, ${warned} states, as the core has them`);
