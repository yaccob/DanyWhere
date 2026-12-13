// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/release-workflow-linux-switch.test.ts
//
// The release workflow builds the Linux packages only for the forms its input
// `linux` names. The maintainers build a release's Linux packages on build
// machines of their own and sign and upload them from their Mac; the workflow
// still builds Windows, and builds a Linux form only when that form's machine
// could not be had. So the input picks per architecture, and the job that
// writes latest.json asks for a form's entries only when that form was built
// here: the entries of packages that came from elsewhere are in the release
// already, and the one writer (scripts/latest-json.ts) lists every package
// whose signature the release holds.
//
// What would break it: a Linux row in a job without the input's condition
// (it would build and upload over the maintainers' packages), a job that
// mixes Linux with Windows or the two architectures (one condition could not
// tell them apart), or the last job asking for Linux entries of a form that
// was not built here.
//
// Windows the same way, with the input `windows` (a boolean, on by default):
// the maintainers build both Windows packages on a Windows machine of their
// own and upload them from their Mac, and the workflow builds Windows only
// when that machine could not be had. So every Windows row hangs on the
// input, no other row does, and the last job asks for the Windows entries
// only when the Windows job built them.
import assert from "node:assert/strict";
import { YAML } from "bun";
import { readFileSync } from "fs";
import { join, resolve } from "path";

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonMap = { [key: string]: Json };
const isMap = (value: Json | undefined): value is JsonMap =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const root = resolve(import.meta.dir, "..");
const WORKFLOW = ".github/workflows/release-danywhere.yml";
const doc = YAML.parse(readFileSync(join(root, WORKFLOW), "utf8")) as Json;
assert.ok(isMap(doc), `${WORKFLOW} is no map`);
const jobs = doc["jobs"];
assert.ok(isMap(jobs), `${WORKFLOW} has no jobs`);

// the input
{
  const on = doc["on"];
  const dispatch = isMap(on) ? on["workflow_dispatch"] : null;
  const inputs = isMap(dispatch) ? dispatch["inputs"] : null;
  const linux = isMap(inputs) ? inputs["linux"] : null;
  assert.ok(isMap(linux), `${WORKFLOW} has no input \`linux\``);
  assert.equal(linux["type"], "choice", "the input `linux` is a choice");
  assert.deepEqual(
    [...((linux["options"] as string[]) ?? [])].sort(),
    ["aarch64", "all", "none", "x86_64"],
    "the input `linux` offers all, none, x86_64 and aarch64",
  );
  // Until the maintainers' own Linux packages are the rule in every release,
  // a run without the input builds what it always built.
  assert.equal(linux["default"], "all", "the input `linux` defaults to all");
}

type Row = { job: string; system: "linux" | "windows" | "macos"; arch: string };
const rows: Row[] = [];
for (const [job, definition] of Object.entries(jobs)) {
  const strategy = isMap(definition) ? definition["strategy"] : null;
  const matrix = isMap(strategy) ? strategy["matrix"] : null;
  const include = isMap(matrix) ? matrix["include"] : null;
  if (!Array.isArray(include)) continue;
  for (const row of include) {
    if (!isMap(row)) continue;
    const platform = String(row["platform"] ?? "");
    const target = String(row["target"] ?? "");
    const system = platform.includes("ubuntu")
      ? "linux"
      : platform.includes("windows")
        ? "windows"
        : "macos";
    rows.push({ job, system, arch: target.split("-")[0] });
  }
}

/** The values of `inputs.linux` a job's condition lets through, when the
 * condition is nothing but `inputs.linux == '<value>'` joined by `||`. */
function linuxValues(condition: string): string[] | null {
  const inner = condition
    .trim()
    .replace(/^\$\{\{\s*/, "")
    .replace(/\s*\}\}$/, "");
  const parts = inner.split("||").map((part) => part.trim());
  const values: string[] = [];
  for (const part of parts) {
    const match = /^inputs\.linux == '([a-z0-9_]+)'$/.exec(part);
    if (!match) return null;
    values.push(match[1]);
  }
  return values.sort();
}

// the Linux jobs
const linuxJobs = new Map<string, string>(); // job -> arch
{
  const linuxRows = rows.filter((row) => row.system === "linux");
  assert.deepEqual(
    [...new Set(linuxRows.map((row) => row.arch))].sort(),
    ["aarch64", "x86_64"],
    "the workflow still builds Linux for both architectures",
  );
  for (const job of new Set(linuxRows.map((row) => row.job))) {
    const inJob = rows.filter((row) => row.job === job);
    const archs = [...new Set(inJob.map((row) => row.arch))];
    assert.ok(
      inJob.every((row) => row.system === "linux"),
      `job ${job} mixes Linux with other systems`,
    );
    assert.equal(
      archs.length,
      1,
      `job ${job} builds Linux for ${archs.join(" and ")}`,
    );
    const definition = jobs[job] as JsonMap;
    const values = linuxValues(String(definition["if"] ?? ""));
    assert.deepEqual(
      values,
      ["all", archs[0]].sort(),
      `job ${job} runs for inputs.linux ${values ? values.join(", ") : `"${definition["if"] ?? ""}"`}, not for all and ${archs[0]} alone`,
    );
    linuxJobs.set(job, archs[0]);
  }
}

