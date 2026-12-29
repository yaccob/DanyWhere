// DanyWhere: the way from a box to a new key (user, 2026-12-28: "Ausgang von
// Zustand n hinzufügen" led to the state that is there only while the key is
// held; the one after it was meant).
import { afterEach, expect, mock, setDefaultTimeout, test } from "bun:test";
import { cleanup, render, screen } from "@testing-library/react";
import i18n from "i18next";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { press } from "@/test/render";
import { AddFromBox } from "./AddFromBox";
import {
  editedBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(60_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const drawn = async (ways: Way[]): Promise<Drawn> => {
  const plan = editedBy(NOTHING_YET, {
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
  }) as Pretended;
  return drawView(viewOf(plan), "macos", i18n.t as never);
};
const STARTS = "start_recording";
const ENDS = "stop_recording recognize history insert";

/** ⌃ Space begins a recording that goes on once it is let go of (state 3),
 * and changes over while it is held (2); F6 begins one that ends with it. */
const PLAN: Way[] = [
  [0, "press", "ctrl+space", 1, STARTS],
  [1, "time", "ctrl+space", 2],
  [1, "release", "ctrl+space", 3],
  [2, "release", "ctrl+space", 0, ENDS],
  [3, "press", "ctrl+space", 4, ENDS],
  [4, "release", "ctrl+space", 0],
  [0, "press", "f6", 5, STARTS],
  [5, "release", "f6", 0, ENDS],
  [3, "press", "f7", 6],
  [6, "release", "f7", 7],
  [7, "press", "f7", 8, ENDS],
  [8, "release", "f7", 0],
];

/** The buttons at the box of `on` out of `from`, each with the state it leads
 * to. */
const offers = async (from: number, on: string, key: string) => {
  const picture = await drawn(PLAN);
  const box = picture.boxes.find(
    (one) => one.from === from && one.on === on && one.key === key,
  )!;
  const added = mock((_: number) => {});
  render(
    <AddFromBox
      drawn={picture}
      box={box}
      onAdd={({ number }) => added(number)}
    />,
  );
  const found: [string, number][] = [];
  for (const button of screen.getAllByRole("button")) {
    await press(button);
    found.push([button.textContent!, added.mock.lastCall![0]]);
  }
  return found;
};

test("a key that is down where its box leads offers both states, after its release first", async () => {
  expect(await offers(0, "press", "ctrl+space")).toEqual([
    ["after letting go (state 3)", 3],
    ["while the key is down (state 1)", 1],
  ]);
  expect(
    screen.queryByRole("group", { name: "Add another key:" }) === null,
  ).toBe(false);
});

test("so does one held on, whose release leads to rest", async () => {
  expect(await offers(1, "time", "ctrl+space")).toEqual([
    ["after letting go (rest (0))", 0],
    ["while the key is down (state 2)", 2],
  ]);
});

test("a tap calls the state in between by no number, from either half", async () => {
  const both: [string, number][] = [
    ["after letting go (state 7)", 7],
    ["while the key is down", 6],
  ];
  expect(await offers(3, "press", "f7")).toEqual(both);
  cleanup();
  expect(await offers(6, "release", "f7")).toEqual(both);
});

test("a tap that ends its way offers the state one stands in, and what goes while it is down; a release alone has the one button it had", async () => {
  expect(await offers(3, "press", "ctrl+space")).toEqual([
    ["state 3", 3],
    ["while the key is down", 4],
  ]);
  cleanup();
  expect(await offers(1, "release", "ctrl+space")).toEqual([
    ["Add a key in state 3", 3],
  ]);
});
