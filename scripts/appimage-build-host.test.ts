// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/appimage-build-host.test.ts
//
// Which runner builds the AppImage. An AppImage carries the libraries of the
// system it is built on, and what is compiled there asks for that system's C
// library: built on Ubuntu 24.04 it needed glibc 2.38 and 2.39 and did not
// start under Debian 12 and Ubuntu 22.04 (DanyWhere 0.9.5). So every workflow
// builds it on Ubuntu 22.04 (glibc 2.35), the oldest release that has
// WebKitGTK 4.1. A matrix row that moves the AppImage to a newer runner fails
// here. So does a list of the AppImage's libraries
// (licenses/appimage-libraries.json) that is pinned to other rows than the
// ones that build the release's AppImage.
//
// GitHub retires its Ubuntu 22.04 runners on 2027-04-17
// (actions/runner-images issue 14254). So the rows named `ubuntu-22.04` and
// `ubuntu-22.04-arm` are no machines any more: each runs on a newer machine
// (`runner`) in a container of Ubuntu 22.04 (`container`), and `platform`
// stays the name of the build. A row that names Ubuntu 22.04 without such a
// container fails here too.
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
  runner: string;
  container: string;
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
        runner: typeof row["runner"] === "string" ? row["runner"] : "",
        container: typeof row["container"] === "string" ? row["container"] : "",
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

/** The rows named for Ubuntu 22.04 that don't build there: in a container of
 * `ubuntu:22.04`, on the newer machine of the same architecture. */
function notInContainer(text: string): string[] {
  return linuxRows(text)
    .filter((row) => APPIMAGE_RUNNERS.includes(row.platform))
    .filter((row) => {
      const machine = row.platform.endsWith("-arm")
        ? "ubuntu-24.04-arm"
        : "ubuntu-24.04";
      return row.container !== "ubuntu:22.04" || row.runner !== machine;
    })
    .map(
      (row) =>
        `job \`${row.job}\` names \`${row.platform}\` but runs on \`${row.runner}\` in \`${row.container}\``,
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
  // release.yml is Handy's, switched off in the settings and left alone.
  assert.deepEqual(
    files
      .filter(({ name }) => name !== "release.yml")
      .flatMap(({ name, text }) =>
        notInContainer(text).map(
          (line) => `.github/workflows/${name}: ${line}`,
        ),
      ),
    [],
  );
  assert.deepEqual(
    notInContainer(
      [
        "jobs:",
        "  b:",
        "    strategy:",
        "      matrix:",
        "        include:",
        '          - platform: "ubuntu-22.04"',
        '            runner: "ubuntu-22.04"',
        "    uses: ./x.yml",
      ].join("\n"),
    ),
    ["job `b` names `ubuntu-22.04` but runs on `ubuntu-22.04` in ``"],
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

// the list of the AppImage's libraries
{
  // licenses/appimage-libraries.json names the Ubuntu packages the AppImage
  // carries, so it holds only for the runners the AppImage was built on. Its
  // `pinnedBy` says which they are, and `check:licenses` fails when a pinned
  // text is gone. A pin on a runner is worth that only on the workflow that
  // builds the release, and only when its text also says that the row builds
  // the AppImage: until 0.9.5 two pins named rows of Handy's disabled
  // release.yml, and one of them went on holding after its runner had stopped
  // building the AppImage.
  const RELEASE = ".github/workflows/release-danywhere.yml";
  const LIST = "licenses/appimage-libraries.json";
  const root = resolve(import.meta.dir, "..");
  const list = JSON.parse(readFileSync(join(root, LIST), "utf8")) as {
    distribution: string;
    pinnedBy: { file: string; contains?: string }[];
  };
  const building = linuxRows(readFileSync(join(root, RELEASE), "utf8")).filter(
    buildsAppImage,
  );

  /** The pins that name a runner: where, which, and whether the pinned text
   * also holds the `--bundles` that make the row build the AppImage. */
  const runnerPins = list.pinnedBy.flatMap((pin) => {
    const text = pin.contains ?? "";
    const platform = /platform: "([^"]+)"/.exec(text);
    if (!platform) return [];
    return [
      {
        file: pin.file,
        platform: platform[1],
        appimage: /--bundles[ =][\w,]*\bappimage\b/.test(text),
      },
    ];
  });

  assert.deepEqual(
    runnerPins
      .filter((pin) => pin.file !== RELEASE)
      .map(
        (pin) =>
          `${LIST} pins \`${pin.platform}\` in ${pin.file}, which doesn't build the release`,
      ),
    [],
  );
  assert.deepEqual(
    runnerPins
      .filter((pin) => !pin.appimage)
      .map(
        (pin) =>
          `${LIST} pins \`${pin.platform}\` without the \`--bundles\` that make it build the AppImage`,
      ),
    [],
  );
  assert.deepEqual(
    runnerPins.map((pin) => pin.platform).sort(),
    building.map((row) => row.platform).sort(),
    `${LIST} pins other runners than the ones that build the release's AppImage`,
  );
  for (const row of building) {
    const release = /^ubuntu-(\d+\.\d+)/.exec(row.platform)?.[1];
    assert.ok(
      release !== undefined &&
        list.distribution.startsWith(`Ubuntu ${release} `),
      `${LIST} says its packages are those of ${list.distribution}, and \`${row.platform}\` builds the AppImage for ${row.target}`,
    );
  }
}

console.log("appimage-build-host: all checks passed");
