// DanyWhere: the state a box is said to lead to, at the factory's workflow:
// the one after its key goes up only where that is the one way out of the
// state in between. Where the hold time or another key leads out of it too,
// a tap would be told as if it were all the key does.
import { expect, test } from "bun:test";
import i18n from "i18next";
import type { WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
import "@/test/i18n";
import { landingOf } from "./landing";
import views from "./testdata/views.json";

/** Each box that isn't a release: the state it leaves, its event, and where
 * it leads as it is said. */
const said = async (os: OSType) => {
  const view = (views as unknown as Record<string, WorkflowView>)[
    `factory-${os}`
  ];
  const drawn = await drawView(view, os, i18n.getFixedT("en") as unknown as T);
  return drawn.boxes
    .filter(({ on }) => on !== "release")
    .map((box) => {
      const { to, whileDown } = landingOf(drawn, box);
      return `${box.from} ${box.event}: ${to ?? 0}${whileDown === undefined ? "" : ` by ${whileDown}`}`;
    })
    .sort();
};

test("on macOS and Windows", async () => {
  const expected = (space: string, tab: string) =>
    [
      // Tapped it goes on to 3, held its release ends the dictation.
      `0 press ${space}: 1`,
      `1 hold ${space}: 2`,
      `1 press ${tab}: 4`,
      `2 press ${tab}: 5`,
      `3 press ${space}: 0 by 13`,
      `3 press ${tab}: 9`,
      `4 hold ${space}: 5`,
      `5 hold ${tab}: 7`,
      // Its release is all that is left, and ends the instruction.
      `6 hold ${space}: 0 by 8`,
      `9 press ${space}: 12`,
      `9 hold ${tab}: 10`,
      `10 press ${space}: 12`,
      `11 press ${space}: 0 by 13`,
    ].sort();
  expect(await said("macos")).toEqual(expected("⌃ Space", "⇥"));
  expect(await said("windows")).toEqual(expected("Ctrl+Space", "Tab"));
});

test("on Linux", async () => {
  const [text, instruction] = ["Ctrl+Alt+Space", "Ctrl+Alt+Shift+Space"];
  expect(await said("linux")).toEqual(
    [
      `0 press ${instruction}: 1`,
      `0 press ${text}: 2`,
      `1 hold ${instruction}: 0 by 3`,
      `2 hold ${text}: 0 by 4`,
      `5 press ${instruction}: 6`,
      `5 press ${text}: 0 by 9`,
      `6 hold ${instruction}: 0 by 7`,
      `8 press ${text}: 0 by 9`,
    ].sort(),
  );
});
