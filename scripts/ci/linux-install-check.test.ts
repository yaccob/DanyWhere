// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/linux-install-check.test.ts
//
// scripts/ci/linux-install-check.sh against a stand-in for the container
// program, and scripts/ci/linux-install-check-inside.sh against stand-ins
// for a distribution: its package manager, ldd, Xvfb and the installed
// program. No container starts and nothing is installed.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const HERE = import.meta.dir;
const PYTHON = Bun.which("python3") ?? "/usr/bin/python3";
const OUTSIDE = resolve(HERE, "linux-install-check.sh");
const INSIDE = resolve(HERE, "linux-install-check-inside.sh");
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const SPOKEN = "Ask not what your country can do for you.";

const scratch = mkdtempSync(join(tmpdir(), "linux-install-check-"));
let runs = 0;

/** A program that writes its name and arguments to FAKE_CALLS, one line a
 * call, and then does what `body` says. */
function program(path: string, body = "") {
  writeFileSync(
    path,
    `#!/usr/bin/env bash\nprintf '%s' "$(basename "$0")" >> "$FAKE_CALLS"\nprintf ' %s' "$@" >> "$FAKE_CALLS"\nprintf '\\n' >> "$FAKE_CALLS"\n${body}\n`,
  );
  chmodSync(path, 0o755);
}

type Result = { code: number | null; out: string; calls: string[] };

function finish(dir: string, done: ReturnType<typeof spawnSync>): Result {
  const callsFile = join(dir, "calls");
  return {
    code: done.status,
    out: `${done.stdout}\n${done.stderr}`,
    calls: existsSync(callsFile)
      ? readFileSync(callsFile, "utf8").split("\n").filter(Boolean)
      : [],
  };
}

// ---------------------------------------------------------------------------
// outside: one container per image

type Outside = {
  images?: string[];
  failing?: string[];
  args?: string[];
  packageName?: string | null;
};

function outside(setup: Outside = {}): Result & { dir: string } {
  const dir = join(scratch, `outside-${++runs}`);
  mkdirSync(join(dir, "bundle"), { recursive: true });
  const name =
    setup.packageName === undefined
      ? "DanyWhere_0.9.5_amd64.deb"
      : setup.packageName;
  if (name) writeFileSync(join(dir, "bundle", name), "a package");
  // Fails for the images named in FAKE_FAILING.
  program(
    join(dir, "fake-docker"),
    'for word in "$@"; do case " $FAKE_FAILING " in *" $word "*) exit 1 ;; esac; done',
  );
  const done = spawnSync(
    "bash",
    [
      OUTSIDE,
      "--package",
      join(dir, "bundle", name ?? "missing.deb"),
      "--commit",
      COMMIT,
      "--identifier",
      "com.example.app",
      ...(setup.args ?? []),
      ...(setup.images ?? ["debian:12", "debian:13"]),
    ],
    {
      encoding: "utf8",
      env: {
        ...process.env,
        CONTAINER_RUNTIME: join(dir, "fake-docker"),
        FAKE_CALLS: join(dir, "calls"),
        FAKE_FAILING: (setup.failing ?? []).join(" "),
      },
    },
  );
  return { ...finish(dir, done), dir };
}

// ---------------------------------------------------------------------------
// inside: what happens in one container

type Inside = {
  packageName?: string;
  /** The package managers this "distribution" has. */
  managers?: string[];
  /** `<file>:<library>` that ldd reports as not found. */
  missing?: string;
  /** The exit code of the package's installation. */
  installExit?: number;
  /** The commit the installed program names. */
  namedCommit?: string;
  devicesExit?: number;
  helpers?: boolean;
  /** A stand-in script that fails: the helper smokes and the app's check. */
  failingScript?: string;
  args?: string[];
};

