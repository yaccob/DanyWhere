// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/apt-install.test.ts
//
// scripts/ci/apt-install.sh against stand-ins for sudo and apt-get, without a
// network and without root: a download that stands still must not keep a job
// waiting. On 2026-12-08 the step "install dependencies" stood for 30 and 43
// minutes on runners whose region's Ubuntu mirror crawled, where it takes
// half a minute.
//
// The stand-in for apt-get "stands still" by sleeping for ten minutes. Every
// run of the script is bounded here (HARNESS_MS): a script that still waits
// then is stopped with its whole process group and counts as failed.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "apt-install.sh");

/** The time limit the tests give one attempt's network phase, in seconds. */
const LIMIT_S = 1;
/** How long the harness lets the script run before it stops it. */
const HARNESS_MS = 8_000;

const SLOW = "http://slow.example/ubuntu/";
const NEXT = "https://archive.example/ubuntu/";
const LAST = "https://security.example/ubuntu/";
/** A mirror list as apt's mirror method reads it: a URL, a tab, a priority. */
const THREE_MIRRORS = `${SLOW}\tpriority:1\n${NEXT}\tpriority:2\n${LAST}\tpriority:3\n`;

type Scenario =
  | "healthy" // every call succeeds at once
  | "slow-first-mirror" // the lists and the download stand while SLOW is in the list
  | "slow-download" // the lists arrive, the download stands while SLOW is in the list
  | "always-stall" // the lists never arrive, whatever the mirror
  | "fetch-fails" // the download ends at once with apt's error, every time
  | "fetch-fails-once" // the same, but only the first download
  | "install-fails"; // everything is downloaded, then dpkg fails

type Sandbox = { dir: string; mirrors: string; sources: string; log: string };

type Outcome = {
  /** The exit code, or null when the harness had to stop the script. */
  code: number | null;
  stopped: boolean;
  ms: number;
  output: string;
  /** One entry per call of apt-get: "<phase>|<first mirror>|<arguments>". */
  calls: string[];
  /** The mirror list afterwards, or null when there is none. */
  mirrorsAfter: string | null;
};

/** The stand-in for sudo: runs what it is given, as this user. */
const FAKE_SUDO = `#!/bin/sh
exec "$@"
`;

/** The stand-in for apt-get. It notes every call and stands still where the
 * scenario says so. A package that was downloaded leaves a marker; an install
 * without it downloads first, as apt-get does. */
const FAKE_APT_GET = `#!/bin/sh
phase=other
download_only=no
for arg in "$@"; do
  case "$arg" in
    update) phase=update ;;
    install) phase=install ;;
    --download-only|-d) download_only=yes ;;
  esac
done
if [ "$phase" = install ] && [ "$download_only" = yes ]; then phase=download; fi

first=none
slow_listed=no
if [ -f "$FAKE_APT_MIRRORS" ]; then
  first=$(awk 'NF { print $1; exit }' "$FAKE_APT_MIRRORS")
  if grep -q "$FAKE_APT_SLOW" "$FAKE_APT_MIRRORS"; then slow_listed=yes; fi
fi
echo "$phase|$first|$*" >> "$FAKE_APT_LOG"

stall() { exec sleep 600; }
fetches=no
if [ "$phase" = download ]; then fetches=yes; fi
if [ "$phase" = install ] && [ ! -f "$FAKE_APT_LOG.downloaded" ]; then fetches=yes; fi

case "$FAKE_APT_SCENARIO" in
  healthy) ;;
  slow-first-mirror)
    if [ "$slow_listed" = yes ]; then
      if [ "$phase" = update ] || [ "$fetches" = yes ]; then stall; fi
    fi ;;
  slow-download)
    if [ "$slow_listed" = yes ] && [ "$fetches" = yes ]; then stall; fi ;;
  always-stall)
    if [ "$phase" = update ] || [ "$fetches" = yes ]; then stall; fi ;;
  fetch-fails|fetch-fails-once)
    if [ "$fetches" = yes ]; then
      if [ "$FAKE_APT_SCENARIO" = fetch-fails ] || [ ! -f "$FAKE_APT_LOG.failed-once" ]; then
        : > "$FAKE_APT_LOG.failed-once"
        echo "E: Failed to fetch http://ports.example/pool/main/p/patchelf_1_arm64.deb  404  Not Found" >&2
        echo "E: Some files failed to download" >&2
        exit 100
      fi
    fi ;;
  install-fails)
    if [ "$phase" = install ]; then echo "E: Sub-process /usr/bin/dpkg returned an error code (1)" >&2; exit 100; fi ;;
esac
if [ "$phase" = download ]; then : > "$FAKE_APT_LOG.downloaded"; fi
exit 0
`;

