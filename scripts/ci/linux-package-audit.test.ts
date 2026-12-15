// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/linux-package-audit.test.ts
//
// scripts/ci/linux-package-audit.sh, the audit of the Linux packages that the
// build workflow's step "Audit Linux package runtime contents" held inline
// until a build machine outside GitHub had to run the same audit on the
// packages it builds. It runs here against stand-ins for dpkg-deb and
// xvfb-run, on a made-up deb whose program prints what a real one prints,
// without a package, a display or root.
//
// What the checks hold:
// - a good deb passes and says what it weighs and which commit it names;
// - each rule the step had still fails a package: no `libvulkan1` among its
//   dependencies, a library straight in /usr/lib, a program that names
//   another commit;
// - the commit to expect comes from EXPECTED_COMMIT when it is set (a build
//   machine's checkout is a snapshot whose own HEAD is no commit of
//   DanyWhere's), else from the checkout's HEAD;
// - the values it needs are named before anything runs;
// - its last line is the verdict, passed with the packages or FAILED, since
//   it is the release's gate for the packages built outside GitHub;
// - a check never reports something missing that is there because the
//   command before grep had more to write than grep read (pipefail and
//   SIGPIPE, shellcheck SC2337): a Depends value longer than a pipe holds;
// - no package brings a library of transcribe.cpp or ggml: DanyWhere has
//   neither any more, so one that is there came out of an old build folder;
// - the workflow's step calls the script and hands it every value it needs.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { YAML } from "bun";

const ROOT = resolve(import.meta.dir, "..", "..");
const SCRIPT = resolve(import.meta.dir, "linux-package-audit.sh");
const WORKFLOW = resolve(ROOT, ".github", "workflows", "build.yml");
const STEP = "Audit Linux package runtime contents";

const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const OTHER = "fedcba9876543210fedcba9876543210fedcba98";
const GOOD_DEPENDS =
  "libwebkit2gtk-4.1-0, libgtk-3-0, libssl3t64 | libssl3, libvulkan1";

let failures = 0;
function check(name: string, body: () => void) {
  try {
    body();
    console.log(`ok     ${name}`);
  } catch (error) {
    failures++;
    console.log(`FAILED ${name}`);
    console.log(`       ${String(error).replaceAll("\n", "\n       ")}`);
  }
}

type Deb = {
  depends?: string;
  /** Paths the package holds, without the leading "./". */
  files?: string[];
  /** The commit the packaged program names in its --version. */
  names?: string;
};

type AppImage = {
  /** Libraries it holds in usr/lib, besides its program. */
  libraries?: string[];
  /** The version its desktop entry names. */
  version?: string;
};

type Run = { code: number | null; output: string; stdout: string };

function lastLine(output: string): string {
  const lines = output.trimEnd().split("\n");
  return lines[lines.length - 1] ?? "";
}

/** A run's errors and verdict, each line cut short: a failure message that
 * holds a Depends value of a megabyte stays readable. */
function brief(run: Run): string {
  const lines = run.output
    .split("\n")
    .filter((line) => line.startsWith("ERROR") || line.startsWith("RESULT"))
    .map((line) => (line.length > 200 ? `${line.slice(0, 200)}…` : line));
  return [`exit ${run.code}`, ...lines].join("\n");
}

/** A made-up AppImage: a script that, called with --appimage-extract, writes
 * squashfs-root with the program, the desktop entry and the libraries. */
function appImageStandIn(image: AppImage): string {
  return `#!/usr/bin/env bash
set -euo pipefail
case "$*" in --appimage-extract) ;; *) exit 1 ;; esac
lib=squashfs-root/usr/lib
mkdir -p squashfs-root/usr/bin "$lib"
printf '[Desktop Entry]\\nName=DanyWhere\\nX-AppImage-Version=${image.version ?? "0.9.8"}\\n' > squashfs-root/DanyWhere.desktop
printf '#!/usr/bin/env bash\\nif [ "$1" = --version ]; then echo "DanyWhere 0.9.8 (commit ${COMMIT})"; else echo "devices: cpu"; fi\\n' > squashfs-root/usr/bin/danywhere
chmod +x squashfs-root/usr/bin/danywhere
for name in ${(image.libraries ?? ["libgtk-layer-shell.so.0"]).join(" ")}; do : > "$lib/$name"; done
`;
}

