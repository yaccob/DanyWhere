// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/sharplight-feed.test.ts
//
// scripts/ci/sharplight-feed.sh against a lock file and a package folder of
// the test's own, without a network: where the way `prebuilt` takes
// Sharplight's packages from. A lock file with a line "nuget" names a package
// folder laid out as nuget.org's (here a folder on this disk, as file://);
// each package must then have the checksum the lock file pins, and no sign-in
// is asked for. A lock file without that line still asks for the artifact of
// Sharplight's workflow run. A package is a zip, and the script reads it
// without `unzip` where there is none (GitHub's Windows ARM64 runners since
// their image 20261207): the tests take programs away from PATH for that.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "sharplight-feed.sh");
const VERSION = "0.6.0-alpha.4242";
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const PACKAGES = ["Sharplight.Core", "Sharplight.Import.Gguf"];

type Sandbox = { dir: string; source: string; feed: string; lock: string };
type Outcome = { code: number | null; output: string; lastLine: string };

const sandboxes: string[] = [];

const sha256 = (path: string) =>
  createHash("sha256").update(readFileSync(path)).digest("hex");

/** The text each package's assembly holds in these tests. */
const assemblyOf = (id: string) => `the assembly of ${id}`;

// The bash every run starts, found once on this process's PATH, so that a run
// with a PATH of its own still starts the same one.
const BASH = spawnSync("bash", ["-c", "command -v bash"], {
  encoding: "utf8",
}).stdout.trim();

/** Where nuget.org's package folder keeps a package: lower case throughout. */
function sourcePath(box: Sandbox, id: string): string {
  const lower = id.toLowerCase();
  return join(box.source, lower, VERSION, `${lower}.${VERSION}.nupkg`);
}

/** A package as the script reads it: a zip with the assembly it names. */
function writePackage(box: Sandbox, id: string, content: string) {
  const stage = mkdtempSync(join(box.dir, "stage-"));
  mkdirSync(join(stage, "lib/net11.0"), { recursive: true });
  writeFileSync(join(stage, "lib/net11.0", `${id}.dll`), content);
  const target = sourcePath(box, id);
  mkdirSync(resolve(target, ".."), { recursive: true });
  rmSync(target, { force: true });
  const zipped = spawnSync("zip", ["-q", "-r", target, "lib"], { cwd: stage });
  assert.equal(zipped.status, 0, `zip failed: ${zipped.stderr}`);
}

/**
 * A package folder with every package, and a lock file that pins their
 * checksums. `nuget`: whether the lock file names the folder.
 */
function sandbox(nuget = true): Sandbox {
  const dir = mkdtempSync(join(tmpdir(), "sharplight-feed-test-"));
  sandboxes.push(dir);
  const box = {
    dir,
    source: join(dir, "source"),
    feed: join(dir, "feed"),
    lock: join(dir, "sharplight.lock"),
  };
  const lines = [
    "# a lock file of the test",
    `commit ${COMMIT}`,
    `version ${VERSION}`,
    "packed-version 0.6.0-danywhere.4242",
    "repository example/sharplight",
  ];
  if (nuget) {
    lines.push(`nuget file://${box.source}`);
  } else {
    lines.push("run 1", "artifact 2", `artifact-sha256 ${"0".repeat(64)}`);
  }
  for (const id of PACKAGES) {
    writePackage(box, id, assemblyOf(id));
    lines.push(`package ${sha256(sourcePath(box, id))} ${id}`);
  }
  writeFileSync(box.lock, lines.join("\n") + "\n");
  return box;
}

function run(
  box: Sandbox,
  way: string,
  env: Record<string, string> = {},
): Outcome {
  const clean = { ...process.env };
  delete clean.GH_TOKEN;
  delete clean.REPORT;
  const result = spawnSync(BASH, [SCRIPT, way, box.feed], {
    env: { ...clean, SHARPLIGHT_LOCK: box.lock, ...env },
    encoding: "utf8",
    timeout: 60_000,
  });
  const output = `${result.stdout}${result.stderr}`;
  const lines = result.stdout.trim().split("\n");
  return { code: result.status, output, lastLine: lines[lines.length - 1] };
}

