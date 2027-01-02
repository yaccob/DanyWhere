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
  standSentence(drawn, { kind: "circle", id }, "linux", t);

test("the sentence says a state's name and that nothing is recorded there, in every language, and of no circle with a recording", async () => {
  const n = before("an instruction, back in the state");
  // What the program says of each circle there is; rest is called rest.
  const idle = STATES[n].view.diagram.states
    .filter(({ circle, phase }) => circle !== 0 && phase === "idle")
    .map(({ circle }) => circle);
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

// The program puts in "stanju" after "in" and "stanje" after "to": neither
// can follow "iz" or "do".
test("in Slovenian a state has the case the words before it ask for, in a transition's sentence and where nothing leads to it", async () => {
  const n = before("an instruction, back in the state");
  const { drawn, t } = await drawnIn(n, "sl");
  const [{ number }] = named(drawn, "Letters");
  const { k } = drawn.boxes.find(({ from }) => from === number)!;
  expect(standSentence(drawn, { kind: "box", k }, "linux", t)).toMatch(
    new RegExp(` Prehod \\d+ od \\d+ v stanju ${number} · Letters\\.$`),
  );
  const circle = drawnName(number, drawn, t, "to");
  expect(t("settings.workflow.notRunning.never.nobodyComes", { circle })).toBe(
    `V stanje ${number} · Letters ne vodi noben prehod, ki deluje in mu ta lahko sledi.`,
  );
});
