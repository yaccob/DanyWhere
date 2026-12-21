// Standalone assert check. Run with:
//   bun scripts/ci/setup-bun-retry.test.ts
//
// oven-sh/setup-bun downloads Bun from GitHub's releases through
// @actions/tool-cache's `downloadTool`, which tries three times on its own
// but never again after an answer below 500 other than 408 and 429: a 403
// once stopped a release's job for Apple silicon after 17 s. So every
// setup-bun step of the workflows a release and the update try-out run is a
// first try with an `id` and `continue-on-error: true`, followed at once by
// the same action with the same inputs under
// `if: steps.<id>.outcome == 'failure'`, which is skipped where the first
// try worked. A failed second try fails the job as before.
//
// The other workflows (test, code quality, the manual, Playwright, Nix) are
// started again by hand at no cost and keep their single step.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { YAML } from "bun";

const ROOT = resolve(import.meta.dir, "..", "..");

/** The workflows a release runs (build.yml through `workflow_call`), the
 * packages from the builders and the update try-out. */
const WORKFLOWS = [
  "release-danywhere.yml",
  "build.yml",
  "release-packages-from-builder.yml",
  "update-try.yml",
];

const SETUP_BUN = /^oven-sh\/setup-bun@/;

type Step = Record<string, unknown>;

/** What a workflow's setup-bun steps come to: every call (a first try, or a
 * single step), those with their second try, and what is wrong with the
 * others, one line each. */
export function setupBunCalls(text: string): {
  calls: number;
  withRetry: number;
  problems: string[];
} {
  const doc = YAML.parse(text) as { jobs?: Record<string, { steps?: Step[] }> };
  let calls = 0;
  let withRetry = 0;
  const problems: string[] = [];
  for (const [jobId, job] of Object.entries(doc.jobs ?? {})) {
    const steps = Array.isArray(job?.steps) ? job.steps : [];
    const isBun = (step: Step | undefined) =>
      typeof step?.["uses"] === "string" && SETUP_BUN.test(step["uses"]);
    for (let index = 0; index < steps.length; index++) {
      const step = steps[index];
      if (!isBun(step)) continue;
      const where = `job \`${jobId}\` step ${index + 1}`;
      calls++;
      const id = step["id"];
      const next = steps[index + 1];
      const expected = `steps.${String(id)}.outcome == 'failure'`;
      const condition = String(next?.["if"] ?? "")
        .replace(/^\$\{\{\s*([\s\S]*?)\s*\}\}$/, "$1")
        .trim();
      if (typeof id !== "string" || id === "") {
        problems.push(`${where}: no \`id\` for a second try to ask`);
      } else if (step["continue-on-error"] !== true) {
        problems.push(`${where}: no \`continue-on-error: true\``);
      } else if ("if" in step) {
        problems.push(`${where}: an \`if\` of its own`);
      } else if (!isBun(next)) {
        problems.push(`${where}: no second try right after it`);
      } else if (next["uses"] !== step["uses"]) {
        problems.push(`${where}: its second try uses another version`);
      } else if (
        JSON.stringify(next["with"] ?? null) !==
        JSON.stringify(step["with"] ?? null)
      ) {
        problems.push(`${where}: its second try has other inputs`);
      } else if (condition !== expected) {
        problems.push(
          `${where}: its second try runs on \`${condition}\`, not \`${expected}\``,
        );
      } else if ("continue-on-error" in next) {
        problems.push(`${where}: its second try may fail without the job`);
      } else {
        withRetry++;
        index++; // the second try is no call of its own
      }
    }
  }
  return { calls, withRetry, problems };
}

const workflow = (...lines: string[]) => lines.join("\n") + "\n";
const USES =
  "        uses: oven-sh/setup-bun@0c5077e51419868618aeaa5fe8019c62421857d6";
const WITH = ["        with:", "          bun-version-file: package.json"];
const head = ["jobs:", "  a:", "    runs-on: ubuntu-latest", "    steps:"];

// made-up workflows: a pair counts, a single step and a broken pair don't
{
  const pair = (secondIf: string, secondWith = WITH) =>
    workflow(
      ...head,
      "      - name: Setup Bun",
      "        id: setup-bun",
      "        continue-on-error: true",
      USES,
      ...WITH,
      "      - name: Setup Bun (second try)",
      `        if: ${secondIf}`,
      USES,
      ...secondWith,
    );
  assert.deepEqual(
    setupBunCalls(pair("steps.setup-bun.outcome == 'failure'")),
    {
      calls: 1,
      withRetry: 1,
      problems: [],
    },
  );
  assert.equal(
    setupBunCalls(pair("${{ steps.setup-bun.outcome == 'failure' }}"))
      .withRetry,
    1,
  );
  assert.equal(setupBunCalls(pair("failure()")).withRetry, 0);
  assert.equal(
    setupBunCalls(
      pair("steps.setup-bun.outcome == 'failure'", [
        "        with:",
        "          bun-version: 1.0.0",
      ]),
    ).withRetry,
    0,
  );
  assert.deepEqual(
    setupBunCalls(workflow(...head, "      - name: Setup Bun", USES, ...WITH)),
    {
      calls: 1,
      withRetry: 0,
      problems: ["job `a` step 1: no `id` for a second try to ask"],
    },
  );
}

// the real workflows
let failures = 0;
for (const name of WORKFLOWS) {
  const text = readFileSync(
    resolve(ROOT, ".github", "workflows", name),
    "utf8",
  );
  const { calls, withRetry, problems } = setupBunCalls(text);
  console.log(
    `${name}: ${calls} calls of setup-bun, ${withRetry} with a second try`,
  );
  for (const problem of problems) console.error(`  ${name}: ${problem}`);
  if (calls === 0) {
    console.error(
      `  ${name}: no setup-bun found; is the list above still right?`,
    );
    failures++;
  } else if (withRetry !== calls) {
    failures++;
  }
}
if (failures > 0) {
  console.error(
    `setup-bun-retry: ${failures} workflow(s) with a setup-bun step without its second try`,
  );
  process.exit(1);
}
console.log("setup-bun-retry: all checks passed");
