// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/release-packages-from-builder-workflow.test.ts
//
// .github/workflows/release-packages-from-builder.yml puts a release's
// packages from a build machine of the maintainers' own into the release
// without their passing the maintainer's slow line: the Mac signs only the
// packages' hashes and uploads the .sig files, this workflow fetches the
// packages from the build machine, checks them and uploads them. Its steps
// are scripts/ci/release-packages-from-builder.ts (tested in
// scripts/ci/release-packages-from-builder.test.ts); this checks the shape
// of the workflow around them.
//
// What would break it: an input pasted into a script (an address or a file
// name chosen to run code with a token that writes releases), an upload that
// runs before or without the signature check, the writer of the updater's
// list taken from the workflow's own commit instead of the release commit's,
// or a write permission beyond the one job that uploads.
import assert from "node:assert/strict";
import { YAML } from "bun";
import { readFileSync } from "fs";
import { join, resolve } from "path";

import { findViolations } from "./check-workflows.ts";

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonMap = { [key: string]: Json };
const isMap = (value: Json | undefined): value is JsonMap =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const root = resolve(import.meta.dir, "..");
const WORKFLOW = ".github/workflows/release-packages-from-builder.yml";
const text = readFileSync(join(root, WORKFLOW), "utf8");
const doc = YAML.parse(text) as Json;
assert.ok(isMap(doc), `${WORKFLOW} is no map`);

// It passes the repository's own rules for workflows.
assert.deepEqual(
  findViolations([{ path: WORKFLOW, text }]),
  [],
  "check-workflows",
);

// Started by hand (by the release script on the maintainer's Mac) with
// exactly these inputs.
{
  const on = doc["on"] ?? doc["true"];
  assert.ok(isMap(on), "on: is a map");
  assert.deepEqual(
    Object.keys(on),
    ["workflow_dispatch"],
    "only workflow_dispatch starts it",
  );
  const dispatch = on["workflow_dispatch"];
  const inputs = isMap(dispatch) ? dispatch["inputs"] : null;
  assert.ok(isMap(inputs), "it has inputs");
  assert.deepEqual(
    Object.keys(inputs).sort(),
    ["assets", "commit", "platforms", "replace_published", "tag"],
    "the inputs",
  );
  for (const name of ["assets", "commit", "platforms", "tag"]) {
    const input = inputs[name];
    assert.ok(
      isMap(input) && input["required"] === true,
      `input ${name} is required`,
    );
  }
  const replace = inputs["replace_published"];
  assert.ok(isMap(replace), "replace_published is described");
  assert.equal(replace["type"], "boolean", "replace_published is a boolean");
  assert.equal(
    replace["default"],
    false,
    "replace_published is off by default",
  );
}

// The token reads, except in the one job that uploads.
assert.ok(isMap(doc["permissions"]), "top-level permissions");
assert.deepEqual(
  doc["permissions"],
  { contents: "read" },
  "the token only reads at the top",
);
const jobs = doc["jobs"];
assert.ok(isMap(jobs), "jobs");
const writers = Object.entries(jobs).filter(
  ([, job]) =>
    isMap(job) &&
    isMap(job["permissions"]) &&
    Object.values(job["permissions"]).includes("write"),
);
assert.equal(writers.length, 1, "one job writes");
const [jobName, job] = writers[0];
assert.ok(isMap(job));
assert.deepEqual(
  job["permissions"],
  { contents: "write" },
  `${jobName} writes contents only`,
);
assert.ok(!text.includes("secrets."), "no secret: GITHUB_TOKEN alone");

// No input or event text is pasted into a script.
const steps = (Array.isArray(job["steps"]) ? job["steps"] : []).filter(isMap);
for (const step of steps) {
  const run = step["run"];
  if (typeof run !== "string") continue;
  assert.ok(
    !/\$\{\{/.test(run),
    `step "${step["name"]}" has no \${{ }} in its script; values come through env:`,
  );
}

// The order: the plan, the release's .sig files, the packages, the check,
// and only then the upload and the updater's list.
const indexOf = (pattern: RegExp) => {
  const index = steps.findIndex(
    (s) => typeof s["run"] === "string" && pattern.test(s["run"] as string),
  );
  assert.ok(index >= 0, `a step runs ${pattern}`);
  return index;
};
const plan = indexOf(/release-packages-from-builder\.ts plan\b/);
const release = indexOf(/release-packages-from-builder\.ts release\b/);
const fetch = indexOf(/release-packages-from-builder\.ts fetch\b/);
const verify = indexOf(/release-packages-from-builder\.ts verify\b/);
const upload = indexOf(/release-packages-from-builder\.ts upload\b/);
// The writer runs from where the release commit's copy was put.
const writer = indexOf(/bun "\$RUNNER_TEMP\/release-commit\/latest-json\.ts"/);
assert.ok(
  plan < release &&
    release < fetch &&
    fetch < verify &&
    verify < upload &&
    upload < writer,
  "plan < release < fetch < verify < upload < writer",
);

// Nothing after a failed check: no step from the upload on runs on failure.
for (const step of steps.slice(upload)) {
  const condition = String(step["if"] ?? "");
  assert.ok(
    !/always\(\)|failure\(\)|cancelled\(\)/.test(condition),
    `step "${step["name"]}" runs only after the steps before it passed`,
  );
}

// The writer is the release commit's (git show), and it requires the
// platforms' entries.
{
  const run = String(steps[writer]["run"]);
  assert.ok(
    /--require/.test(run),
    "the writer requires the platforms' entries",
  );
  assert.ok(
    /--release-id/.test(run),
    "the writer is told the release by its id",
  );
  const fromCommit = steps
    .slice(0, writer)
    .some(
      (s) =>
        typeof s["run"] === "string" &&
        /git show "\$COMMIT:scripts\/latest-json\.ts"/.test(s["run"] as string),
    );
  assert.ok(
    fromCommit,
    'the writer comes from the release commit (git show "$COMMIT:scripts/latest-json.ts")',
  );
  const conf = steps
    .slice(0, plan)
    .some(
      (s) =>
        typeof s["run"] === "string" &&
        /git show "\$COMMIT:src-tauri\/tauri\.conf\.json"/.test(
          s["run"] as string,
        ),
    );
  assert.ok(
    conf,
    "the public key and the version come from the release commit's tauri.conf.json",
  );
}

// The commit is checked before git uses it.
{
  const firstGit = steps.findIndex(
    (s) =>
      typeof s["run"] === "string" &&
      /\bgit (fetch|show)\b/.test(s["run"] as string),
  );
  assert.ok(firstGit >= 0, "a step fetches the release commit");
  const run = String(steps[firstGit]["run"]);
  assert.ok(
    /\[\[ "\$COMMIT" =~ \^\[0-9a-f\]\{40\}\$ \]\]/.test(run),
    "the commit is checked to be 40 hex digits before git sees it",
  );
}

console.log(
  `${WORKFLOW}: shape as expected (${steps.length} steps in ${jobName})`,
);