/** A stand-in for coreutils' timeout, for a computer that has none (macOS
 * without Homebrew's coreutils): "timeout -k <s> <s> <command> ...", exit
 * 124 when the time is up. Like the real one it ends the whole group it
 * started, not only its own child. */
const FAKE_TIMEOUT = `#!/usr/bin/perl
use strict; use warnings;
my $kill_after = 0;
if (@ARGV && $ARGV[0] eq '-k') { shift @ARGV; $kill_after = shift @ARGV; }
my $limit = shift @ARGV;
my $pid = fork();
if ($pid == 0) { setpgrp(0, 0); exec @ARGV or exit 127; }
my $timed_out = 0;
local $SIG{ALRM} = sub { $timed_out = 1; kill 'TERM', -$pid; };
alarm $limit;
waitpid($pid, 0);
my $status = $?;
alarm 0;
exit 124 if $timed_out;
exit(($status & 127) ? 128 + ($status & 127) : $status >> 8);
`;

const sandboxes: string[] = [];

/** A sandbox with the stand-ins, a mirror list (or none) and apt's sources.
 * `listed` says whether the sources fetch through the mirror list, as on the
 * x64 runners, or name an archive themselves, as on the ARM runners. */
function sandbox(mirrors: string | null, listed = true): Sandbox {
  const dir = mkdtempSync(join(tmpdir(), "apt-install-test-"));
  sandboxes.push(dir);
  const bin = join(dir, "bin");
  mkdirSync(bin);
  const tool = (name: string, text: string) => {
    writeFileSync(join(bin, name), text);
    chmodSync(join(bin, name), 0o755);
  };
  tool("sudo", FAKE_SUDO);
  tool("apt-get", FAKE_APT_GET);
  const hasTimeout = spawnSync("sh", ["-c", "command -v timeout"]).status === 0;
  if (!hasTimeout || process.env.APT_INSTALL_TEST_FAKE_TIMEOUT === "1") {
    tool("timeout", FAKE_TIMEOUT);
  }
  const list = join(dir, "apt-mirrors.txt");
  if (mirrors !== null) writeFileSync(list, mirrors);
  const sources = join(dir, "apt");
  mkdirSync(join(sources, "sources.list.d"), { recursive: true });
  writeFileSync(
    join(sources, "sources.list.d", "ubuntu.sources"),
    listed
      ? `Types: deb\nURIs: mirror+file:${list}\nSuites: noble noble-updates\n`
      : "Types: deb\nURIs: http://ports.example/ubuntu-ports\nSuites: noble noble-updates\n",
  );
  return { dir, mirrors: list, sources, log: join(dir, "calls.log") };
}

