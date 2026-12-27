// DanyWhere: the heads of the lines overlap nowhere, with the pointer on any
// box, circle or on none, in every workflow the tests of the page have. They
// are measured from what the window holds: every line with a head, in the
// picture and over it.
import { expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, render, screen } from "@testing-library/react";
import i18next from "i18next";
import { drawView } from "@/lib/workflowDiagram/drawView";
import {
  headsIn,
  overlapping,
  triangleOf,
} from "@/lib/workflowDiagram/testdata/arrowHeads";
import { systemOf, testViews } from "@/lib/workflowDiagram/testdata/pictures";
import type { Meant } from "./belongingLines";
import { WorkflowPicture } from "./WorkflowPicture";

setDefaultTimeout(300_000);

test("the measure finds two heads that overlap and leaves two that touch", () => {
  const head = (way: string, thick = 1) =>
    triangleOf({ way, thick, size: 7, units: "strokeWidth" });
  const pair = (one: string, other: string, thick = 1) =>
    overlapping([head(one, thick), head(other, thick)]).length;
  expect(head("M0,5 L20,5").map((p) => p.map((v) => v + 0))).toEqual([
    [20, 5],
    [13, 8.5],
    [13, 1.5],
  ]);
  expect(pair("M0,5 L20,5", "M0,11 L20,11")).toBe(1);
  expect(pair("M0,5 L20,5", "M0,12 L20,12")).toBe(0);
  expect(pair("M0,5 L20,5", "M0,12 L20,12", 2)).toBe(1);
  // One upright, into the side of a level one, and one beyond it.
  expect(pair("M0,5 L20,5", "M16,30 L16,5")).toBe(1);
  expect(pair("M0,5 L20,5", "M16,30 L16,9")).toBe(0);
});

test("no two heads overlap in any workflow, whatever the pointer is on", async () => {
  const views = testViews();
  expect(views.length).toBeGreaterThan(20);
  const found: Record<string, number> = {};
  let measured = 0;
  let lines = 0;
  for (const [name, view] of views) {
    cleanup();
    const drawn = await drawView(
      view,
      systemOf(name),
      i18next.getFixedT("en"),
      undefined,
      true,
    );
    const page = (focused: Meant | null) => (
      <WorkflowPicture
        drawn={drawn}
        of="a"
        label="A"
        takes="all"
        focused={focused}
      />
    );
    const { rerender } = render(page(null));
    const frame = screen.getByTestId("workflow-picture");
    let before = "";
    let pairs = 0;
    const count = (on: string) => {
      const heads = headsIn(frame);
      const now = JSON.stringify(heads);
      if (now !== before) pairs = overlapping(heads).length;
      before = now;
      if (pairs) found[`${name}, ${on}`] = pairs;
      measured += 1;
      return heads.length;
    };
    lines += count("no part");
    const parts = [
      ...drawn.boxes.map(({ k }): Meant => ({ kind: "box", k })),
      ...drawn.states.map(({ id }): Meant => ({ kind: "circle", id })),
    ];
    // Of a large picture some of them, spread over it.
    const each = Math.ceil(parts.length / 60);
    for (const part of parts.filter((_, i) => i % each === 0)) {
      await act(async () => rerender(page(part)));
      count(JSON.stringify(part));
    }
  }
  console.log(`${lines} heads in ${views.length} workflows, ${measured} times`);
  expect(found).toEqual({});
});