const feedFiles = (box: Sandbox) =>
  existsSync(box.feed) ? readdirSync(box.feed).sort() : [];

/**
 * A PATH like this process's, without the programs named: one folder with a
 * link to every other program on PATH, the first of each name, as the shell
 * would find it.
 */
function pathWithout(box: Sandbox, ...missing: string[]): string {
  const bin = mkdtempSync(join(box.dir, "bin-"));
  for (const dir of (process.env.PATH ?? "").split(":")) {
    let names: string[];
    try {
      names = readdirSync(dir);
    } catch {
      continue;
    }
    for (const name of names) {
      if (missing.includes(name)) continue;
      try {
        symlinkSync(join(dir, name), join(bin, name));
      } catch {
        // an earlier folder on PATH has a program of this name, which wins
      }
    }
  }
  return bin;
}

/** Whether a program on this PATH named `tar` or `bsdtar` reads zip files. */
function tarReadsZip(path: string): boolean {
  return ["bsdtar", "tar"].some((name) => {
    const version = spawnSync(join(path, name), ["--version"], {
      encoding: "utf8",
    });
    return version.status === 0 && /bsdtar/.test(version.stdout);
  });
}

/** The report's line for a package, and the assembly checksum it gives. */
function reportedAssembly(report: string, id: string): string | undefined {
  const line = readFileSync(report, "utf8")
    .split("\n")
    .find((entry) => entry.startsWith(`package ${id} `));
  return line?.match(/ dll=([0-9a-f]{64})/)?.[1];
}

/** A run of `prebuilt` with this PATH, its report and what it says of each assembly. */
function prebuiltWith(box: Sandbox, path: string) {
  const report = join(box.dir, "report.txt");
  const outcome = run(box, "prebuilt", { PATH: path, REPORT: report });
  return { outcome, report };
}

const expectedAssembly = (id: string) =>
  createHash("sha256").update(assemblyOf(id)).digest("hex");

const tests: [string, () => Promise<void>][] = [];
function test(name: string, body: () => Promise<void>) {
  tests.push([name, body]);
}

test("a lock file that names a package folder: the feed holds each package under Sharplight's name", async () => {
  const box = sandbox();
  const outcome = run(box, "prebuilt");
  assert.equal(outcome.code, 0, outcome.output);
  assert.deepEqual(
    feedFiles(box),
    PACKAGES.map((id) => `${id}.${VERSION}.nupkg`).sort(),
  );
});

test("a lock file that names a package folder: the packages are the folder's, byte for byte", async () => {
  const box = sandbox();
  const outcome = run(box, "prebuilt");
  assert.equal(outcome.code, 0, outcome.output);
  for (const id of PACKAGES) {
    assert.equal(
      sha256(join(box.feed, `${id}.${VERSION}.nupkg`)),
      sha256(sourcePath(box, id)),
    );
  }
});

test("a lock file that names a package folder: the last line is the version, as for the artifact", async () => {
  const box = sandbox();
  const outcome = run(box, "prebuilt");
  assert.equal(outcome.code, 0, outcome.output);
  assert.equal(outcome.lastLine, VERSION);
});

test("a lock file that names a package folder: no sign-in is asked for", async () => {
  const box = sandbox();
  const outcome = run(box, "prebuilt");
  assert.equal(outcome.code, 0, outcome.output);
  assert.doesNotMatch(outcome.output, /GH_TOKEN/);
});

test("a package folder with other bytes than the lock file pins: the step fails and names the package", async () => {
  const box = sandbox();
  writePackage(box, PACKAGES[1], "another assembly under the same name");
  const outcome = run(box, "prebuilt");
  assert.notEqual(outcome.code, 0, outcome.output);
  assert.match(outcome.output, /Sharplight\.Import\.Gguf.*checksum/);
});

test("a package folder with other bytes than the lock file pins: the package does not stay in the feed", async () => {
  const box = sandbox();
  writePackage(box, PACKAGES[1], "another assembly under the same name");
  run(box, "prebuilt");
  assert.equal(
    feedFiles(box).includes(`${PACKAGES[1]}.${VERSION}.nupkg`),
    false,
  );
});

