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
  env?: Record<string, string>;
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
        ...(setup.env ?? {}),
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
  /** Programs the machine that runs the test has in its own path, behind the
   * distribution's: stand-ins that note "host <name>" and fail. */
  hostTools?: string[];
  /** `<file>:<library>` that ldd reports as not found. */
  missing?: string;
  /** The exit code of the package's installation. */
  installExit?: number;
  /** The commit the installed program names. */
  namedCommit?: string;
  devicesExit?: number;
  /** What --list-devices says; the helper's devices unless told otherwise. */
  devices?: string;
  helpers?: boolean;
  /** A stand-in script that fails: the helper smokes and the app's check. */
  failingScript?: string;
  args?: string[];
  env?: Record<string, string>;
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
    `case "$1" in --version) echo "danywhere 0.9.5 (commit $FAKE_NAMED_COMMIT)" ;; --list-devices) echo "$FAKE_DEVICES"; exit "$FAKE_DEVICES_EXIT" ;; esac`,
  );
  if (setup.helpers) {
    for (const helper of ["danywhere-llm-host", "danywhere-live-host"]) {
      mkdirSync(join(root, "usr/lib/DanyWhere", helper));
      writeFileSync(
        join(root, "usr/lib/DanyWhere", helper, "libslang-compiler.so"),
        "",
      );
      program(join(root, "usr/lib/DanyWhere", helper, helper));
    }
  }

  // The distribution.
  const install =
    'case " $* " in *" install "*"/package/"*) exit "$FAKE_INSTALL_EXIT" ;; *" libasound2t64 "*) [ -z "$FAKE_NO_T64" ] || exit 100 ;; esac';
  for (const manager of setup.managers ?? ["apt-get"]) {
    program(join(bin, manager), install);
  }
  // What the machine that runs the test has itself: a runner with Ubuntu has
  // an apt-get, which is not the distribution's.
  const host = join(dir, "host");
  mkdirSync(host, { recursive: true });
  for (const tool of setup.hostTools ?? []) {
    writeFileSync(
      join(host, tool),
      `#!/bin/sh\necho "host ${tool} $*" >> "$FAKE_CALLS"\nexit 1\n`,
    );
    chmodSync(join(host, tool), 0o755);
  }
  program(
    join(bin, "ldd"),
    `echo "	libc.so.6 => /lib/libc.so.6 (0x0000)"\ncase "$1" in *"/\${FAKE_MISSING%%:*}") echo "	\${FAKE_MISSING#*:} => not found" ;; esac\nif [ -n "$FAKE_NEWER" ]; then echo "$1: /lib/libc.so.6: version 'GLIBC_2.39' not found (required by $1)"; fi`,
  );
  program(
    join(bin, "Xvfb"),
    'mkdir -p "$INSTALL_CHECK_ROOT/tmp/.X11-unix" && touch "$INSTALL_CHECK_ROOT/tmp/.X11-unix/X99" && sleep 20',
  );
  // The one real tool besides the shell's: the Python this test runs with.
  symlinkSync(PYTHON, join(bin, "python3"));

  const name = setup.packageName ?? "DanyWhere_0.9.5_amd64.deb";
  if (name.endsWith(".AppImage")) {
    // Unpacks into the folder it is called in, as an AppImage does, and
    // answers like the program otherwise; without FUSE it only starts when
    // it is told to unpack itself.
    mkdirSync(join(root, "package"), { recursive: true });
    program(
      join(root, "package", name),
      `case "$1" in
  --appimage-extract)
    [ "$FAKE_INSTALL_EXIT" = 0 ] || exit "$FAKE_INSTALL_EXIT"
    mkdir -p squashfs-root/usr/bin squashfs-root/usr/lib/DanyWhere
    cp "$0" squashfs-root/AppRun
    cp "$0" squashfs-root/usr/bin/danywhere
    : > squashfs-root/usr/lib/libgtk-layer-shell.so.0
    if [ -n "$FAKE_HELPERS" ]; then
      for helper in danywhere-llm-host danywhere-live-host; do
        mkdir -p "squashfs-root/usr/lib/DanyWhere/$helper"
        cp "$0" "squashfs-root/usr/lib/DanyWhere/$helper/$helper"
        : > "squashfs-root/usr/lib/DanyWhere/$helper/libslang-compiler.so"
      done
    fi
    ;;
  --version)
    [ "$APPIMAGE_EXTRACT_AND_RUN" = 1 ] || { echo "fuse: device not found"; exit 1; }
    echo "danywhere 0.9.5 (commit $FAKE_NAMED_COMMIT)"
    ;;
  --list-devices)
    echo "$FAKE_DEVICES"
    exit "$FAKE_DEVICES_EXIT"
    ;;
esac`,
    );
  }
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
        PATH: `${bin}:${host}:/usr/bin:/bin`,
        HOME: join(dir, "home"),
        XDG_DATA_HOME: "",
        INSTALL_CHECK_ROOT: root,
        INSTALL_CHECK_MANAGERS: (setup.managers ?? ["apt-get"]).join(" "),
        FAKE_CALLS: join(dir, "calls"),
        FAKE_MISSING: setup.missing ?? "nothing:nothing",
        FAKE_INSTALL_EXIT: String(setup.installExit ?? 0),
        FAKE_NAMED_COMMIT: setup.namedCommit ?? COMMIT,
        FAKE_DEVICES_EXIT: String(setup.devicesExit ?? 0),
        FAKE_DEVICES:
          setup.devices ??
          (setup.helpers
            ? "Speech helper compute devices:\n  cpu:0 Some Processor"
            : "No speech helper compute devices: no helper in this run"),
        FAKE_HELPERS: setup.helpers ? "1" : "",
        FAKE_NO_T64: "",
        FAKE_NEWER: "",
        APPIMAGE_EXTRACT_AND_RUN: "",
        ...(setup.env ?? {}),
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
    { packageName: "DanyWhere.tar.gz" },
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
  const run = inside({ helpers: true });
  const ldd = position(run.calls, "ldd ");
  const tools = position(run.calls, "apt-get install -y xvfb");
  assert.ok(ldd > 1, run.calls.join("\n"));
  assert.ok(tools > ldd, run.calls.join("\n"));
  // The program, and each helper with its libraries.
  for (const file of [
    "usr/bin/danywhere",
    "usr/lib/DanyWhere/danywhere-live-host/danywhere-live-host",
    "usr/lib/DanyWhere/danywhere-live-host/libslang-compiler.so",
    "usr/lib/DanyWhere/danywhere-llm-host/libslang-compiler.so",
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
  const run = inside({ missing: "danywhere:libssl.so.3" });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /usr\/bin\/danywhere .*libssl\.so\.3/);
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

test("inside: a program that doesn't find the speech helper its package brings fails", () => {
  // The app says so and ends with 0: a build without the helper is none of
  // its errors. Here the helper lies in the package.
  const devices = "No speech helper compute devices: no helper in this run";
  for (const packageName of ["DanyWhere_0.9.5_amd64.deb", APPIMAGE]) {
    const run = inside({ packageName, helpers: true, devices });
    assert.equal(run.code, 1, run.out);
    assert.match(run.out, /PROBLEM: .*speech helper.*no helper in this run/);
    const without = inside({ packageName, devices });
    assert.equal(without.code, 0, without.out);
  }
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

const APPIMAGE = "DanyWhere_0.9.5_amd64.AppImage";

test("outside: an AppImage is a package too", () => {
  const run = outside({ packageName: APPIMAGE });
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls.length, 2, run.out);
  assert.ok(
    run.calls[0].includes(` --package /package/${APPIMAGE} `),
    run.calls[0],
  );
  assert.ok(run.out.includes(`Installation check of ${APPIMAGE}:`), run.out);
});

test("outside: of a workflow's list of known findings, those of this architecture and this kind of package count", () => {
  const list = [
    "x86_64:deb:debian:12=glibc",
    "aarch64:deb:debian:13=arm",
    "x86_64:rpm:debian:13=rpm",
    "x86_64:appimage:debian:13=appimage",
    "x86_64:deb:ubuntu:22.04=libvulkan",
  ].join(" ");
  const args = ["--known-findings", list];
  const env = { INSTALL_CHECK_ARCH: "x86_64" };
  const run = outside({ failing: ["debian:12"], args, env });
  assert.equal(run.code, 0, run.out);
  assert.match(run.out, /debian:12: FAILED as known \(glibc\)/);
  assert.match(run.out, /debian:13: passed in \d+ s$/m);
  // The same list on the other architecture: its entry counts, no other.
  const arm = outside({
    failing: ["debian:12"],
    args,
    env: { INSTALL_CHECK_ARCH: "aarch64" },
  });
  assert.equal(arm.code, 1, arm.out);
  assert.match(arm.out, /debian:12: FAILED after/);
  assert.match(arm.out, /debian:13: passed.*known finding \(arm\) is gone/);
  // And for an AppImage in the same images, only an AppImage's entries.
  const appimage = outside({
    packageName: APPIMAGE,
    failing: ["debian:13"],
    args,
    env,
  });
  assert.equal(appimage.code, 0, appimage.out);
  assert.match(appimage.out, /debian:13: FAILED as known \(appimage\)/);
  assert.match(appimage.out, /debian:12: passed in \d+ s$/m);
});

test("outside: a malformed entry in the list of known findings is bad input", () => {
  for (const list of [
    "debian:12=glibc",
    "x86_64:tarball:debian:12=glibc",
    "x86_64:deb:debian:12",
  ]) {
    const run = outside({ args: ["--known-findings", list] });
    assert.equal(run.code, 2, `${list}: ${run.out}`);
    assert.match(run.out, /--known-findings wants/, list);
    assert.equal(run.calls.length, 0, list);
  }
});

test("inside: an AppImage is unpacked, not installed, gets a desktop's libraries, and the check passes", () => {
  const run = inside({ packageName: APPIMAGE });
  assert.equal(run.code, 0, run.out);
  const calls = run.calls.join("\n");
  assert.ok(run.calls.includes(`${APPIMAGE} --appimage-extract`), calls);
  assert.ok(!run.calls.some((call) => call.includes("/package/")), calls);
  // The desktop's libraries come before ldd looks.
  const libraries = run.calls.findIndex(
    (call) =>
      call.startsWith("apt-get install") &&
      call.includes(" libegl1 ") &&
      call.includes(" libvulkan1 "),
  );
  assert.ok(libraries >= 0 && libraries < position(run.calls, "ldd "), calls);
  // ldd looks at the unpacked program and its libraries.
  const unpacked = join(run.root, "tmp/install-check-appimage/squashfs-root");
  assert.ok(run.calls.includes(`ldd ${unpacked}/usr/bin/danywhere`), calls);
  assert.ok(
    run.calls.includes(`ldd ${unpacked}/usr/lib/libgtk-layer-shell.so.0`),
    calls,
  );
  // The program starts as the AppImage itself, told to unpack itself.
  assert.ok(run.calls.includes(`${APPIMAGE} --version`), calls);
  assert.ok(run.calls.includes(`${APPIMAGE} --list-devices`), calls);
  assert.match(run.out, /unpacked/);
  assert.match(run.out, /debian:13: passed/);
});

test("inside: for an AppImage the desktop's libraries come by their own names where there is no apt", () => {
  for (const manager of ["dnf", "zypper"]) {
    const run = inside({ packageName: APPIMAGE, managers: [manager] });
    assert.equal(run.code, 0, run.out);
    const libraries = run.calls.find(
      (call) =>
        call.startsWith(`${manager} `) &&
        call.includes(" libasound.so.2()(64bit) "),
    );
    assert.ok(libraries, run.calls.join("\n"));
    assert.ok(libraries.includes(" libvulkan.so.1()(64bit)"), libraries);
  }
});

test("inside: the package manager is the distribution's, whatever the machine that runs the test has", () => {
  // An AppImage asks for apt first: the machine's own apt-get must not be
  // taken for the distribution's.
  const appimage = inside({
    packageName: APPIMAGE,
    managers: ["dnf"],
    hostTools: ["apt-get"],
  });
  assert.equal(appimage.code, 0, appimage.out);
  assert.ok(
    appimage.calls.some(
      (call) =>
        call.startsWith("dnf ") && call.includes(" libasound.so.2()(64bit) "),
    ),
    appimage.calls.join("\n"),
  );
  assert.equal(position(appimage.calls, "host "), -1);
  // And a distribution without dnf and zypper has none for an rpm, whatever
  // the machine has.
  const rpm = inside({
    packageName: "DanyWhere-0.9.5-1.x86_64.rpm",
    managers: ["apt-get"],
    hostTools: ["dnf", "zypper"],
  });
  assert.equal(rpm.code, 1, rpm.out);
  assert.equal(rpm.calls.length, 0, rpm.calls.join("\n"));
  assert.match(rpm.out, /has no package manager for a rpm/);
});

test("inside: where apt has no libasound2t64, the AppImage's desktop gets libasound2", () => {
  const run = inside({ packageName: APPIMAGE, env: { FAKE_NO_T64: "1" } });
  assert.equal(run.code, 0, run.out);
  const installs = run.calls.filter(
    (call) => call.startsWith("apt-get install") && call.includes(" libegl1 "),
  );
  assert.equal(installs.length, 2, run.calls.join("\n"));
  assert.ok(installs[0].endsWith(" libasound2t64"), installs[0]);
  assert.ok(installs[1].endsWith(" libasound2"), installs[1]);
});

test("inside: an AppImage that can't be unpacked fails, and nothing is checked after it", () => {
  const run = inside({ packageName: APPIMAGE, installExit: 1 });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /PROBLEM: .*could not be unpacked/);
  assert.equal(position(run.calls, "ldd "), -1);
  assert.equal(position(run.calls, "apt-get"), -1);
});

test("inside: an AppImage that needs a newer C library fails with one problem that counts its files", () => {
  const run = inside({ packageName: APPIMAGE, env: { FAKE_NEWER: "1" } });
  assert.equal(run.code, 1, run.out);
  const problems = run.out
    .split("\n")
    .filter((line) => line.startsWith("PROBLEM: "));
  assert.equal(problems.length, 1, run.out);
  assert.match(
    problems[0],
    /^PROBLEM: 2 file\(s\) of the AppImage need a newer C library than this system's; the first: .*GLIBC_2\.39/,
  );
});

test("inside: a library the AppImage finds neither in itself nor on a desktop fails and is named", () => {
  const run = inside({
    packageName: APPIMAGE,
    missing: "libgtk-layer-shell.so.0:libfoo.so.9",
  });
  assert.equal(run.code, 1, run.out);
  assert.match(
    run.out,
    /PROBLEM: \S+\/squashfs-root\/usr\/lib\/libgtk-layer-shell\.so\.0 needs libraries that neither the AppImage nor a desktop brings: libfoo\.so\.9/,
  );
});

test("inside: an AppImage's helpers get their smoke tests, and the AppImage recognizes the recording", () => {
  const args = [
    "--speech",
    "/speech",
    "--expect",
    SPOKEN,
    "--reports",
    "/reports",
  ];
  const run = inside({ packageName: APPIMAGE, helpers: true, args });
  assert.equal(run.code, 0, run.out);
  const calls = run.calls.join("\n");
  const work = join(run.root, "tmp/install-check-appimage");
  const lib = join(work, "squashfs-root/usr/lib/DanyWhere");
  assert.ok(
    run.calls.includes(
      `llm-host-recommend-smoke.sh ${lib}/danywhere-llm-host/danywhere-llm-host debian:13`,
    ),
    calls,
  );
  assert.ok(
    run.calls.includes(
      `live-host-info-smoke.sh ${lib}/danywhere-live-host debian:13`,
    ),
    calls,
  );
  const call = run.calls.find((line) =>
    line.startsWith("app-transcribe-check.py"),
  );
  assert.ok(call, calls);
  assert.ok(call.includes(` --app ${join(work, APPIMAGE)} `), call);
  assert.ok(
    call.includes(" --label debian:13, the app out of the appimage"),
    call,
  );
  assert.ok(
    call.includes(" --report /reports/debian-13-appimage-app.json"),
    call,
  );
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
