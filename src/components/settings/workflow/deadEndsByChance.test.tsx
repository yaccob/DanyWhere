// DanyWhere: `deadEnds` against a second description of the same, forwards
// from each state, over pictures by chance; and the triangle of a circle in
// every corner and at every edge of the picture.
import { expect, test } from "bun:test";
import type { WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { deadEnds, warningPlace } from "./withoutEnd";

/** Numbers by chance, the same in every run (mulberry32). */
const chance = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};

type Way = { from: number; to: number | null };
const viewOf = (
  circles: number[],
  transitions: Way[],
  never: number[] = [],
  unreached: number[] = [],
  unheard = false,
) =>
  ({
    diagram: {
      states: circles.map((circle) => ({ circle, held: [] })),
      transitions,
    },
    unreached_transitions: never,
    unreached_states: unreached,
    keys_unheard: unheard ? "desktop" : null,
  }) as unknown as WorkflowView;

/** Whether a walk forwards from `from` comes to rest. */
const comesToRest = (view: WorkflowView, from: number): boolean => {
  const { states, transitions } = view.diagram;
  const seen = new Set<number>();
  const walk = (at: number): boolean => {
    if (states[at].circle === 0) return true;
    if (seen.has(at)) return false;
    seen.add(at);
    return transitions.some((way, index) => {
      if (way.from !== at) return false;
      const happens =
        view.keys_unheard !== null ||
        !view.unreached_transitions.includes(index) ||
        view.unreached_states.includes(at);
      return happens && (way.to === null || walk(way.to));
    });
  };
  return walk(from);
};

test("states that lead only to each other are all dead ends, until one leads out", () => {
  const round = [
    { from: 1, to: 2 },
    { from: 2, to: 3 },
    { from: 3, to: 1 },
  ];
  const into = { from: 0, to: 1 };
  expect([...deadEnds(viewOf([0, 1, 2, 3], [into, ...round]))]).toEqual([
    1, 2, 3,
  ]);
  const out = { from: 3, to: null };
  expect(deadEnds(viewOf([0, 1, 2, 3], [into, ...round, out])).size).toBe(0);
  // A key this system doesn't register is no way out.
  expect(deadEnds(viewOf([0, 1, 2, 3], [into, ...round, out], [4])).size).toBe(
    3,
  );
});

test("in 3000 pictures by chance they are those no walk forwards comes to rest from", () => {
  const next = chance(790);
  const upTo = (n: number) => Math.floor(next() * n);
  let some = 0;
  let none = 0;
  for (let run = 0; run < 3000; run++) {
    const n = 2 + upTo(7);
    const ways = Array.from({ length: upTo(2 * n) }, () => ({
      from: upTo(n),
      to: next() < 0.15 ? null : upTo(n),
    }));
    const by = (share: number, of: unknown[]) =>
      [...of.keys()].filter(() => next() < share);
    const circles = Array.from({ length: n }, (_, index) => index);
    const view = viewOf(
      circles,
      ways,
      by(0.2, ways),
      by(0.1, circles).filter(Boolean),
      next() < 0.1,
    );
    const stuck = circles.filter((index) => !comesToRest(view, index));
    expect([...deadEnds(view)].sort((a, b) => a - b)).toEqual(stuck);
    if (stuck.length) some++;
    else none++;
  }
  expect(some).toBeGreaterThan(500);
  expect(none).toBeGreaterThan(100);
});

test("in every corner and at every edge the triangle stays in the picture and off the number", () => {
  const [size, width, height] = [36, 300, 200];
  for (const x of [2, 130, width - size - 2])
    for (const y of [2, 80, height - size - 2]) {
      const circle = {
        id: 1,
        number: 12,
        circles: [1],
        held: [],
        name: null,
        at: { x, y, width: size, height: size },
      };
      const drawn = {
        width,
        height,
        states: [circle],
        boxes: [],
        lines: [],
      } as unknown as Drawn;
      const at = warningPlace(drawn, drawn.states[0]);
      expect(at.x).toBeGreaterThanOrEqual(0);
      expect(at.y).toBeGreaterThanOrEqual(0);
      expect(at.x + at.width).toBeLessThanOrEqual(width);
      expect(at.y + at.height).toBeLessThanOrEqual(height);
      const [middleX, middleY] = [x + size / 2, y + size / 2];
      const onNumber =
        at.x < middleX + 9 &&
        at.x + at.width > middleX - 9 &&
        at.y < middleY + 7 &&
        at.y + at.height > middleY - 7;
      expect(onNumber).toBe(false);
    }
});
