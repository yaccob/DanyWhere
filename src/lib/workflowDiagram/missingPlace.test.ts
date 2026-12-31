// Where the release of a key is missing in the picture (`releasesLacked`): a state
// of the workflow is drawn once for each recording it is come to with, and only
// one of its drawings is the one a box that lacks the release comes to.
// Run with: bun src/lib/workflowDiagram/missingPlace.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Lacks } from "@/bindings";
import type { Moves } from "./draw";
import { keysMissed, releasesLacked } from "./fromView";

/** A way of a picture: its state, its event and its key, and where it leads. */
type Way = [
  from: number,
  on: Moves,
  key: string,
  to: number | null,
  lacks?: Lacks[],
];

/** The states of the picture by their places, each the state of the workflow it
 * shows. */
const placesOf = (circles: number[], all: Way[]) => {
  const ways = all.map(([from, on, key, to, lacks]) => {
    return { from, on, key, to, lacks };
  });
  return ways.map((way) =>
    (way.lacks ?? []).flatMap((lack) =>
      releasesLacked(lack, way, ways, (at, circle) => circles[at] === circle),
    ),
  );
};
const release = (state: number, ...keys: string[]): Lacks => ({
  kind: "release",
  keys,
  state,
});
const noEnd = (state: number, ...keys: string[]): Lacks => ({
  kind: "end-of-recording",
  keys,
  state,
});
const f9 = (from: number) => [{ from, keys: "f9" }];

// F5 leads to 1, where F9 begins a recording and stays: 1 is drawn without it
// and, as 2, with it. The release is missing where F9 is down, for F5 too, though
// that comes to the other one first.
assert.deepEqual(
  placesOf(
    [0, 1, 1],
    [
      [0, "release", "f5", 1, [release(1, "f9")]],
      [1, "press", "f9", 2, [release(1, "f9")]],
      [2, "press", "f6", null],
    ],
  ),
  [f9(2), f9(2), []],
);

// Two ways into two drawings, each with the release missing at its own, whether
// its key goes down on that way or before it.
for (const [on, key] of [
  ["press", "ctrl+f9"],
  ["release", "f5"],
] as const)
  assert.deepEqual(
    placesOf(
      [0, 1, 1],
      [
        [0, on, key, 1, [release(1, "f9")]],
        [0, on, key, 2, [release(1, "f9")]],
      ],
    ),
    [f9(1), f9(2)],
  );

// Where a recording has no end and a key is down, its release is missing too;
// of several keys each. Where none is down there, or none could end it, none is.
assert.deepEqual(
  placesOf(
    [0, 1],
    [
      [0, "press", "f9", 1, [noEnd(1, "f9", "f8")]],
      [0, "release", "f9", 1, [noEnd(1)]],
      [0, "press", "f5", 1, [{ kind: "way-to-rest", state: 1 }]],
      [0, "press", "f6", null, [{ kind: "never-happens" }]],
    ],
  ),
  [[...f9(1), { from: 1, keys: "f8" }], [], [], []],
);

// A ring comes to an end, and a state no way leads to has a place all the same.
assert.deepEqual(
  placesOf(
    [0, 1, 2, 3],
    [
      [0, "press", "f5", 1, [release(3, "f9")]],
      [1, "press", "f6", 2],
      [2, "press", "f7", 1],
      [3, "press", "f8", null],
    ],
  ),
  [f9(3), [], [], []],
);
// Not drawn at all, it has none.
assert.deepEqual(
  placesOf([0, 1], [[0, "press", "f9", 1, [release(7, "f9")]]]),
  [[]],
);

// Which lacks miss a release the core says too, where a state in between stays
// for its place in the compact picture (`diagram/taps.rs`): the same ones.
const F9 = ["f9"];
const one: { [K in Lacks["kind"]]: Extract<Lacks, { kind: K }> } = {
  release: { kind: "release", keys: F9, state: 1 },
  "end-of-recording": { kind: "end-of-recording", keys: F9, state: 1 },
  "down-at-rest": { kind: "down-at-rest", keys: F9, exit: "w1" },
  "way-to-rest": { kind: "way-to-rest", state: 1 },
  step: {
    kind: "step",
    action: "Insert",
    need: "insert",
    exit: "w1",
    recorded: "no",
  },
  "not-carried-out": { kind: "not-carried-out", exit: "w1" },
  "only-drops": { kind: "only-drops", exit: "w1" },
  "key-not-sent": {
    kind: "key-not-sent",
    exit: "w1",
    keys: "shift",
    why: "modifiers_alone",
  },
  fault: { kind: "fault", exit: "w1", code: "unknown-step" },
  "never-happens": { kind: "never-happens" },
  "nobody-comes": { kind: "nobody-comes" },
};
const core = readFileSync(
  join(
    import.meta.dir,
    "../../../src-tauri/crates/danywhere-core/src/workflow/diagram/taps.rs",
  ),
  "utf8",
);
const [, named = ""] =
  /let release_missing = [^{]*\{\s*([^=]*)=> \{\s*\*state == shown\.circle && !keys\.is_empty\(\)/.exec(
    core,
  ) ?? [];
const kinds = [...named.matchAll(/Lacks::(\w+) \{ state, keys \}/g)].map(
  ([, name]) => name.replace(/(?!^)[A-Z]/g, "-$&").toLowerCase(),
);
assert.ok(kinds.length > 0, "taps.rs says it otherwise now: read it anew here");
assert.deepEqual(
  Object.values(one)
    .filter((lack) => keysMissed(lack).length > 0)
    .map(({ kind }) => kind)
    .sort(),
  kinds.sort(),
);

console.log("missingPlace: every release at the drawing it is missing in");