test("a package the folder does not have: the step fails", async () => {
  const box = sandbox();
  rmSync(sourcePath(box, PACKAGES[0]));
  const outcome = run(box, "prebuilt");
  assert.notEqual(outcome.code, 0, outcome.output);
});

test("a package without a checksum in the lock file: the step fails rather than take it unchecked", async () => {
  const box = sandbox();
  writePackage(box, "Sharplight.Metal", "the assembly of Sharplight.Metal");
  appendFileSync(box.lock, "package  Sharplight.Metal\n");
  const outcome = run(box, "prebuilt");
  assert.notEqual(outcome.code, 0, outcome.output);
});

test("the feed filled from a package folder passes `check`", async () => {
  const box = sandbox();
  assert.equal(run(box, "prebuilt").code, 0);
  const outcome = run(box, "check");
  assert.equal(outcome.code, 0, outcome.output);
  assert.equal(outcome.lastLine, VERSION);
});

test("`check` refuses a feed whose package was changed afterwards", async () => {
  const box = sandbox();
  assert.equal(run(box, "prebuilt").code, 0);
  appendFileSync(join(box.feed, `${PACKAGES[0]}.${VERSION}.nupkg`), "x");
  const outcome = run(box, "check");
  assert.equal(outcome.code, 1, outcome.output);
});

test("a lock file without a package folder: the artifact's way, which asks for the sign-in", async () => {
  const box = sandbox(false);
  const outcome = run(box, "prebuilt");
  assert.notEqual(outcome.code, 0, outcome.output);
  assert.match(outcome.output, /GH_TOKEN/);
  assert.deepEqual(feedFiles(box), []);
});

test("a system without unzip (GitHub's Windows ARM64 runners since their image 20261207): the feed is filled", async () => {
  const box = sandbox();
  const { outcome } = prebuiltWith(box, pathWithout(box, "unzip"));
  assert.equal(outcome.code, 0, outcome.output);
  assert.equal(outcome.lastLine, VERSION);
  assert.deepEqual(
    feedFiles(box),
    PACKAGES.map((id) => `${id}.${VERSION}.nupkg`).sort(),
  );
});

test("a system without unzip: the report gives each package's assembly checksum, as with unzip", async () => {
  const box = sandbox();
  const { outcome, report } = prebuiltWith(box, pathWithout(box, "unzip"));
  assert.equal(outcome.code, 0, outcome.output);
  for (const id of PACKAGES) {
    assert.equal(reportedAssembly(report, id), expectedAssembly(id), id);
  }
});

test("a system without unzip and python3, with a tar that reads zip (macOS's, Windows' own): the report as with unzip", async () => {
  const box = sandbox();
  const path = pathWithout(box, "unzip", "python3");
  if (!tarReadsZip(path)) {
    console.log(
      "  (no tar here that reads zip: the next test covers this machine)",
    );
    return;
  }
  const { outcome, report } = prebuiltWith(box, path);
  assert.equal(outcome.code, 0, outcome.output);
  for (const id of PACKAGES) {
    assert.equal(reportedAssembly(report, id), expectedAssembly(id), id);
  }
});

test("a system with nothing that reads zip: the step fails and says what it looked for", async () => {
  const box = sandbox();
  const { outcome } = prebuiltWith(
    box,
    pathWithout(box, "unzip", "python3", "tar", "bsdtar"),
  );
  assert.notEqual(outcome.code, 0, outcome.output);
  assert.match(outcome.output, /unzip/);
  assert.match(outcome.output, /python3/);
  assert.doesNotMatch(outcome.output, /command not found/);
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    await body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 12).join("\n")}\n`,
    );
  }
}
for (const dir of sandboxes) rmSync(dir, { recursive: true, force: true });
if (failed > 0) {
  console.error(`sharplight-feed: ${failed} of ${tests.length} checks failed`);
  process.exit(1);
}
console.log(`sharplight-feed: all ${tests.length} checks passed`);
