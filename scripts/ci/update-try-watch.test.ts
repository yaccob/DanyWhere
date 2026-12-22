// Standalone check of scripts/ci/update-try-watch.sh: what it says about the
// runner's state, played with a stand-in for its look at Windows. Run with:
//   bun scripts/ci/update-try-watch.test.ts
import assert from "node:assert";
import { spawnSync } from "child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import { join } from "path";

const script = join(import.meta.dir, "update-try-watch.sh");
let passed = 0;

/** Runs the watcher for `looks` looks of the stand-in, which says the
 * given states one after the other, and gives its output and log. */
function watch(states: string[], env: Record<string, string> = {}) {
  const dir = mkdtempSync(join(tmpdir(), "update-try-watch-test-"));
  const states_file = join(dir, "states");
  writeFileSync(states_file, states.join("\n") + "\n");
  const look = join(dir, "look.sh");
  writeFileSync(
    look,
    `#!/usr/bin/env bash\nn=$(cat "${dir}/n" 2>/dev/null || echo 0)\nn=$((n + 1))\necho "$n" > "${dir}/n"\nsed -n "\${n}p" "${states_file}"\n`,
  );
  const done = spawnSync("bash", [script, join(dir, "watch.log"), "1"], {
    encoding: "utf8",
    timeout: 30_000,
    env: {
      ...process.env,
      UPDATE_TRY_WATCH_LOOK: `bash ${look}`,
      UPDATE_TRY_WATCH_EVERY: "0",
      UPDATE_TRY_WATCH_LOOKS: String(states.length),
      GITHUB_ACTIONS: "true",
      ...env,
    },
  });
  const log = readFileSync(join(dir, "watch.log"), "utf8");
  rmSync(dir, { recursive: true, force: true });
  return { status: done.status, out: done.stdout, log };
}

const line = (renames: string, restarts: number) =>
  `10:00:00 free_mb=9000 cpu=5% processes=150 danywhere=1 msiexec=0 webview2=4 pending_renames=${renames} installer_in_progress=False restart_logs=${restarts}`;

{
  const { status, out, log } = watch([
    line("False", 0),
    line("False", 0),
    line("True", 0),
    line("True", 0),
    line("True", 1),
    line("True", 1),
  ]);
  assert.equal(status, 0);
  const warnings = out.split("\n").filter((l) => l.startsWith("::warning"));
  assert.equal(warnings.length, 2, out);
  assert.ok(warnings[0].includes("pending_renames=True"), warnings[0]);
  assert.ok(warnings[1].includes("restart_logs=1"), warnings[1]);
  assert.equal(
    log.split("\n").filter((l) => l.startsWith("watch: ")).length,
    6,
  );
  assert.ok(!log.includes("::warning"), "the log file holds the lines only");
  passed++;
  console.log("ok - a restart Windows waits for is said once, as it comes");
}

{
  const { out } = watch([line("True", 2), line("True", 2)]);
  assert.equal(
    out.split("\n").filter((l) => l.startsWith("::warning")).length,
    0,
    out,
  );
  passed++;
  console.log("ok - what the runner held before the watch began says nothing");
}

{
  const { out } = watch([line("False", 0), line("True", 0)], {
    GITHUB_ACTIONS: "",
  });
  assert.equal(
    out.split("\n").filter((l) => l.startsWith("::warning")).length,
    0,
    out,
  );
  passed++;
  console.log("ok - off GitHub no annotation");
}

console.log(`update-try-watch: ${passed} passed`);