function run(
  box: Sandbox,
  scenario: Scenario,
  packages: string[],
): Promise<Outcome> {
  const start = performance.now();
  const child = spawn("/bin/bash", [SCRIPT, ...packages], {
    // A process group of its own, so that the harness can stop the script
    // together with a stand-in that stands still.
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
    env: {
      ...process.env,
      PATH: `${join(box.dir, "bin")}:${process.env.PATH}`,
      APT_INSTALL_ATTEMPT_SECONDS: String(LIMIT_S),
      APT_INSTALL_MIRROR_LIST: box.mirrors,
      APT_INSTALL_SOURCES_DIR: box.sources,
      FAKE_APT_SCENARIO: scenario,
      FAKE_APT_LOG: box.log,
      FAKE_APT_MIRRORS: box.mirrors,
      FAKE_APT_SLOW: SLOW,
    },
  });
  let output = "";
  child.stdout.on("data", (chunk) => (output += String(chunk)));
  child.stderr.on("data", (chunk) => (output += String(chunk)));
  return new Promise((done) => {
    let stopped = false;
    const timer = setTimeout(() => {
      stopped = true;
      try {
        process.kill(-child.pid!, "SIGKILL");
      } catch {
        // already gone
      }
    }, HARNESS_MS);
    child.on("close", (code) => {
      clearTimeout(timer);
      // Whatever the script left behind in its group goes too.
      try {
        process.kill(-child.pid!, "SIGKILL");
      } catch {
        // nothing left
      }
      done({
        code: stopped ? null : code,
        stopped,
        ms: Math.round(performance.now() - start),
        output,
        calls: existsSync(box.log)
          ? readFileSync(box.log, "utf8").trim().split("\n")
          : [],
        mirrorsAfter: existsSync(box.mirrors)
          ? readFileSync(box.mirrors, "utf8")
          : null,
      });
    });
  });
}

/** The phases of the calls, in order: "update", "download", "install". */
const phases = (outcome: Outcome) => outcome.calls.map((c) => c.split("|")[0]);
/** The first mirror each call saw. */
const mirrorsSeen = (outcome: Outcome) =>
  outcome.calls.map((c) => c.split("|")[1]);

/** Fails with the script's output when the harness had to stop it. */
function returned(outcome: Outcome) {
  assert.equal(
    outcome.stopped,
    false,
    `the script still waited after ${HARNESS_MS} ms; its calls: ${outcome.calls.join(" ; ")}`,
  );
}

const tests: [string, () => Promise<void>][] = [];
function test(name: string, body: () => Promise<void>) {
  tests.push([name, body]);
}

test("a healthy mirror: the packages are installed, pinned versions as given", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "healthy", ["patchelf", "libfoo-dev=1.2-3"]);
  returned(outcome);
  assert.equal(outcome.code, 0);
  const install = outcome.calls.filter((c) => c.startsWith("install|"));
  assert.equal(install.length, 1);
  assert.match(install[0], /install -y .*patchelf libfoo-dev=1\.2-3$/);
});

test("a healthy mirror: the lists, then the download, then the installation", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "healthy", ["patchelf"]);
  returned(outcome);
  assert.deepEqual(phases(outcome), ["update", "download", "install"]);
  const download = outcome.calls[1];
  assert.match(download, /--download-only/);
  assert.match(download, /patchelf$/);
});

test("a healthy mirror: the mirror list stays as it was", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "healthy", ["patchelf"]);
  returned(outcome);
  assert.equal(outcome.mirrorsAfter, THREE_MIRRORS);
});

test("the first mirror stands still: the script does not wait for it", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "slow-first-mirror", ["patchelf"]);
  returned(outcome);
  assert.equal(outcome.code, 0);
});

test("the first mirror stands still: the second attempt leaves it out", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "slow-first-mirror", ["patchelf"]);
  returned(outcome);
  assert.deepEqual(phases(outcome), [
    "update",
    "update",
    "download",
    "install",
  ]);
  assert.deepEqual(mirrorsSeen(outcome), [SLOW, NEXT, NEXT, NEXT]);
  assert.equal(
    outcome.mirrorsAfter,
    `${NEXT}\tpriority:2\n${LAST}\tpriority:3\n`,
  );
});

test("the first mirror stands still: the log names the mirror that was left out", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "slow-first-mirror", ["patchelf"]);
  returned(outcome);
  assert.match(outcome.output, /slow\.example/);
  assert.match(outcome.output, /attempt 2/i);
});

test("the lists arrive but the download stands still: the same way out", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "slow-download", ["patchelf"]);
  returned(outcome);
  assert.equal(outcome.code, 0);
  assert.deepEqual(phases(outcome), [
    "update",
    "download",
    "update",
    "download",
    "install",
  ]);
  assert.deepEqual(mirrorsSeen(outcome).slice(2), [NEXT, NEXT, NEXT]);
});