function inside(setup: Inside = {}): Result & { root: string } {
  const dir = join(scratch, `inside-${++runs}`);
  const root = join(dir, "root");
  const bin = join(dir, "bin");
  const ci = join(dir, "ci");
  for (const made of [
    join(root, "usr/bin"),
    join(root, "usr/lib/DanyWhere"),
    bin,
    ci,
  ]) {
    mkdirSync(made, { recursive: true });
  }
  copyFileSync(INSIDE, join(ci, "linux-install-check-inside.sh"));
  const fails = (name: string) =>
    setup.failingScript === name ? "exit 1" : "";
  program(
    join(ci, "live-host-info-smoke.sh"),
    fails("live-host-info-smoke.sh"),
  );
  program(
    join(ci, "llm-host-recommend-smoke.sh"),
    fails("llm-host-recommend-smoke.sh"),
  );
  writeFileSync(
    join(ci, "app-transcribe-check.py"),
    `import os, sys\nopen(os.environ["FAKE_CALLS"], "a").write("app-transcribe-check.py " + " ".join(sys.argv[1:]) + "\\n")\nsys.exit(${setup.failingScript === "app-transcribe-check.py" ? 1 : 0})\n`,
  );

  // The installed program and what its package brings.
  program(
    join(root, "usr/bin/danywhere"),
    `case "$1" in --version) echo "danywhere 0.9.5 (commit $FAKE_NAMED_COMMIT)" ;; --list-devices) echo "transcribe-cpp compute devices:"; exit "$FAKE_DEVICES_EXIT" ;; esac`,
  );
  writeFileSync(join(root, "usr/lib/DanyWhere/libtranscribe.so.1"), "");
  writeFileSync(join(root, "usr/lib/DanyWhere/libggml-vulkan.so"), "");
  if (setup.helpers) {
    for (const helper of ["danywhere-llm-host", "danywhere-live-host"]) {
      mkdirSync(join(root, "usr/lib/DanyWhere", helper));
      program(join(root, "usr/lib/DanyWhere", helper, helper));
    }
  }

  // The distribution.
  const install =
    'case " $* " in *" install "*"/package/"*) exit "$FAKE_INSTALL_EXIT" ;; esac';
  for (const manager of setup.managers ?? ["apt-get"]) {
    program(join(bin, manager), install);
  }
  program(
    join(bin, "ldd"),
    `echo "	libc.so.6 => /lib/libc.so.6 (0x0000)"\ncase "$1" in *"/\${FAKE_MISSING%%:*}") echo "	\${FAKE_MISSING#*:} => not found" ;; esac`,
  );
  program(
    join(bin, "Xvfb"),
    'mkdir -p "$INSTALL_CHECK_ROOT/tmp/.X11-unix" && touch "$INSTALL_CHECK_ROOT/tmp/.X11-unix/X99" && sleep 20',
  );
  // The one real tool besides the shell's: the Python this test runs with.
  symlinkSync(PYTHON, join(bin, "python3"));

  const name = setup.packageName ?? "DanyWhere_0.9.5_amd64.deb";
  const done = spawnSync(
    "bash",
    [
      join(ci, "linux-install-check-inside.sh"),
      "--package",
      `/package/${name}`,
      "--commit",
      COMMIT,
      "--identifier",
      "com.example.app",
      "--image",
      "debian:13",
      ...(setup.args ?? []),
    ],
    {
      encoding: "utf8",
      env: {
        ...process.env,
        PATH: `${bin}:/usr/bin:/bin`,
        HOME: join(dir, "home"),
        XDG_DATA_HOME: "",
        INSTALL_CHECK_ROOT: root,
        FAKE_CALLS: join(dir, "calls"),
        FAKE_MISSING: setup.missing ?? "nothing:nothing",
        FAKE_INSTALL_EXIT: String(setup.installExit ?? 0),
        FAKE_NAMED_COMMIT: setup.namedCommit ?? COMMIT,
        FAKE_DEVICES_EXIT: String(setup.devicesExit ?? 0),
      },
    },
  );
  return { ...finish(dir, done), root };
}

const position = (calls: string[], start: string) =>
  calls.findIndex((call) => call.startsWith(start));

const tests: [string, () => void][] = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("outside: one container per image, each with the package, the checkout and the inside script", () => {
  const run = outside();
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls.length, 2, run.out);
  const [first, second] = run.calls;
  assert.match(first, /^fake-docker run --rm /);
  assert.ok(
    first.includes(` -v ${join(run.dir, "bundle")}:/package:ro `),
    first,
  );
  assert.ok(first.includes(` -v ${resolve(HERE, "../..")}:/repo:ro `), first);
  assert.ok(
    first.includes(
      ` debian:12 bash /repo/scripts/ci/linux-install-check-inside.sh --package /package/DanyWhere_0.9.5_amd64.deb --commit ${COMMIT} --identifier com.example.app --binary danywhere --lib-dir DanyWhere --image debian:12`,
    ),
    first,
  );
  assert.ok(second.includes(" debian:13 bash "), second);
  assert.ok(!first.includes("/speech"), first);
  assert.match(run.out, /debian:12: passed/);
  assert.match(run.out, /debian:13: passed/);
});

test("outside: a failing image doesn't keep the next from running, and the check fails", () => {
  const run = outside({ failing: ["debian:12"] });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.calls.length, 2);
  assert.match(run.out, /debian:12: FAILED/);
  assert.match(run.out, /debian:13: passed/);
});

