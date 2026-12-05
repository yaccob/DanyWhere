// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/run-test-scripts.test.ts
//
// scripts/run-test-scripts.ts on made-up scripts in a temporary folder: each
// way a script can fail counts as failed, and the component tests are left
// to `bun test`.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import { join } from "path";
import { findTestScripts, runTestScripts } from "./run-test-scripts";

const root = mkdtempSync(join(tmpdir(), "run-test-scripts-"));
try {
  const write = (path: string, text: string) => {
    mkdirSync(join(root, path, ".."), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  write("src/a/passes.test.ts", `console.log("fine");\n`);
  write(
    "src/a/exits.test.ts",
    `console.error("1 of 2 checks failed");\nprocess.exit(1);\n`,
  );
  write(
    "src/b/asserts.test.ts",
    `import assert from "node:assert/strict";\nassert.equal(1, 2);\n`,
  );
  write("src/b/rejects.test.ts", `await Promise.reject(new Error("late"));\n`);
  write("src/b/Page.test.tsx", `throw new Error("a component test");\n`);
  write("src/node_modules/x/dep.test.ts", `throw new Error("a dependency");\n`);
  write("scripts/tool.test.ts", `console.log("fine");\n`);
  write("docs/elsewhere.test.ts", `throw new Error("not a script folder");\n`);

  // every script under the folders, sorted; no component test, nothing
  // from node_modules or other folders
  const paths = findTestScripts(root, ["src", "scripts"]);
  assert.deepEqual(paths, [
    "scripts/tool.test.ts",
    "src/a/exits.test.ts",
    "src/a/passes.test.ts",
    "src/b/asserts.test.ts",
    "src/b/rejects.test.ts",
  ]);

  // a failing assert, an exit code and a rejected promise all fail; the
  // output of a failed script comes along
  const results = await runTestScripts(root, paths, 2);
  assert.deepEqual(
    results.map((result) => [result.path, result.ok]),
    [
      ["scripts/tool.test.ts", true],
      ["src/a/exits.test.ts", false],
      ["src/a/passes.test.ts", true],
      ["src/b/asserts.test.ts", false],
      ["src/b/rejects.test.ts", false],
    ],
  );
  assert.equal(results[1].code, 1);
  assert.match(results[1].output, /1 of 2 checks failed/);
  assert.match(
    results[3].output,
    /AssertionError|Expected values to be strictly equal/,
  );
  assert.match(results[4].output, /late/);
} finally {
  rmSync(root, { recursive: true, force: true });
}

console.log("run-test-scripts: all checks passed");