test("every mirror stands still: the step fails within two attempts", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.notEqual(outcome.code, 0);
  assert.deepEqual(phases(outcome), ["update", "update"]);
});

test("every mirror stands still: the log says to start the job again", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.match(outcome.output, /start(ed)? .*job.* again|re-?run/i);
});

test("a mirror list with one entry: a second attempt, the list untouched", async () => {
  const only = `${SLOW}\tpriority:1\n`;
  const box = sandbox(only);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.notEqual(outcome.code, 0);
  assert.deepEqual(phases(outcome), ["update", "update"]);
  assert.equal(outcome.mirrorsAfter, only);
});

test("no mirror list: a second attempt, and no mirror list appears", async () => {
  const box = sandbox(null);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.notEqual(outcome.code, 0);
  assert.deepEqual(phases(outcome), ["update", "update"]);
  assert.equal(outcome.mirrorsAfter, null);
});

// On 2026-12-08 a runner's package lists named five packages that its archive
// answered with 404. That is no slow mirror: no mirror is to be left out, and
// the log must not send the reader after another mirror.
test("the download fails at once: a second attempt with the mirror list untouched", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "fetch-fails", ["patchelf"]);
  returned(outcome);
  assert.notEqual(outcome.code, 0);
  assert.deepEqual(phases(outcome), [
    "update",
    "download",
    "update",
    "download",
  ]);
  assert.deepEqual(mirrorsSeen(outcome), [SLOW, SLOW, SLOW, SLOW]);
  assert.equal(outcome.mirrorsAfter, THREE_MIRRORS);
});

test("the download fails at once: the log blames no mirror", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "fetch-fails", ["patchelf"]);
  returned(outcome);
  assert.doesNotMatch(outcome.output, /without the mirror/);
  assert.doesNotMatch(outcome.output, /another mirror/);
  assert.match(outcome.output, /404 {2}Not Found/);
  assert.match(outcome.output, /exit code 100/);
});

test("the download fails once and then works: installed, the mirror list untouched", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "fetch-fails-once", ["patchelf"]);
  returned(outcome);
  assert.equal(outcome.code, 0);
  assert.deepEqual(phases(outcome), [
    "update",
    "download",
    "update",
    "download",
    "install",
  ]);
  assert.equal(outcome.mirrorsAfter, THREE_MIRRORS);
});

// The ARM runners have a mirror list too, with two entries, but their apt
// sources name ports.ubuntu.com and never read it. Striking an entry off it
// changes nothing there, and saying so in the log would mislead.
const UNUSED_LIST = `${NEXT}\tpriority:2\n${LAST}\tpriority:3\n`;

test("apt does not fetch through the mirror list: after the time limit the list stays untouched", async () => {
  const box = sandbox(UNUSED_LIST, false);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.notEqual(outcome.code, 0);
  assert.deepEqual(phases(outcome), ["update", "update"]);
  assert.equal(outcome.mirrorsAfter, UNUSED_LIST);
});

test("apt does not fetch through the mirror list: the log names no mirror as left out", async () => {
  const box = sandbox(UNUSED_LIST, false);
  const outcome = await run(box, "always-stall", ["patchelf"]);
  returned(outcome);
  assert.doesNotMatch(outcome.output, /without the mirror/);
  assert.match(outcome.output, /does not fetch through/);
});

test("the installation itself fails: its exit code, and no second attempt", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "install-fails", ["patchelf"]);
  returned(outcome);
  assert.equal(outcome.code, 100);
  assert.deepEqual(phases(outcome), ["update", "download", "install"]);
  assert.equal(outcome.mirrorsAfter, THREE_MIRRORS);
});

test("without a package: a usage line and exit 2, apt-get is not called", async () => {
  const box = sandbox(THREE_MIRRORS);
  const outcome = await run(box, "healthy", []);
  returned(outcome);
  assert.equal(outcome.code, 2);
  assert.match(outcome.output, /usage/i);
  assert.deepEqual(outcome.calls, []);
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
  console.error(`apt-install: ${failed} of ${tests.length} checks failed`);
  process.exit(1);
}
console.log(`apt-install: all ${tests.length} checks passed`);
