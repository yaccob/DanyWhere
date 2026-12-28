// What the sentence above the diagram says of a circle without a recording:
// its name or number, and that nothing is recorded in it.
import { expect, setDefaultTimeout, test } from "bun:test";
import type { WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { SUPPORTED_LANGUAGES } from "@/test/i18n";
import { drawnName } from "./circleNames";
import { standSentence } from "./pictureSentence";
import { before, drawnIn, named, STATES } from "./testdata/stateWorkflows";

setDefaultTimeout(120_000);

const says = (drawn: Drawn, view: WorkflowView, id: number, t: T) =>
  standSentence(drawn, view, { kind: "circle", id }, "linux", t);

test("the sentence says a state's name and that nothing is recorded there, in every language, and of no circle with a recording", async () => {
  const n = before("an instruction, back in the state");
  // What the program says of each circle there is; rest is called rest.
  const { view: shown, editing } = STATES[n];
  const there = new Set(shown.diagram.states.map(({ circle }) => circle));
  const idle = editing.keys_at
    .filter(({ circle, phase }) => circle !== 0 && phase === "idle")
    .map(({ circle }) => circle)
    .filter((circle) => there.has(circle));
  for (const { code } of SUPPORTED_LANGUAGES) {
    const { drawn, t, view } = await drawnIn(n, code);
    const none = t("settings.workflow.stand.phase.none");
    expect([code, none]).not.toEqual([
      code,
      "settings.workflow.stand.phase.none",
    ]);
    const silent: number[] = [];
    for (const { id, circles, number } of drawn.states) {
      const nothing = circles.every((circle) => idle.includes(circle));
      const said = says(drawn, view, id, t);
      expect([code, number, said.includes(none)]).toEqual([
        code,
        number,
        nothing,
      ]);
      if (!nothing) continue;
      silent.push(...circles);
      const upper = drawnName(number, drawn, t);
      expect([code, said.toLocaleLowerCase()]).toEqual([
        code,
        expect.stringContaining(upper.toLocaleLowerCase()) as never,
      ]);
    }
    expect([code, new Set(silent)]).toEqual([code, new Set(idle)]);
    const [letters] = named(drawn, "Letters");
    expect([code, idle.includes(letters.number)]).toEqual([code, true]);
    expect([code, says(drawn, view, letters.id, t)]).toEqual([
      code,
      expect.stringContaining("Letters") as never,
    ]);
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
