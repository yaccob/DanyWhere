// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/flow-coverage.test.ts
//
// What scripts/flow-coverage.ts reads out of `llvm-cov export`, on a made-up
// source and its answer; the build and the tests it runs aren't run here.
import assert from "node:assert/strict";
import { readFileSync } from "fs";
import { resolve } from "path";
import {
  answered,
  functionsOf,
  linesRun,
  logLines,
  measure,
  readAnswers,
  table,
  testLines,
  type Exported,
} from "./flow-coverage";

const SOURCE = `use std::fmt;

impl<T: Copy> Follow<T> {
    /// A brace in a comment: {
    pub(in super::super) fn runs(&self) -> bool {
        if self.lost {
            warn!("lost: }}");
            return false;
        }
        true
    }

    #[cfg(test)]
    fn only_in_tests(&self) {
        nothing();
    }
}

impl fmt::Display for Follow<u8> {
    fn fmt(&self) {}
}

fn alone(a: char) -> bool {
    a == '{'
}

#[cfg(test)]
#[path = "x.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
mod inline {
    fn helper() {}
}

pub trait Runner: Send + 'static {
    fn starts(&self) {}
}
`;

// ---- the source ------------------------------------------------------------

assert.deepEqual(functionsOf(SOURCE), [
  { name: "Follow::runs", from: 5, to: 11 },
  { name: "Follow::only_in_tests", from: 14, to: 16 },
  { name: "Follow::fmt", from: 20, to: 20 },
  { name: "alone", from: 23, to: 25 },
  { name: "helper", from: 33, to: 33 },
  { name: "Runner::starts", from: 37, to: 37 },
]);
assert.deepEqual(
  [...testLines(SOURCE)],
  [13, 14, 15, 16, 27, 28, 29, 31, 32, 33, 34],
);

// ---- the lines -------------------------------------------------------------

// A function that ran, a branch in it that didn't, and what follows it.
assert.deepEqual(
  [
    ...linesRun([
      [5, 5, 3, true, true, false],
      [6, 22, 0, true, true, false],
      [9, 10, 3, true, false, false],
      [11, 6, 0, false, false, false],
    ]),
  ],
  [
    [5, true],
    // The condition ran, and the branch begins on its line.
    [6, true],
    [7, false],
    [8, false],
    // The branch ends here and nothing begins: as the branch it is in.
    [9, false],
    [10, true],
    [11, true],
  ],
);

// What a line of the log says is no place of its own.
assert.deepEqual(logLines(SOURCE), [[7, 19, 7, 29, 0]]);

// ---- the whole -------------------------------------------------------------

const ROOT = "/repo/core/src/";
const PATH = `${ROOT}follow.rs`;
const regions = (branch: number): number[][] => [
  [5, 5, 6, 21, 3, 0, 0, 0],
  [6, 22, 9, 10, branch, 0, 0, 0],
  [7, 13, 7, 30, 0, 0, 0, 0],
  [7, 20, 7, 25, 0, 0, 0, 0],
  [10, 9, 10, 13, 3, 0, 0, 0],
  // A gap, no code.
  [9, 10, 10, 9, 0, 0, 0, 3],
];
const exported = (branch: number, other: number): Exported => ({
  data: [
    {
      files: [
        {
          filename: PATH,
          segments: [
            [5, 5, 3, true, true, false],
            [6, 22, branch + other, true, true, false],
            [9, 10, 3, true, false, false],
            [11, 6, 0, false, false, false],
            [14, 5, 0, true, true, false],
            [16, 6, 0, false, false, false],
            [23, 1, 0, true, true, false],
            [25, 2, 0, false, false, false],
          ],
        },
      ],
      functions: [
        // Two copies of a generic function.
        { filenames: [PATH], regions: regions(branch) },
        { filenames: ["/repo/core/src/other.rs", PATH], regions: regions(other).map((one) => one.with(5, 1)) }, // prettier-ignore
        { filenames: [PATH], regions: [[14, 5, 16, 6, 0, 0, 0, 0]] },
        { filenames: [PATH], regions: [[23, 1, 25, 2, 0, 0, 0, 0]] },
      ],
    },
  ],
});
const sources = new Map([
  ["follow.rs", SOURCE],
  ["types_only.rs", "pub struct A;\n"],
]);

const never = measure(exported(0, 0), sources, ROOT);
assert.deepEqual(
  [...never.files],
  [["follow.rs", { lines: [4, 10], regions: [2, 6] }]],
);
assert.deepEqual(never.functions.get("follow.rs\tFollow::runs"), {
  lines: [4, 7],
  regions: [2, 5],
});
// The region inside the branch isn't told beside it, and no test's is.
assert.deepEqual(never.missing, [
  {
    file: "follow.rs",
    name: "Follow::runs",
    region: [6, 22, 9, 10, 0],
    code: "{",
  },
  {
    file: "follow.rs",
    name: "alone",
    region: [23, 1, 25, 2, 0],
    code: "(all of it)",
  },
]);

// One copy that took the branch is enough; what is inside is told then.
const once = measure(exported(0, 2), sources, ROOT);
assert.deepEqual(once.files.get("follow.rs")?.regions, [3, 6]);
assert.deepEqual(
  once.missing.map((one) => one.code),
  ['warn!("lost: }}")', "(all of it)"],
);

// ---- the answers -----------------------------------------------------------

const read = readAnswers(
  [
    "# a comment",
    "",
    "follow.rs\tFollow::runs\twarn!\tnever\tthe log",
    "follow.rs\talone\t*\topen\tnobody knows",
    "follow.rs\talone\t*\tperhaps\tno such kind",
    "follow.rs alone * open",
    "follow.rs\talone\t*\topen\t ",
  ].join("\n"),
);
assert.equal(read.answers.length, 2);
assert.deepEqual(
  read.problems.map((one) => one.split(":")[0]),
  ["line 5", "line 6", "line 7"],
);
const all = answered(once.missing, read.answers);
assert.deepEqual(
  all.places.map(([, answer]) => answer?.kind),
  ["never", "open"],
);
assert.deepEqual(all.idle, []);
// A place without an answer, and an answer without a place.
const less = answered(never.missing, read.answers);
assert.deepEqual(
  less.places.map(([, answer]) => answer?.kind),
  [undefined, "open"],
);
assert.deepEqual(
  less.idle.map((one) => one.code),
  ["warn!"],
);

// ---- the table -------------------------------------------------------------

assert.deepEqual(table(never.files).split("\n").slice(1), [
  "follow.rs       4/10   40 %        2/6   33 %",
  "all             4/10   40 %        2/6   33 %",
]);

// ---- the real answers ------------------------------------------------------

const real = readAnswers(
  readFileSync(resolve(import.meta.dir, "flow-coverage.tsv"), "utf8"),
);
assert.deepEqual(real.problems, []);

console.log("flow-coverage: all checks passed");