// Windows and macOS do not hang on the input
for (const row of rows.filter((row) => row.system !== "linux")) {
  const condition = String((jobs[row.job] as JsonMap)["if"] ?? "");
  assert.ok(
    !condition.includes("inputs.linux"),
    `job ${row.job} (${row.system}) hangs on inputs.linux`,
  );
}

// the last job asks for a form's entries only when that form was built here
{
  const last = jobs["latest-json"];
  assert.ok(isMap(last), `${WORKFLOW} has no job latest-json`);
  const needs = (last["needs"] as string[]) ?? [];
  for (const job of new Set(rows.map((row) => row.job))) {
    assert.ok(needs.includes(job), `latest-json does not wait for ${job}`);
  }
  const steps = (last["steps"] as JsonMap[]) ?? [];
  const writer = steps.find((step) =>
    String(step["run"] ?? "").includes("scripts/latest-json.ts"),
  );
  assert.ok(writer, "latest-json runs scripts/latest-json.ts");
  const run = String(writer["run"]);
  const env = (writer["env"] as JsonMap) ?? {};
  assert.ok(
    !/--require linux-(\s|$|")/.test(run),
    "latest-json asks for every Linux entry at once",
  );
  for (const [job, arch] of linuxJobs) {
    const variable = Object.entries(env).find(
      ([, value]) =>
        String(value).replace(/\s+/g, " ") ===
        `\${{ needs.${job}.result == 'success' }}`,
    )?.[0];
    assert.ok(variable, `latest-json has no variable for whether ${job} built`);
    const guarded = new RegExp(
      `if \\[ "\\$${variable}" = true \\]; then\\s+require\\+=\\(--require linux-${arch}\\)`,
    );
    assert.ok(
      guarded.test(run),
      `latest-json does not ask for linux-${arch} exactly when ${job} built`,
    );
  }
}

console.log("release-workflow-linux-switch: all checks passed");

// --- Windows: the input `windows` ---------------------------------------------

/** A job's condition without the `${{ }}` around it. */
const bare = (condition: string): string =>
  condition
    .trim()
    .replace(/^\$\{\{\s*/, "")
    .replace(/\s*\}\}$/, "")
    .trim();

// the input
{
  const on = doc["on"];
  const dispatch = isMap(on) ? on["workflow_dispatch"] : null;
  const inputs = isMap(dispatch) ? dispatch["inputs"] : null;
  const windows = isMap(inputs) ? inputs["windows"] : null;
  assert.ok(isMap(windows), `${WORKFLOW} has no input \`windows\``);
  assert.equal(windows["type"], "boolean", "the input `windows` is a boolean");
  // Until the maintainers' own Windows packages are the rule in every release,
  // a run without the input builds what it always built.
  assert.equal(
    windows["default"],
    true,
    "the input `windows` defaults to true",
  );
}

// the Windows jobs
const windowsJobs = new Set<string>();
{
  const windowsRows = rows.filter((row) => row.system === "windows");
  assert.deepEqual(
    [...new Set(windowsRows.map((row) => row.arch))].sort(),
    ["aarch64", "x86_64"],
    "the workflow still builds Windows for both architectures",
  );
  for (const job of new Set(windowsRows.map((row) => row.job))) {
    const inJob = rows.filter((row) => row.job === job);
    assert.ok(
      inJob.every((row) => row.system === "windows"),
      `job ${job} mixes Windows with other systems`,
    );
    const condition = String((jobs[job] as JsonMap)["if"] ?? "");
    assert.equal(
      bare(condition),
      "inputs.windows",
      `job ${job} runs on "${condition}", not on inputs.windows alone`,
    );
    windowsJobs.add(job);
  }
}

// Linux and macOS do not hang on the input, and neither does a job that
// builds nothing (the release itself, the updater's list)
for (const [job, definition] of Object.entries(jobs)) {
  if (windowsJobs.has(job)) continue;
  const condition = isMap(definition) ? String(definition["if"] ?? "") : "";
  assert.ok(
    !condition.includes("inputs.windows"),
    `job ${job} hangs on inputs.windows`,
  );
}

// the last job asks for the Windows entries only when Windows was built here
{
  const last = jobs["latest-json"] as JsonMap;
  const needs = (last["needs"] as string[]) ?? [];
  const steps = (last["steps"] as JsonMap[]) ?? [];
  const writer = steps.find((step) =>
    String(step["run"] ?? "").includes("scripts/latest-json.ts"),
  ) as JsonMap;
  const run = String(writer["run"]);
  const env = (writer["env"] as JsonMap) ?? {};
  assert.equal(
    (run.match(/--require windows-/g) ?? []).length,
    windowsJobs.size,
    "latest-json asks for the Windows entries once per Windows job",
  );
  for (const job of windowsJobs) {
    assert.ok(needs.includes(job), `latest-json does not wait for ${job}`);
    const variable = Object.entries(env).find(
      ([, value]) =>
        String(value).replace(/\s+/g, " ") ===
        `\${{ needs.${job}.result == 'success' }}`,
    )?.[0];
    assert.ok(variable, `latest-json has no variable for whether ${job} built`);
    const guarded = new RegExp(
      `if \\[ "\\$${variable}" = true \\]; then\\s+require\\+=\\(--require windows-\\)`,
    );
    assert.ok(
      guarded.test(run),
      `latest-json does not ask for windows- exactly when ${job} built`,
    );
  }
}

console.log("release-workflow-linux-switch: Windows checks passed");
