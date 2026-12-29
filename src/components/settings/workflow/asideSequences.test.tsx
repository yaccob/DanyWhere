// DanyWhere: whatever one was on before, the picture shows the ways of the
// part one is on now and nothing of the last one: long random sequences over
// boxes, circles, lines and none, with the picture drawn anew in between, in
// light and dark. What recedes is worked out here from the boxes' ends and
// found in the picture by where a line runs, not by the order it is drawn in.
import { expect, setDefaultTimeout, test } from "bun:test";
import { act, cleanup, render, screen } from "@testing-library/react";
import i18next from "i18next";
import { DARK, LIGHT, type Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { systemOf, testViews } from "@/lib/workflowDiagram/testdata/pictures";
import type { Meant } from "./belongingLines";
import { WorkflowPicture } from "./WorkflowPicture";

setDefaultTimeout(300_000);

/** Numbers from 0 to below 1, the same ones in every run. */
const dice = (seed: number) => () => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed / 2147483648;
};

/** What stays, as "box 3", "circle 1", "into 3" and "out of 3"; null where
 * everything does. */
const stays = (drawn: Drawn, on: Meant | null): Set<string> | null => {
  if (!on) return null;
  const rest = drawn.states.find((s) => s.circles.includes(0))!.number;
  const ways = [
    ...drawn.boxes.flatMap(({ k, from, to }) => [
      { line: `into ${k}`, from: `circle ${from}`, to: `box ${k}` },
      { line: `out of ${k}`, from: `box ${k}`, to: `circle ${to ?? rest}` },
    ]),
    // Nothing leads on from the place of a missing end.
    ...drawn.missing.map(({ k, from }) => ({
      line: `into ${k}`,
      from: `circle ${from}`,
      to: `place ${k}`,
    })),
  ];
  if (on.kind === "line") {
    const line = `${on.into ? "into" : "out of"} ${on.k}`;
    const way = ways.find((one) => one.line === line)!;
    return new Set([line, way.from, way.to]);
  }
  const start =
    on.kind === "box"
      ? `box ${on.k}`
      : `circle ${drawn.states.find((s) => s.id === on.id)!.number}`;
  const all = new Set([start]);
  const follow = (near: "from" | "to", far: "from" | "to") => {
    const reached = new Set([start]);
    const ends = (part: string) => part === `circle ${rest}` && part !== start;
    for (let found = true; found; ) {
      found = false;
      for (const way of ways) {
        if (!reached.has(way[near]) || ends(way[near])) continue;
        all.add(way.line);
        if (!reached.has(way[far])) found = true;
        reached.add(way[far]);
      }
    }
    for (const part of reached) all.add(part);
  };
  follow("from", "to");
  follow("to", "from");
  return all;
};

const holder = () => screen.getByTestId("workflow-svg");

/** What is wrong with the picture shown, for the part one is on. */
const faults = (drawn: Drawn, on: Meant | null): string[] => {
  const kept = stays(drawn, on);
  const numbers = new Map(drawn.states.map((s) => [`${s.id}`, s.number]));
  const wrong: string[] = [];
  const check = (what: string, el: Element, aside: boolean) => {
    if (el.hasAttribute("data-aside") !== aside)
      wrong.push(`${what} ${aside ? "stays" : "recedes"}`);
  };
  const recedes = (name: string) => kept !== null && !kept.has(name);
  for (const el of holder().querySelector("svg")!.children) {
    const box = el.getAttribute("data-box");
    const circle = el.getAttribute("data-state");
    const place = el.getAttribute("data-place");
    if (place !== null) {
      check(`place ${place}`, el, recedes(`place ${place}`));
    } else if (box !== null) {
      check(`box ${box}`, el, recedes(`box ${box}`));
      if (drawn.boxes.find(({ k }) => `${k}` === box)!.to !== null) continue;
      for (const part of [...el.children].slice(-2))
        check(`ball of ${box}`, part, recedes(`out of ${box}`));
    } else if (circle !== null) {
      const name = `circle ${numbers.get(circle)}`;
      check(name, el, recedes(name));
    } else if (el.tagName.toLowerCase() === "path") {
      const line = drawn.lines.find(
        ({ path }) => path === el.getAttribute("d"),
      )!;
      const name = `${line.into ? "into" : "out of"} ${line.k}`;
      check(name, el, recedes(name));
      // Its head is there, in the line's own colour, and pale only with it.
      const id = el.getAttribute("marker-end")!.slice("url(#".length, -1);
      const head = document.getElementById(id)?.querySelector("path");
      if (head?.getAttribute("fill") !== el.getAttribute("stroke"))
        wrong.push(`${name}: another head`);
      if (head) check(`the head of ${name}`, head, recedes(name));
    }
  }
  return wrong;
};

test("over long sequences only what the part one is on leaves out recedes, and off every part the picture is the drawer's byte for byte", async () => {
  const roll = dice(772);
  const any = <T,>(of: readonly T[]) => of[Math.floor(roll() * of.length)];
  const views = testViews().filter(([name]) => !name.startsWith("many"));
  let steps = 0;
  let pale = 0;
  for (const [name, view] of views.filter((_, i) => i % 3 === 0)) {
    cleanup();
    const pictures = await Promise.all(
      [LIGHT, DARK, LIGHT].map((palette) =>
        drawView(view, systemOf(name), i18next.getFixedT("en"), palette, true),
      ),
    );
    const page = (drawn: Drawn, focused: Meant | null) => (
      <WorkflowPicture
        drawn={drawn}
        of="a"
        label="A"
        takes="all"
        focused={focused}
      />
    );
    let drawn = pictures[0];
    const { rerender } = render(page(drawn, null));
    const plain = new Map([[drawn, holder().innerHTML]]);
    // Each as the window holds it without a pointer, before any was on it.
    for (const one of pictures.slice(1)) {
      await act(async () => rerender(page(one, null)));
      plain.set(one, holder().innerHTML);
    }
    const parts: Meant[] = [
      ...drawn.boxes.flatMap(({ k }): Meant[] => [
        { kind: "box", k },
        { kind: "line", k, into: true },
        { kind: "line", k, into: false },
      ]),
      ...drawn.states.map(({ id }): Meant => ({ kind: "circle", id })),
    ];
    for (let step = 0; step < 40; step += 1) {
      const on = roll() < 0.2 ? null : any(parts);
      // Now and then another picture comes with the next part.
      if (roll() < 0.25) drawn = any(pictures);
      await act(async () => rerender(page(drawn, on)));
      const where = `${name}, step ${step}, on ${JSON.stringify(on)}`;
      expect({ where, wrong: faults(drawn, on) }).toEqual({ where, wrong: [] });
      if (on === null)
        expect(holder().innerHTML === plain.get(drawn)).toBe(true);
      pale += holder().querySelectorAll("[data-aside]").length;
      steps += 1;
    }
  }
  console.log(`${steps} steps in sequences, ${pale} parts receded`);
  expect(steps).toBeGreaterThan(200);
  expect(pale).toBeGreaterThan(steps);
});
