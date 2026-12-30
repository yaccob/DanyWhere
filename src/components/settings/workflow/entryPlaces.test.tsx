// DanyWhere: a box of the picture is one entry of the workflow's file: no box
// stands for two, also where two states do the same, and where the picture
// draws one entry at several places, all of them have the frame of the one that
// was clicked.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { cleanup, render } from "@testing-library/react";
import { placesOf } from "./entryPlaces";
import { PictureMarks } from "./PictureMarks";
import {
  drawnOf,
  FACTORY,
  TWO_STARTS,
  withArea,
} from "./testdata/factoryWorkflows";
import { editedBy, NOTHING_YET, type Pretended } from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(120_000);
afterEach(cleanup);

const ENDS = "stop_recording recognize history insert";
type Way = [from: number, on: string, keys: string, to: number, does?: string];
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
      ([from, on, keys, to, does = ""]): WorkflowEdit => ({
        op: "add_exit",
        from: { circle: from },
        on,
        keys,
        to: { circle: to },
        steps: does
          .split(" ")
          .filter(Boolean)
          .map((action) => ({ do: action })),
        like: null,
      }),
    ),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

test("two states that do the same are drawn as two, each box for its own entry", async () => {
  // F2 leads from one area to the other and back; in both the space bar
  // dictates while it is held, and both dictations go on in the first.
  const alike = made([
    [0, "press", "f1", 1],
    [1, "release", "f1", 2],
    [2, "press", "space", 3, "start_recording"],
    [3, "release", "space", 2, ENDS],
    [2, "press", "f2", 6],
    [6, "release", "f2", 4],
    [4, "press", "space", 5, "start_recording"],
    [5, "release", "space", 2, ENDS],
    [4, "press", "f2", 7],
    [7, "release", "f2", 2],
  ]);
  const drawn = await drawnOf(alike, "macos");
  const shown = drawn.boxes.map(({ exits }) => exits);
  expect(shown.filter((exits) => exits.length !== 1)).toEqual([]);
  expect(shown.flat().sort()).toEqual(alike.exits.map(({ id }) => id).sort());
});

for (const [name, workflow, os] of [
  ["macOS", FACTORY.macos, "macos"],
  ["Windows", FACTORY.windows, "windows"],
  ["Linux", FACTORY.linux, "linux"],
  ["macOS with a second area", withArea(FACTORY.macos, "ctrl+space"), "macos"],
] as const)
  test(`in the factory's workflow on ${name} no box is for two entries, and each finds all places of its own`, async () => {
    const drawn = await drawnOf(workflow, os);
    expect(
      drawn.boxes.filter(({ exits }) => new Set(exits).size > 1).length,
    ).toBe(0);
    for (const box of drawn.boxes) {
      const places = placesOf(drawn, box.k);
      expect(places.map(({ k }) => k)).toContain(box.k);
      const [entry] = box.exits;
      if (entry)
        expect(places.map(({ k }) => k)).toEqual(
          drawn.boxes
            .filter(({ exits }) => exits.includes(entry))
            .map(({ k }) => k),
        );
    }
  });

test("a box clicked has its frame at every place of its entry", async () => {
  const drawn = await drawnOf(TWO_STARTS, "macos");
  const several = drawn.boxes.find(({ k }) => placesOf(drawn, k).length > 1)!;
  const once = drawn.boxes.find(
    ({ k, exits }) => exits.length > 0 && placesOf(drawn, k).length === 1,
  )!;
  for (const box of [several, once]) {
    cleanup();
    const { container } = render(
      <svg>
        <PictureMarks
          drawn={drawn}
          scale={1}
          takes="all"
          chosen={{ kind: "box", k: box.k }}
        />
      </svg>,
    );
    const framed = (css: string) =>
      [...container.querySelectorAll(css)].map((one) =>
        Number(one.getAttribute("data-of")),
      );
    expect(framed("[data-chosen]")).toEqual([box.k]);
    expect(framed("[data-chosen], [data-same-entry]").sort()).toEqual(
      placesOf(drawn, box.k)
        .map(({ k }) => k)
        .sort(),
    );
  }
});