test("outside: with a speech folder, the container gets it and a folder for the reports", () => {
  const run = outside({
    args: ["--speech", "/tmp", "--expect", SPOKEN, "--reports", scratch],
  });
  assert.equal(run.code, 0, run.out);
  const [first] = run.calls;
  assert.ok(first.includes(" -v /tmp:/speech:ro "), first);
  assert.ok(first.includes(` -v ${scratch}:/reports `), first);
  assert.ok(
    first.endsWith(` --speech /speech --expect ${SPOKEN} --reports /reports`),
    first,
  );
});

test("outside: an image that fails as its known finding says leaves the check green", () => {
  const run = outside({
    failing: ["debian:12"],
    args: ["--known", "debian:12=glibc"],
  });
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls.length, 2);
  assert.match(run.out, /debian:12: FAILED as known \(glibc\)/);
  assert.match(run.out, /debian:13: passed/);
});

test("outside: a known finding excuses its own image only", () => {
  const run = outside({
    failing: ["debian:12", "debian:13"],
    args: ["--known", "debian:12=glibc"],
  });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /debian:12: FAILED as known \(glibc\)/);
  assert.match(run.out, /debian:13: FAILED after/);
});

test("outside: a known finding that is gone fails the check, so that the list is kept", () => {
  const run = outside({ args: ["--known", "debian:12=glibc"] });
  assert.equal(run.code, 1, run.out);
  assert.match(
    run.out,
    /debian:12: passed.*known finding \(glibc\) is gone: take it off the list/,
  );
  assert.match(run.out, /debian:13: passed in/);
});

test("outside: several known findings; one for an image that is not checked is bad input", () => {
  const both = outside({
    failing: ["debian:12", "debian:13"],
    args: ["--known", "debian:12=glibc", "--known", "debian:13=libssl"],
  });
  assert.equal(both.code, 0, both.out);
  assert.match(both.out, /debian:12: FAILED as known \(glibc\)/);
  assert.match(both.out, /debian:13: FAILED as known \(libssl\)/);
  for (const known of ["fedora:45=libssl", "debian:12", "=glibc"]) {
    const run = outside({ args: ["--known", known] });
    assert.equal(run.code, 2, `--known ${known}: ${run.out}`);
    assert.equal(run.calls.length, 0);
  }
});

test("outside: bad input ends with 2 and starts no container", () => {
  for (const setup of [
    { images: [] },
    { packageName: null },
    { packageName: "DanyWhere.AppImage" },
  ]) {
    const run = outside(setup);
    assert.equal(run.code, 2, run.out);
    assert.equal(run.calls.length, 0);
  }
});

test("inside: a deb is installed with apt, and the check passes", () => {
  const run = inside();
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls[0], "apt-get update");
  assert.equal(
    run.calls[1],
    "apt-get install -y /package/DanyWhere_0.9.5_amd64.deb",
  );
  assert.match(run.out, /debian:13: passed/);
});

test("inside: the libraries are looked at before anything else is installed", () => {
  const run = inside();
  const ldd = position(run.calls, "ldd ");
  const tools = position(run.calls, "apt-get install -y xvfb");
  assert.ok(ldd > 1, run.calls.join("\n"));
  assert.ok(tools > ldd, run.calls.join("\n"));
  // The program and each library of its own folder.
  for (const file of [
    "usr/bin/danywhere",
    "usr/lib/DanyWhere/libtranscribe.so.1",
    "usr/lib/DanyWhere/libggml-vulkan.so",
  ]) {
    assert.ok(run.calls.includes(`ldd ${join(run.root, file)}`), file);
  }
  assert.ok(position(run.calls, "Xvfb :99") > tools);
});

test("inside: an rpm is installed with dnf where there is one", () => {
  const run = inside({
    packageName: "DanyWhere-0.9.5-1.x86_64.rpm",
    managers: ["dnf", "zypper"],
  });
  assert.equal(run.code, 0, run.out);
  assert.equal(
    run.calls[0],
    "dnf install -y /package/DanyWhere-0.9.5-1.x86_64.rpm",
  );
  assert.ok(position(run.calls, "dnf install -y xorg-x11-server-Xvfb") > 0);
  assert.equal(position(run.calls, "zypper"), -1);
});

test("inside: the check brings what the helpers' smoke tests use and a bare image lacks", () => {
  // openSUSE Tumbleweed's image has no awk, which live-host-info-smoke.sh
  // reads the pinned commit with.
  assert.ok(
    inside().calls.includes(
      "apt-get install -y xvfb python3 gawk diffutils findutils",
    ),
    "apt",
  );
  const rpm = inside({
    packageName: "DanyWhere-0.9.5-1.x86_64.rpm",
    managers: ["zypper"],
  });
  assert.ok(
    rpm.calls.includes(
      "zypper --non-interactive install xorg-x11-server-Xvfb python3 gawk diffutils findutils",
    ),
    rpm.calls.join("\n"),
  );
});

