// DanyWhere: the state a box is said to lead to, at the factory's workflow:
// the one after its key goes up only where that is the one way out of the
// state in between. Where the hold time or another key leads out of it too,
// a tap would be told as if it were all the key does.
import { expect, test } from "bun:test";
import i18n from "i18next";
import type { WorkflowView } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { OSType } from "@/lib/utils/keyboard";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
import "@/test/i18n";
import { keyWayOf, landingOf, tapsOf } from "./landing";
import views from "./testdata/views.json";

const drawnOf = (os: OSType) =>
  drawView(
    (views as unknown as Record<string, WorkflowView>)[`factory-${os}`],
    os,
    i18n.getFixedT("en") as unknown as T,
  );

/** Each box that isn't a release: the state it leaves, its event, and where
 * it leads as it is said. */
const said = async (os: OSType) => {
  const drawn = await drawnOf(os);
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

/** Every tap of the picture, found from the press: the state, the key, what
 * the press and the release do, and where one is then. */
const taps = async (os: OSType) => {
  const drawn = await drawnOf(os);
  return drawn.boxes
    .filter(({ on }) => on === "press")
    .flatMap((box) => tapsOf(drawn, box))
    .map(
      ({ first, does, to }) =>
        `${first.from} ${first.names}: ${does.map(({ on, actions }) => `${on} ${actions.length}`).join(", ")}, then ${to ?? 0}`,
    )
    .sort();
};

test("a tap is a press and the release after it, with nothing else in between", async () => {
  // Rest's start key isn't one: held, it does something else.
  const factory = (steps: number) => [
    `11 ctrl+space: press ${steps}, release 0, then 0`,
    `3 ctrl+space: press ${steps}, release 0, then 0`,
  ];
  expect(await taps("macos")).toEqual(factory(4));
  // Its text gets no space of its own.
  expect(await taps("windows")).toEqual(factory(3));
  expect(await taps("linux")).toEqual([
    "5 ctrl+alt+space: press 3, release 0, then 0",
    "8 ctrl+alt+space: press 3, release 0, then 0",
  ]);
});

test("both halves name the same tap, a release each press that leads to it", async () => {
  const drawn = await drawnOf("macos");
  const [press] = drawn.boxes.filter(
    ({ from, on, key }) => from === 3 && on === "press" && key === "ctrl+space",
  );
  const [tap] = tapsOf(drawn, press);
  expect(tapsOf(drawn, tap.release!).map(({ first }) => first.from)).toEqual([
    3, 11,
  ]);
  // The key held past its hold time is let go of too, but isn't tapped.
  const [held] = drawn.boxes.filter(
    ({ from, on }) => from === 6 && on === "time",
  );
  const way = keyWayOf(drawn, held);
  expect(way.release?.from).toBe(8);
  expect(way.does.map(({ on, actions }) => [on, actions.length])).toEqual([
    ["time", 0],
    ["release", 4],
  ]);
  expect(tapsOf(drawn, held)).toEqual([]);
  expect(tapsOf(drawn, way.release!)).toEqual([]);
});

/** A picture of these boxes: the state each leaves, its event, its key and
 * where it leads, and what it does. */
const picture = (
  ...boxes: [number, "press" | "release" | "time", string, number, string?][]
) =>
  ({
    boxes: boxes.map(([from, on, key, to, does], k) => ({
      k,
      from,
      on,
      key,
      to: to || null,
      actions: does ? [{ does, with: [] }] : [],
    })),
  }) as unknown as Drawn;

const starts = (drawn: Drawn) => {
  const { does, to } = keyWayOf(drawn, drawn.boxes[0] as DrawnBox);
  return [
    ...does.map(
      ({ on, actions }) => `${on}: ${actions.map(({ does }) => does)}`,
    ),
    to,
  ];
};

test("what starts as the key goes up is the release's", () => {
  // Space in "Off": the recording starts as it is let go of.
  const drawn = picture(
    [38, "press", "space", 57],
    [57, "release", "space", 59, "start"],
  );
  expect(starts(drawn)).toEqual(["press: ", "release: start", 59]);
  expect(tapsOf(drawn, drawn.boxes[1])[0].first.k).toBe(0);
});

test("a key let go of without the modifiers it was pressed with is the same key", () => {
  const drawn = picture(
    [0, "press", "option+space", 1],
    [1, "release", "space", 2],
  );
  expect(landingOf(drawn, drawn.boxes[0])).toEqual({ to: 2, whileDown: 1 });
});

test("no tap: another key, a second way out, no release yet, a press that stays", () => {
  for (const drawn of [
    picture([0, "press", "space", 1], [1, "release", "tab", 2]),
    picture(
      [0, "press", "space", 1],
      [1, "release", "space", 2],
      [1, "press", "tab", 3],
    ),
    picture([0, "press", "space", 1]),
    picture([1, "press", "space", 1], [1, "release", "space", 2]),
  ]) {
    expect(tapsOf(drawn, drawn.boxes[0])).toEqual([]);
    expect(landingOf(drawn, drawn.boxes[0]).whileDown).toBeUndefined();
  }
});
