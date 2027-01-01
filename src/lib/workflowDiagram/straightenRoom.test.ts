// What a line's step may not be taken out for: two boxes that lie in one of
// ELK's columns and come too near each other sideways, a step left so low
// that it looks like a slip, and a circle's name (a label ELK placed below
// it) that a line runs through, a box covers or the picture cuts off. Each
// layout is written by hand, as ELK gives one back, so that the step could
// go but for that. What only stands in the way of a box gives way to it.
// Run with: bun src/lib/workflowDiagram/straightenRoom.test.ts
import assert from "node:assert/strict";
import type { ElkNode } from "./draw";
import { SPACING, straighten } from "./straighten";

type Point = [number, number];
type Placed = ElkNode & Required<Pick<ElkNode, "x" | "y" | "width" | "height">>;
interface Label {
  x: number;
  y: number;
  width: number;
  height: number;
}

const node = (
  id: string,
  x: number,
  y: number,
  width: number,
  height: number,
  labels?: Label[],
): Placed => {
  const placed = { id, x, y, width, height, ports: [], labels };
  return placed;
};
/** A circle around the height `middle`. */
const circle = (id: string, x: number, middle: number, labels?: Label[]) =>
  node(id, x, middle - 18, 36, 36, labels);

/** The layout with its lines, each from node to node by its corners, once
 * its needless steps are gone. */
function straightened(
  height: number,
  children: Placed[],
  lines: [string, string, Point[]][],
) {
  const at = new Map(children.map((n) => [n.id, n]));
  const edges = lines.map(([from, to, points], i) => {
    at.get(from)!.ports!.push({ id: `${from}o${i}` });
    at.get(to)!.ports!.push({ id: `${to}i${i}` });
    const [start, ...rest] = points.map(([x, y]) => ({ x, y }));
    return {
      id: `e${i}`,
      sources: [`${from}o${i}`],
      targets: [`${to}i${i}`],
      sections: [
        { startPoint: start, endPoint: rest.pop()!, bendPoints: rest },
      ],
    };
  });
  straighten({ id: "root", height, children, edges }, { corner: 13, head: 22 });
  return {
    at: (id: string) => at.get(id)!,
    line: (i: number): Point[] => {
      const { startPoint, bendPoints, endPoint } = edges[i].sections[0];
      return [startPoint, ...bendPoints, endPoint].map(({ x, y }) => [x, y]);
    },
  };
}

const failed: string[] = [];
const check = (name: string, test: () => void) => {
  try {
    test();
  } catch (error) {
    failed.push(`${name}: ${(error as Error).message}`);
  }
};

check("a step goes where nothing is in its way", () => {
  const { line } = straightened(
    200,
    [node("b0", 0, 0, 60, 30), circle("s1", 300, 48)],
    [
      [
        "b0",
        "s1",
        [
          [60, 15],
          [200, 15],
          [200, 48],
          [300, 48],
        ],
      ],
    ],
  );
  assert.equal(line(0).length, 2);
});

check("a box in the way gives way, and both keep apart", () => {
  const { at, line } = straightened(
    200,
    [
      node("b0", 0, 0, 60, 30),
      node("b1", 0, 44, 60, 30),
      circle("s1", 300, 48),
    ],
    [
      [
        "b0",
        "s1",
        [
          [60, 15],
          [200, 15],
          [200, 48],
          [300, 48],
        ],
      ],
    ],
  );
  const middle = at("s1").y + 18;
  assert.deepEqual(line(0), [
    [60, middle],
    [300, middle],
  ]);
  const apart = at("b1").y - at("b0").y - 30;
  assert.ok(apart >= SPACING.node - 0.01, `${apart} between them`);
});

check("two boxes of a column keep apart sideways too", () => {
  const { at } = straightened(
    200,
    [
      node("b0", 60, 0, 60, 30),
      node("b1", 0, 44, 56, 30),
      circle("s1", 300, 48),
      node("b2", 300, -10, 36, 26),
    ],
    [
      [
        "b0",
        "s1",
        [
          [120, 15],
          [200, 15],
          [200, 48],
          [300, 48],
        ],
      ],
    ],
  );
  const [a, b] = [at("b0"), at("b1")];
  const apart = b.y - a.y - a.height;
  assert.ok(apart >= SPACING.node - 0.01, `${apart} between them`);
});

check("no step gets so low that it looks like a slip", () => {
  const { line } = straightened(
    94,
    [
      node("b0", 0, 0, 60, 20),
      node("b1", 0, 48, 60, 20),
      node("b2", 40, 24, 20, 10),
      node("b3", 130, 5, 40, 30),
      node("b6", 230, 24, 30, 4),
      circle("s1", 300, 41.3),
      node("b4", 300, -10.7, 36, 20),
      node("b5", 300, 73.3, 36, 20),
    ],
    [
      [
        "b0",
        "s1",
        [
          [60, 10],
          [100, 10],
          [100, 47],
          [200, 47],
          [200, 40],
          [300, 40],
        ],
      ],
      [
        "b1",
        "s1",
        [
          [60, 58],
          [220, 58],
          [220, 50],
          [300, 50],
        ],
      ],
      [
        "b6",
        "s1",
        [
          [260, 26],
          [300, 26],
        ],
      ],
    ],
  );
  const points = line(1);
  const steps = points
    .slice(1)
    .map(([, y], i) => Math.abs(y - points[i][1]))
    .filter((step) => step > 0);
  assert.ok(
    steps.every((step) => step > 7.9),
    `steps of ${steps}`,
  );
});

/** The name below a circle, from 61 to 97 for one around 38. */
const NAME: Label = { x: -10, y: 41, width: 56, height: 36 };

check("no line runs through a circle's name", () => {
  const { line } = straightened(
    200,
    [
      node("b0", 0, 110, 40, 20),
      circle("s0", 100, 38, [NAME]),
      circle("s1", 300, 80),
      node("b1", 300, 112, 36, 20),
    ],
    [
      [
        "b0",
        "s1",
        [
          [40, 120],
          [200, 120],
          [200, 90],
          [300, 90],
        ],
      ],
    ],
  );
  const [, y] = line(0)[0];
  assert.ok(y >= 97 + SPACING.edgeNode - 0.01, `a line at ${y}`);
});

check("no box moves over a circle's name", () => {
  const { at } = straightened(
    200,
    [
      circle("s0", 100, 38, [NAME]),
      node("b0", 100, 120, 60, 20),
      circle("s1", 300, 80),
      node("b1", 300, 112, 36, 20),
    ],
    [
      [
        "b0",
        "s1",
        [
          [160, 130],
          [200, 130],
          [200, 90],
          [300, 90],
        ],
      ],
    ],
  );
  const { y } = at("b0");
  assert.ok(y >= 97 + SPACING.node - 0.01, `a box at ${y}`);
});

check("a circle's name stays in the picture", () => {
  const { at } = straightened(
    97,
    [
      node("b0", 0, 50, 40, 20),
      node("b1", 0, 26, 40, 10),
      circle("s0", 100, 38, [NAME]),
    ],
    [
      [
        "b0",
        "s0",
        [
          [40, 60],
          [70, 60],
          [70, 38],
          [100, 38],
        ],
      ],
    ],
  );
  const bottom = at("s0").y + NAME.y + NAME.height;
  assert.ok(bottom <= 97.01, `a name down to ${bottom}`);
});

assert.deepEqual(failed, []);
console.log("room for boxes, steps and names: ok");