/** Writes stand-ins for dpkg-deb and xvfb-run, a made-up deb (and AppImage)
 * in a bundle folder, and runs the script with `env` over a plain
 * environment. */
function audit(
  deb: Deb | null,
  env: Record<string, string | undefined>,
  appimage?: AppImage,
): Run {
  const dir = mkdtempSync(join(tmpdir(), "linux-package-audit-"));
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    // dpkg-deb: -f <deb> <field>, -c <deb>, -x <deb> <folder>. The made-up
    // deb is a text file: "depends <…>", "names <commit>", "file <path>".
    writeFileSync(
      join(bin, "dpkg-deb"),
      `#!/usr/bin/env bash
set -euo pipefail
case "$1" in
  -f)
    case "$3" in
      Depends) sed -n 's/^depends //p' "$2" ;;
      Package) echo danywhere ;;
      *) exit 1 ;;
    esac
    ;;
  -c)
    sed -n 's/^file //p' "$2" | while IFS= read -r path; do
      echo "-rw-r--r-- root/root 1 2026-12-13 00:00 ./$path"
    done
    ;;
  -x)
    names=$(sed -n 's/^names //p' "$2")
    sed -n 's/^file //p' "$2" | while IFS= read -r path; do
      mkdir -p "$3/$(dirname "$path")"
      : > "$3/$path"
    done
    mkdir -p "$3/usr/bin"
    printf '#!/usr/bin/env bash\\nif [ "$1" = --version ]; then echo "DanyWhere 0.9.8 (commit %s)"; else echo "devices: cpu"; fi\\n' "$names" > "$3/usr/bin/danywhere"
    chmod +x "$3/usr/bin/danywhere"
    ;;
  *) exit 1 ;;
esac
`,
    );
    // xvfb-run -a <program> <arguments…>: runs the program without a display.
    writeFileSync(
      join(bin, "xvfb-run"),
      `#!/usr/bin/env bash
[ "$1" = -a ] && shift
exec "$@"
`,
    );
    chmodSync(join(bin, "dpkg-deb"), 0o755);
    chmodSync(join(bin, "xvfb-run"), 0o755);

    const bundle = join(dir, "bundle");
    if (deb) {
      mkdirSync(join(bundle, "deb"), { recursive: true });
      const files = deb.files ?? [
        "usr/bin/danywhere",
        "usr/lib/DanyWhere/resources/licenses/THIRD-PARTY-NOTICES.txt",
      ];
      // A Depends value of several lines gives one "depends" line each.
      const depends = (deb.depends ?? GOOD_DEPENDS).split("\n");
      writeFileSync(
        join(bundle, "deb", "DanyWhere_0.9.8_arm64.deb"),
        [
          ...depends.map((line) => `depends ${line}`),
          `names ${deb.names ?? COMMIT}`,
          ...files.map((file) => `file ${file}`),
          "",
        ].join("\n"),
      );
    }
    if (appimage) {
      mkdirSync(join(bundle, "appimage"), { recursive: true });
      const image = join(bundle, "appimage", "DanyWhere_0.9.8.AppImage");
      writeFileSync(image, appImageStandIn(appimage));
      chmodSync(image, 0o755);
    }

    const base: Record<string, string> = {
      PATH: `${bin}:${process.env.PATH ?? "/usr/bin:/bin"}`,
      HOME: dir,
      TMPDIR: dir,
    };
    const merged: Record<string, string> = { ...base };
    const values: Record<string, string | undefined> = {
      BIN: "danywhere",
      LIBDIR: "DanyWhere",
      APP_VERSION: "0.9.8",
      BUNDLE_DIR: bundle,
      EXPECTED_COMMIT: COMMIT,
      LLM_HOST: "false",
      LIVE_HOST: "false",
      SERVER: "false",
      ...env,
    };
    for (const [key, value] of Object.entries(values)) {
      if (value !== undefined) merged[key] = value;
    }
    const result = spawnSync("bash", [SCRIPT], {
      cwd: ROOT,
      env: merged,
      encoding: "utf8",
      timeout: 30_000,
    });
    return {
      code: result.status,
      stdout: result.stdout ?? "",
      output: `${result.stdout ?? ""}${result.stderr ?? ""}${result.error ? String(result.error) : ""}`,
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

check("a good deb passes, with its size and the commit it names", () => {
  const run = audit({}, {});
  assert.equal(run.code, 0, run.output);
  assert.match(
    run.output,
    /package size: DanyWhere_0\.9\.8_arm64\.deb \d+ bytes/,
  );
  assert.match(run.output, new RegExp(`deb --version names commit ${COMMIT}`));
});

// The audit is the release's gate for packages built outside GitHub (the
// user's 332 a): its last line says the verdict and what was audited.
check("the last line says the packages passed, and which", () => {
  const run = audit({}, {});
  assert.equal(run.code, 0, run.output);
  assert.equal(
    lastLine(run.stdout),
    "RESULT linux-package-audit: passed, 1 package (deb DanyWhere_0.9.8_arm64.deb)",
  );
});

check("the last line says FAILED when a package fails", () => {
  const run = audit({ names: OTHER }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(
    lastLine(run.stdout),
    /^RESULT linux-package-audit: FAILED \(exit 1\), passed before: none$/,
  );
});

check("the last line says FAILED when a value is missing", () => {
  const run = audit({}, { BIN: undefined });
  assert.equal(run.code, 2, run.output);
  assert.match(lastLine(run.stdout), /^RESULT linux-package-audit: FAILED/);
});

check("a deb without libvulkan1 among its dependencies fails", () => {
  const run = audit({ depends: "libgtk-3-0, libssl3t64 | libssl3" }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /must declare 'libvulkan1'/);
});

check("a deb without 'libssl3t64 | libssl3' fails", () => {
  const run = audit({ depends: "libgtk-3-0, libvulkan1" }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /libssl3t64 \| libssl3/);
});

check("a library straight in /usr/lib fails (issue #1639)", () => {
  const run = audit(
    {
      files: ["usr/bin/danywhere", "usr/lib/libsomething.so"],
    },
    {},
  );
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /libraries installed directly into \/usr\/lib/);
});

check("a program that names another commit fails", () => {
  const run = audit({ names: OTHER }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, new RegExp(`does not name commit ${COMMIT}`));
});

check(
  "EXPECTED_COMMIT is the commit to expect, not the checkout's HEAD",
  () => {
    // The checkout here is DanyWhere's, whose HEAD is neither of the two.
    const run = audit({ names: OTHER }, { EXPECTED_COMMIT: OTHER });
    assert.equal(run.code, 0, run.output);
    assert.match(run.output, new RegExp(`names commit ${OTHER}`));
  },
);

check("without EXPECTED_COMMIT the checkout's HEAD is expected", () => {
  const head = spawnSync("git", ["rev-parse", "HEAD"], {
    cwd: ROOT,
    encoding: "utf8",
  }).stdout.trim();
  assert.match(head, /^[0-9a-f]{40}$/);
  const run = audit({ names: head }, { EXPECTED_COMMIT: undefined });
  assert.equal(run.code, 0, run.output);
  assert.match(run.output, new RegExp(`names commit ${head}`));
});

for (const name of ["BIN", "LIBDIR", "APP_VERSION"]) {
  check(`without ${name} it names it and runs nothing`, () => {
    const run = audit({}, { [name]: undefined });
    assert.equal(run.code, 2, run.output);
    assert.match(run.output, new RegExp(name));
    assert.doesNotMatch(run.output, /Auditing/);
  });
}

check("without BUNDLE_DIR or PROFILE it names them and runs nothing", () => {
  const run = audit({}, { BUNDLE_DIR: undefined, PROFILE: undefined });
  assert.equal(run.code, 2, run.output);
  assert.match(run.output, /BUNDLE_DIR or PROFILE/);
});

check("no package at all fails: there is nothing to audit", () => {
  const run = audit(null, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /no deb, rpm or AppImage/);
});

// What DanyWhere had for transcribe.cpp until it computed speech in its own
// helper alone. A build folder that is used again still holds it.
for (const leftover of [
  "libtranscribe.so.0",
  "libggml-base.so",
  "libggml-cpu-armv8.so",
]) {
  check(`a deb that still brings ${leftover} fails`, () => {
    const run = audit(
      { files: ["usr/bin/danywhere", `usr/lib/DanyWhere/${leftover}`] },
      {},
    );
    assert.equal(run.code, 1, run.output);
    assert.match(run.output, /deb still brings transcribe\.cpp's libraries/);
    assert.match(run.output, new RegExp(leftover.replaceAll(".", "\\.")));
  });

  check(`an AppImage that still brings ${leftover} fails`, () => {
    const run = audit(
      null,
      {},
      { libraries: ["libgtk-layer-shell.so.0", leftover] },
    );
    assert.equal(run.code, 1, run.output);
    assert.match(
      run.output,
      /AppImage still brings transcribe\.cpp's libraries/,
    );
    assert.match(run.output, new RegExp(leftover.replaceAll(".", "\\.")));
  });
}

check("an AppImage passes, with its size and the commit it names", () => {
  const run = audit(null, {}, {});
  assert.equal(run.code, 0, run.output);
  assert.match(
    run.output,
    /package size: DanyWhere_0\.9\.8\.AppImage \d+ bytes/,
  );
  assert.match(
    run.output,
    new RegExp(`AppImage --version names commit ${COMMIT}`),
  );
  assert.equal(
    lastLine(run.stdout),
    "RESULT linux-package-audit: passed, 1 package (AppImage DanyWhere_0.9.8.AppImage)",
  );
});

check("an AppImage whose desktop entry names another version fails", () => {
  const run = audit(null, {}, { version: "0.9.7" });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /AppImage version metadata is missing or incorrect/);
});

check("an AppImage that brings the system's Vulkan loader fails", () => {
  const run = audit(null, {}, { libraries: ["libvulkan.so.1"] });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /bundles host graphics loader: .*libvulkan\.so\.1/);
});

// `printf … | grep -Eq` fails under pipefail when grep has its line and quits
// while printf still writes (SIGPIPE, shellcheck SC2337): a Depends value
// whose first line matches and that is longer than a pipe holds.
check("a deb whose Depends outlasts grep's match passes", () => {
  const filler = Array.from({ length: 60_000 }, (_, i) => `libfiller${i}`);
  const run = audit({ depends: [GOOD_DEPENDS, ...filler].join("\n") }, {});
  assert.equal(run.code, 0, brief(run));
});

check(`the workflow's step "${STEP}" runs the script`, () => {
  const workflow = YAML.parse(readFileSync(WORKFLOW, "utf8")) as {
    jobs: Record<
      string,
      { steps: { name?: string; run?: string; env?: Record<string, string> }[] }
    >;
  };
  const step = workflow.jobs.build.steps.find((one) => one.name === STEP);
  assert.ok(step, `no step "${STEP}" in build.yml`);
  assert.equal(step.run?.trim(), "bash scripts/ci/linux-package-audit.sh");
  // Every value the script requires is in the step's environment.
  for (const name of [
    "BIN",
    "LIBDIR",
    "APP_VERSION",
    "PROFILE",
    "LLM_HOST",
    "LIVE_HOST",
    "SERVER",
  ]) {
    assert.ok(
      step.env && name in step.env,
      `the step hands the script no ${name}`,
    );
  }
});

if (failures > 0) {
  console.log(`${failures} check(s) failed`);
  process.exit(1);
}
console.log("all checks passed");
