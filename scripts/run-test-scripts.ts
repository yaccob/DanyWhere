// scripts/run-test-scripts.ts — Run every standalone test script
//
// The logic tests under src/ and scripts/ are plain scripts, `*.test.ts`,
// that a check failing makes exit with a code other than 0 (`node:assert`
// throws, or the script counts and calls `process.exit(1)`). The component
// tests, `*.test.tsx`, run under `bun test` instead (`test:components`).
//
// This finds every such script, runs each with `bun <file>`, a few at a time,
// prints the output of each that fails and exits 1 if any did. A new script
// runs in the CI without being listed anywhere.
//
// Run with:
//   bun run test:scripts                       # every script
//   bun scripts/run-test-scripts.ts src/lib    # those under these folders

import { Glob } from "bun";
import { availableParallelism } from "os";
import { relative, resolve } from "path";

/** Where the scripts live, from the repository's root. */
export const SCRIPT_FOLDERS = ["src", "scripts"];

/** How long one script may take before it counts as failed. */
const TIMEOUT_MS = 120_000;

export type ScriptResult = {
  path: string;
  ok: boolean;
  /** The exit code, or null when the script was stopped. */
  code: number | null;
  output: string;
  ms: number;
};

/** The test scripts under `folders` (relative to `root`), sorted, as paths
 * relative to `root`. Component tests (`*.test.tsx`) are not among them. */
export function findTestScripts(root: string, folders: string[]): string[] {
  const glob = new Glob("**/*.test.ts");
  const found = new Set<string>();
  for (const folder of folders) {
    for (const path of glob.scanSync({ cwd: resolve(root, folder) })) {
      if (path.split("/").includes("node_modules")) continue;
      found.add(relative(root, resolve(root, folder, path)));
    }
  }
  return [...found].sort();
}

/** Runs one script with this bun, from `root`. */
async function runOne(root: string, path: string): Promise<ScriptResult> {
  const start = performance.now();
  const child = Bun.spawn([process.execPath, path], {
    cwd: root,
    stdout: "pipe",
    stderr: "pipe",
    env: { ...process.env, FORCE_COLOR: "0" },
  });
  let stopped = false;
  const timer = setTimeout(() => {
    stopped = true;
    child.kill();
  }, TIMEOUT_MS);
  const [stdout, stderr, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  clearTimeout(timer);
  const output =
    stdout +
    stderr +
    (stopped ? `\nstopped after ${TIMEOUT_MS / 1000} s\n` : "");
  return {
    path,
    ok: !stopped && code === 0,
    code: stopped ? null : code,
    output,
    ms: Math.round(performance.now() - start),
  };
}

/** Runs `paths` (relative to `root`), at most `parallel` at a time, in the
 * order given. */
export async function runTestScripts(
  root: string,
  paths: string[],
  parallel = Math.max(1, Math.min(4, availableParallelism())),
): Promise<ScriptResult[]> {
  const results: ScriptResult[] = new Array(paths.length);
  let next = 0;
  const worker = async () => {
    while (next < paths.length) {
      const index = next++;
      results[index] = await runOne(root, paths[index]);
    }
  };
  await Promise.all(Array.from({ length: parallel }, worker));
  return results;
}

async function main() {
  const root = resolve(import.meta.dir, "..");
  const folders =
    process.argv.length > 2 ? process.argv.slice(2) : SCRIPT_FOLDERS;
  const paths = findTestScripts(root, folders);
  if (paths.length === 0) {
    console.error(`run-test-scripts: no *.test.ts under ${folders.join(", ")}`);
    process.exit(1);
  }

  const results = await runTestScripts(root, paths);
  const failed = results.filter((result) => !result.ok);
  for (const result of results) {
    console.log(
      `${result.ok ? "ok  " : "FAIL"} ${result.path} (${result.ms} ms)`,
    );
  }
  for (const result of failed) {
    const how = result.code === null ? "stopped" : `exit ${result.code}`;
    console.error(`\n==== ${result.path} (${how})\n${result.output.trimEnd()}`);
  }
  if (failed.length > 0) {
    console.error(
      `\nrun-test-scripts: ${failed.length} of ${results.length} scripts failed`,
    );
    process.exit(1);
  }
  console.log(`run-test-scripts: all ${results.length} scripts passed`);
}

if (import.meta.main) await main();
