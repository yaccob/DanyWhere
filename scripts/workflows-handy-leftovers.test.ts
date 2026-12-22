// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/workflows-handy-leftovers.test.ts
//
// What Handy left in the workflows. Its own release workflow, release.yml,
// was never DanyWhere's (the releases are release-danywhere.yml and
// release-packages-from-builder.yml), and the build test's packages went
// out under Handy's name, `handy-test`, which a signed-in GitHub user sees.
// Neither may come back.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "fs";
import { join, resolve } from "path";

const dir = resolve(import.meta.dir, "..", ".github", "workflows");
const names = readdirSync(dir)
  .filter((name) => /\.ya?ml$/.test(name))
  .sort();

const problems: string[] = [];
if (names.includes("release.yml")) {
  problems.push(".github/workflows/release.yml: Handy's release workflow");
}
for (const name of names) {
  readFileSync(join(dir, name), "utf8")
    .split("\n")
    .forEach((line, index) => {
      if (line.includes("handy-test")) {
        problems.push(
          `.github/workflows/${name}:${index + 1}: handy-test (${line.trim()})`,
        );
      }
    });
}

assert.deepEqual(problems, [], `${problems.length} of Handy's leftovers`);
console.log("workflows-handy-leftovers: all checks passed");