test("inside: an rpm is installed with zypper where there is no dnf", () => {
  const run = inside({
    packageName: "DanyWhere-0.9.5-1.x86_64.rpm",
    managers: ["zypper"],
  });
  assert.equal(run.code, 0, run.out);
  assert.equal(
    run.calls[0],
    "zypper --non-interactive install --allow-unsigned-rpm /package/DanyWhere-0.9.5-1.x86_64.rpm",
  );
});

test("inside: an rpm without a package manager for it fails", () => {
  const run = inside({
    packageName: "DanyWhere-0.9.5-1.x86_64.rpm",
    managers: ["apt-get"],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.calls.length, 0);
  assert.match(run.out, /debian:13: FAILED/);
});

test("inside: a package that can't be installed fails, and nothing is checked after it", () => {
  const run = inside({ installExit: 100 });
  assert.equal(run.code, 1, run.out);
  assert.equal(position(run.calls, "ldd "), -1);
  assert.equal(position(run.calls, "Xvfb"), -1);
  assert.match(run.out, /could not be installed/);
});

test("inside: a library that is not found fails and is named with its file", () => {
  const run = inside({ missing: "libggml-vulkan.so:libvulkan.so.1" });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /libggml-vulkan\.so.*libvulkan\.so\.1/);
  // The rest is still checked.
  assert.ok(position(run.calls, "Xvfb :99") > 0);
});

test("inside: a program that names another commit fails", () => {
  const run = inside({ namedCommit: "f".repeat(40) });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /does not name commit 0123456789abcdef/);
});

test("inside: a program that can't list its devices fails", () => {
  const run = inside({ devicesExit: 1 });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /--list-devices/);
});

test("inside: each helper the package brings gets its smoke test", () => {
  const run = inside({ helpers: true });
  assert.equal(run.code, 0, run.out);
  const lib = join(run.root, "usr/lib/DanyWhere");
  assert.ok(
    run.calls.includes(
      `llm-host-recommend-smoke.sh ${lib}/danywhere-llm-host/danywhere-llm-host debian:13`,
    ),
    run.calls.join("\n"),
  );
  assert.ok(
    run.calls.includes(
      `live-host-info-smoke.sh ${lib}/danywhere-live-host debian:13`,
    ),
    run.calls.join("\n"),
  );
  assert.ok(
    run.calls.includes(`ldd ${lib}/danywhere-live-host/danywhere-live-host`),
  );
  const failing = inside({
    helpers: true,
    failingScript: "live-host-info-smoke.sh",
  });
  assert.equal(failing.code, 1, failing.out);
});

test("inside: without helpers in the package, no helper is asked for", () => {
  const run = inside();
  assert.equal(position(run.calls, "live-host-info-smoke.sh"), -1);
  assert.equal(position(run.calls, "llm-host-recommend-smoke.sh"), -1);
});

test("inside: with a speech folder, the installed app recognizes the recording", () => {
  const args = [
    "--speech",
    "/speech",
    "--expect",
    SPOKEN,
    "--reports",
    "/reports",
  ];
  const run = inside({ args });
  assert.equal(run.code, 0, run.out);
  const call = run.calls.find((line) =>
    line.startsWith("app-transcribe-check.py"),
  );
  assert.ok(call, run.calls.join("\n"));
  assert.ok(
    call.includes(` --app ${join(run.root, "usr/bin/danywhere")} `),
    call,
  );
  assert.ok(call.includes(" --wav /speech/jfk.wav "), call);
  assert.ok(
    call.includes(
      " --model-file /speech/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf ",
    ),
    call,
  );
  assert.match(
    call,
    / --models-dir \S+\/home\/\.local\/share\/com\.example\.app\/models /,
  );
  assert.ok(call.includes(` --expect ${SPOKEN} `), call);
  assert.ok(call.includes(" --report /reports/debian-13-deb-app.json"), call);
  assert.equal(
    inside({ args, failingScript: "app-transcribe-check.py" }).code,
    1,
  );
  assert.equal(position(inside().calls, "app-transcribe-check.py"), -1);
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 12).join("\n")}\n`,
    );
  }
}
rmSync(scratch, { recursive: true, force: true });
if (failed > 0) {
  console.error(
    `linux-install-check: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`linux-install-check: all ${tests.length} checks passed`);
