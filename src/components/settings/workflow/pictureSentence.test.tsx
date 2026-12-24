// What the sentence above the diagram says of a circle without a recording:
// its name, and that nothing is recorded in it.
import { expect, setDefaultTimeout, test } from "bun:test";
import type { WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { SUPPORTED_LANGUAGES } from "@/test/i18n";
import { drawnName } from "./circleNames";
import { standSentence } from "./pictureSentence";
import { before, drawnIn, named } from "./testdata/stateWorkflows";

setDefaultTimeout(120_000);

const says = (drawn: Drawn, view: WorkflowView, id: number, t: T) =>
  standSentence(drawn, view, { kind: "circle", id }, "linux", t);

test("the sentence says a state's name and that nothing is recorded there, in every language, and of no other circle", async () => {
  for (const { code } of SUPPORTED_LANGUAGES) {
    const { drawn, t, view } = await drawnIn(
      before("an instruction, back in the state"),
      code,
    );
    const none = t("settings.workflow.stand.phase.none");
    expect([code, none]).not.toEqual([
      code,
      "settings.workflow.stand.phase.none",
    ]);
    let silent = 0;
    for (const { id, name, number } of drawn.states) {
      const said = says(drawn, view, id, t);
      expect([code, number, said.includes(none)]).toEqual([
        code,
        number,
        name === "Letters",
      ]);
      if (name !== "Letters") continue;
      silent++;
      const upper = drawnName(number, drawn, t);
      expect([code, said.toLocaleLowerCase()]).toEqual([
        code,
        expect.stringContaining(upper.toLocaleLowerCase()) as never,
      ]);
    }
    expect([code, silent]).toEqual([code, 1]);
  }
});

test("of a circle that shows several, one with and one without a recording, the sentence claims neither", async () => {
  const n = before("an instruction, back in the state");
  const both = await drawnIn(n, "en");
  const { view } = both;
  const [own] = named(both.drawn, "Letters");
  const other = both.drawn.states.find(({ id }) =>
    says(both.drawn, view, id, both.t).includes("text recording runs"),
  )!;
  const mixed = {
    ...both.drawn,
    states: both.drawn.states.map((one) =>
      one === own
        ? { ...one, circles: [...own.circles, ...other.circles] }
        : one,
    ),
  };
  expect(says(mixed, view, own.id, both.t)).not.toContain("recording runs");
});
