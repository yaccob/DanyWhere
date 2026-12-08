// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/appimage-build-host.test.ts
//
// Which runner builds the AppImage. An AppImage carries the libraries of the
// system it is built on, and what is compiled there asks for that system's C
// library: built on Ubuntu 24.04 it needed glibc 2.38 and 2.39 and did not
// start under Debian 12 and Ubuntu 22.04 (DanyWhere 0.9.5). So every workflow
// builds it on Ubuntu 22.04 (glibc 2.35), the oldest release that has
// WebKitGTK 4.1. A matrix row that moves the AppImage to a newer runner fails
// here.
//
// GitHub retires its Ubuntu 22.04 runners on 2027-04-17
// (actions/runner-images issue 14254). Whoever moves the AppImage then needs
// another way to the same C library, such as a build in a container of
// Ubuntu 22.04, and changes this check with it.
import assert from "node:assert/strict";
import { YAML } from "bun";
import { readdirSync, readFileSync } from "fs";
import { join, resolve } from "path";

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonMap = { [key: string]: Json };

const isMap = (value: Json | undefined): value is JsonMap =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** A matrix row that builds on a Linux runner. */
type LinuxRow = {
  job: string;
  platform: string;
  target: string;
  /** The packages the row asks Tauri for; "all" without `--bundles`. */
  bundles: string[] | "all";
};

/** The runners an AppImage may be built on. */
const APPIMAGE_RUNNERS = ["ubuntu-22.04", "ubuntu-22.04-arm"];

/** The rows of every job's `strategy.matrix.include` that name an Ubuntu
 * runner as their `platform`. */
function linuxRows(text: string): LinuxRow[] {
  const doc = YAML.parse(text) as Json;
  const jobs = isMap(doc) && isMap(doc["jobs"]) ? doc["jobs"] : {};
  const rows: LinuxRow[] = [];
  for (const [job, definition] of Object.entries(jobs)) {
    const strategy = isMap(definition) ? definition["strategy"] : null;
    const matrix = isMap(strategy) ? strategy["matrix"] : null;
    const include = isMap(matrix) ? matrix["include"] : null;
    if (!Array.isArray(include)) continue;
    for (const row of include) {
      if (!isMap(row)) continue;
      const platform = row["platform"];
      if (typeof platform !== "string" || !platform.includes("ubuntu")) {
        continue;
      }
      const args = typeof row["args"] === "string" ? row["args"] : "";
      const named = /--bundles[ =]([\w,]+)/.exec(args);
      rows.push({
        job,
        platform,
        target: typeof row["target"] === "string" ? row["target"] : "",
        bundles: named ? named[1].split(",") : "all",
      });
    }
  }
  return rows;
}

const buildsAppImage = (row: LinuxRow): boolean =>
  row.bundles === "all" || row.bundles.includes("appimage");

/** The rows that build an AppImage on a runner newer than Ubuntu 22.04, one
 * line each. */
function misplaced(text: string): string[] {
  return linuxRows(text)
    .filter(buildsAppImage)
    .filter((row) => !APPIMAGE_RUNNERS.includes(row.platform))
    .map(
      (row) =>
        `job \`${row.job}\` builds the AppImage for ${row.target} on \`${row.platform}\`, not on Ubuntu 22.04`,
    );
}

/** A workflow whose one job has these matrix rows. */
const workflowWith = (...rows: [platform: string, args: string][]): string =>
  [
    "on: workflow_dispatch",
    "permissions:",
    "  contents: read",
    "jobs:",
    "  build:",
    "    strategy:",
    "      matrix:",
    "        include:",
    ...rows.flatMap(([platform, args]) => [
      `          - platform: "${platform}"`,
      `            args: "${args}"`,
      '            target: "x86_64-unknown-linux-gnu"',
    ]),
    "    uses: ./.github/workflows/build.yml",
  ].join("\n") + "\n";

// the rule on made-up workflows
{
  // the AppImage on Ubuntu 22.04, for both architectures; other packages
  // wherever they like
  assert.deepEqual(
    misplaced(
      workflowWith(
        ["ubuntu-22.04", "--bundles deb,appimage"],
        ["ubuntu-24.04", "--bundles rpm"],
        ["ubuntu-22.04-arm", "--bundles appimage"],
        ["ubuntu-24.04-arm", "--bundles deb,rpm"],
      ),
    ),
    [],
  );

  // the AppImage on a newer runner
  assert.deepEqual(
    misplaced(
      workflowWith(
        ["ubuntu-22.04", "--bundles deb"],
        ["ubuntu-24.04", "--bundles appimage,rpm"],
        ["ubuntu-24.04-arm", "--bundles appimage,deb,rpm"],
      ),
    ),
    [
      "job `build` builds the AppImage for x86_64-unknown-linux-gnu on `ubuntu-24.04`, not on Ubuntu 22.04",
      "job `build` builds the AppImage for x86_64-unknown-linux-gnu on `ubuntu-24.04-arm`, not on Ubuntu 22.04",
    ],
  );
  assert.equal(
    misplaced(workflowWith(["ubuntu-26.04-arm", "--bundles appimage"])).length,
    1,
  );
  assert.equal(
    misplaced(workflowWith(["ubuntu-latest", "--bundles=appimage"])).length,
    1,
  );

  // a Linux row without `--bundles` builds every package, the AppImage too
  assert.equal(misplaced(workflowWith(["ubuntu-24.04", ""])).length, 1);
  assert.deepEqual(misplaced(workflowWith(["ubuntu-22.04", ""])), []);

  // macOS and Windows build no AppImage
  assert.deepEqual(
    misplaced(
      workflowWith(
        ["macos-26", "--target aarch64-apple-darwin"],
        ["windows-latest", ""],
      ),
    ),
    [],
  );

  // a workflow without a matrix has no row
  assert.deepEqual(
    misplaced("on: push\npermissions: {}\njobs:\n  a:\n    runs-on: x\n"),
    [],
  );
}

// the repository's own workflows
{
  const dir = resolve(import.meta.dir, "..", ".github", "workflows");
  const files = readdirSync(dir)
    .filter((name) => /\.ya?ml$/.test(name))
    .sort()
    .map((name) => ({ name, text: readFileSync(join(dir, name), "utf8") }));

  assert.deepEqual(
    files.flatMap(({ name, text }) =>
      misplaced(text).map((line) => `.github/workflows/${name}: ${line}`),
    ),
    [],
  );

  // The workflows that build DanyWhere's packages each still build an
  // AppImage for both architectures: the rule above must not hold only
  // because the AppImage is gone.
  for (const name of [
    "build-test.yml",
    "main-build.yml",
    "release-danywhere.yml",
  ]) {
    const file = files.find((candidate) => candidate.name === name);
    assert.ok(file, `.github/workflows/${name} is missing`);
    const targets = linuxRows(file.text)
      .filter(buildsAppImage)
      .map((row) => row.target)
      .sort();
    assert.deepEqual(
      targets,
      ["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"],
      `.github/workflows/${name} builds the AppImage for: ${targets.join(", ") || "nothing"}`,
    );
  }
}

console.log("appimage-build-host: all checks passed");
