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
// - every package carries the lists of common words as the source tree has
//   them, in resources/common-words of its resource folder;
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
/** The lists of common words, which every package carries as they are. */
const WORDS = resolve(ROOT, "src-tauri", "resources", "common-words");

const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const OTHER = "fedcba9876543210fedcba9876543210fedcba98";
const GOOD_DEPENDS = "libwebkit2gtk-4.1-0, libgtk-3-0, libvulkan1";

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
  /** The libraries the packaged program needs (readelf's NEEDED). */
  needs?: string[];
  /** ELF files under usr/lib/DanyWhere, each with the libraries it needs. */
  elves?: Record<string, string[]>;
  /** The lists of common words in usr/lib/DanyWhere/resources/common-words:
   * as the source tree has them (the default), none, or one changed. */
  words?: "none" | "changed";
};

/** A made-up rpm: the same as a deb, with what it requires instead of what it
 * depends on. */
type Rpm = Omit<Deb, "depends"> & { requires?: string[] };

type AppImage = {
  /** Libraries it holds in usr/lib, besides its program. */
  libraries?: string[];
  /** The version its desktop entry names. */
  version?: string;
  /** The libraries its program needs (readelf's NEEDED). */
  needs?: string[];
  /** ELF files under usr/lib/DanyWhere, each with the libraries it needs. */
  elves?: Record<string, string[]>;
  /** The lists of common words, as for a deb. */
  words?: "none" | "changed";
};

/** Shell lines that put the lists of common words into `$dir`, as `words`
 * says. */
function wordsInto(dir: string, words: "none" | "changed" | undefined): string {
  if (words === "none") return "";
  return [
    `mkdir -p "${dir}"`,
    `cp "${WORDS}"/* "${dir}/"`,
    ...(words === "changed" ? [`echo Zorblatt >> "${dir}/de.txt"`] : []),
  ].join("\n");
}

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

/** Lines a made-up program or library holds for the stand-in readelf: one
 * "# NEEDED <library>" each, in printf's notation. */
function needed(libraries: string[] | undefined): string {
  return (libraries ?? []).map((name) => `# NEEDED ${name}\\n`).join("");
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
printf '#!/usr/bin/env bash\\n${needed(image.needs)}if [ "$1" = --version ]; then echo "DanyWhere 0.9.8 (commit ${COMMIT})"; else echo "devices: cpu"; fi\\n' > squashfs-root/usr/bin/danywhere
chmod +x squashfs-root/usr/bin/danywhere
for name in ${(image.libraries ?? ["libgtk-layer-shell.so.0"]).join(" ")}; do : > "$lib/$name"; done
mkdir -p "$lib/DanyWhere"
${wordsInto("$lib/DanyWhere/resources/common-words", image.words)}
${Object.entries(image.elves ?? {})
  .map(
    ([name, needs]) =>
      `printf '\\177ELF\\n${needed(needs)}' > "$lib/DanyWhere/${name}"`,
  )
  .join("\n")}
`;
}

/** Writes stand-ins for dpkg-deb and xvfb-run, a made-up deb (and AppImage)
 * in a bundle folder, and runs the script with `env` over a plain
 * environment. */
/** A made-up deb or rpm as a text file: "depends <…>" or "requires <…>",
 * "names <commit>", "needs <library>" for its program, "elf <name>
 * <library,…>" for an ELF file under usr/lib/DanyWhere, "file <path>". */
function packageText(pkg: Rpm & { depends?: string }): string {
  const files = pkg.files ?? [
    "usr/bin/danywhere",
    "usr/lib/DanyWhere/resources/licenses/THIRD-PARTY-NOTICES.txt",
  ];
  return [
    // A Depends value of several lines gives one "depends" line each.
    ...(pkg.depends === undefined ? [] : pkg.depends.split("\n")).map(
      (line) => `depends ${line}`,
    ),
    ...(pkg.requires ?? []).map((line) => `requires ${line}`),
    `names ${pkg.names ?? COMMIT}`,
    ...(pkg.needs ?? []).map((name) => `needs ${name}`),
    ...Object.entries(pkg.elves ?? {}).map(
      ([name, needs]) => `elf ${name} ${needs.join(",")}`,
    ),
    ...files.map((file) => `file ${file}`),
    ...(pkg.words === "none" ? [] : [`words ${pkg.words ?? "same"}`]),
    "",
  ].join("\n");
}

/** Writes stand-ins for dpkg-deb, rpm, rpm2cpio, readelf and xvfb-run, a
 * made-up deb, rpm and AppImage in a bundle folder (each where it is given),
 * and runs the script with `env` over a plain environment. */
function audit(
  deb: Deb | null,
  env: Record<string, string | undefined>,
  appimage?: AppImage,
  rpm?: Rpm,
): Run {
  const dir = mkdtempSync(join(tmpdir(), "linux-package-audit-"));
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    const standIns: Record<string, string> = {
      // unpack <package> <folder>: what dpkg-deb -x and rpm2cpio share.
      unpack: `#!/usr/bin/env bash
set -euo pipefail
names=$(sed -n 's/^names //p' "$1")
sed -n 's/^file //p' "$1" | while IFS= read -r path; do
  mkdir -p "$2/$(dirname "$path")"
  : > "$2/$path"
done
mkdir -p "$2/usr/bin" "$2/usr/lib/DanyWhere"
{
  echo '#!/usr/bin/env bash'
  sed -n 's/^needs /# NEEDED /p' "$1"
  echo 'if [ "$1" = --version ]; then echo "DanyWhere 0.9.8 (commit '"$names"')"; else echo "devices: cpu"; fi'
} > "$2/usr/bin/danywhere"
chmod +x "$2/usr/bin/danywhere"
words=$(sed -n 's/^words //p' "$1")
if [ -n "$words" ]; then
  mkdir -p "$2/usr/lib/DanyWhere/resources/common-words"
  cp "${WORDS}"/* "$2/usr/lib/DanyWhere/resources/common-words/"
  [ "$words" != changed ] || echo Zorblatt >> "$2/usr/lib/DanyWhere/resources/common-words/de.txt"
fi
sed -n 's/^elf //p' "$1" | while read -r name needs; do
  { printf '\\177ELF\\n'; tr ',' '\\n' <<< "$needs" | sed '/^$/d; s/^/# NEEDED /'; } > "$2/usr/lib/DanyWhere/$name"
done
`,
      // dpkg-deb: -f <deb> <field>, -c <deb>, -x <deb> <folder>.
      "dpkg-deb": `#!/usr/bin/env bash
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
  -x) unpack "$2" "$3" ;;
  *) exit 1 ;;
esac
`,
      // rpm -qpl <rpm>, rpm -qpR <rpm>.
      rpm: `#!/usr/bin/env bash
set -euo pipefail
case "$1" in
  -qpl) sed -n 's/^file /\\//p' "$2" ;;
  -qpR) sed -n 's/^requires //p' "$2" ;;
  *) exit 1 ;;
esac
`,
      // rpm2cpio <rpm>: the package as a cpio archive on standard output.
      rpm2cpio: `#!/usr/bin/env bash
set -euo pipefail
tree=$(mktemp -d)
unpack "$1" "$tree"
cd "$tree" && find . | cpio -o -H newc --quiet
`,
      // readelf -d --wide <file>: the "# NEEDED <library>" lines of a
      // made-up program (a script) or ELF file; anything else isn't ELF.
      readelf: `#!/usr/bin/env bash
file="\${!#}"
case "$(head -c 4 "$file")" in
  '#!'*|$'\\x7fELF') ;;
  *) echo "readelf: Error: $file: Failed to read file's magic number" >&2; exit 1 ;;
esac
echo "Dynamic section at offset 0x1000 contains 2 entries:"
sed -n 's/^# NEEDED \\(.*\\)/ 0x0000000000000001 (NEEDED)             Shared library: [\\1]/p' "$file"
`,
      // xvfb-run -a <program> <arguments…>: runs the program without a
      // display.
      "xvfb-run": `#!/usr/bin/env bash
[ "$1" = -a ] && shift
exec "$@"
`,
    };
    for (const [name, body] of Object.entries(standIns)) {
      writeFileSync(join(bin, name), body);
      chmodSync(join(bin, name), 0o755);
    }

    const bundle = join(dir, "bundle");
    if (deb) {
      mkdirSync(join(bundle, "deb"), { recursive: true });
      writeFileSync(
        join(bundle, "deb", "DanyWhere_0.9.8_arm64.deb"),
        packageText({ ...deb, depends: deb.depends ?? GOOD_DEPENDS }),
      );
    }
    if (rpm) {
      mkdirSync(join(bundle, "rpm"), { recursive: true });
      writeFileSync(
        join(bundle, "rpm", "DanyWhere-0.9.8-1.x86_64.rpm"),
        packageText(rpm),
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
  const run = audit({ depends: "libgtk-3-0, libgtk-layer-shell0" }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /must declare 'libvulkan1'/);
});

// The programs carry OpenSSL themselves (src-tauri/Cargo.toml): a dependency
// on the system's would keep a deb off a system with another OpenSSL.
for (const depends of [
  "libgtk-layer-shell0, libssl3t64 | libssl3, libvulkan1",
  "libssl3, libvulkan1",
  "libvulkan1, libgtk-3-0 | libssl1.1",
  "libvulkan1,libcrypto3",
]) {
  check(`a deb that depends on the system's OpenSSL fails: ${depends}`, () => {
    const run = audit({ depends }, {});
    assert.equal(run.code, 1, run.output);
    assert.match(run.output, /depends on the system's OpenSSL/);
  });
}

check("a deb whose program needs libssl.so.3 fails, and says so", () => {
  const run = audit(
    { needs: ["libgtk-3.so.0", "libssl.so.3", "libcrypto.so.3"] },
    {},
  );
  assert.equal(run.code, 1, run.output);
  assert.match(
    run.output,
    /usr\/bin\/danywhere needs OpenSSL from the system: libssl\.so\.3, libcrypto\.so\.3/,
  );
  assert.match(lastLine(run.stdout), /FAILED/);
});

check("a deb whose program needs only other libraries passes", () => {
  const run = audit(
    { needs: ["libgtk-3.so.0", "libc.so.6", "libsslx.so.1"] },
    {},
  );
  assert.equal(run.code, 0, run.output);
  assert.match(run.output, /deb needs no OpenSSL of the system/);
});

check("a deb whose server needs libcrypto.so.3 fails", () => {
  const run = audit(
    { elves: { "danywhere-server": ["libc.so.6", "libcrypto.so.3"] } },
    {},
  );
  assert.equal(run.code, 1, run.output);
  assert.match(
    run.output,
    /usr\/lib\/DanyWhere\/danywhere-server needs OpenSSL from the system: libcrypto\.so\.3/,
  );
});

check("an rpm passes, read through rpm2cpio", () => {
  const run = audit(null, {}, undefined, {
    requires: ["libgtk-layer-shell.so.0()(64bit)"],
    elves: { "danywhere-server": ["libc.so.6"] },
  });
  assert.equal(run.code, 0, run.output);
  assert.match(run.output, /rpm needs no OpenSSL of the system/);
  assert.equal(
    lastLine(run.stdout),
    "RESULT linux-package-audit: passed, 1 package (rpm DanyWhere-0.9.8-1.x86_64.rpm)",
  );
});

check("an rpm whose program needs libssl.so.3 fails", () => {
  const run = audit(null, {}, undefined, { needs: ["libssl.so.3"] });
  assert.equal(run.code, 1, run.output);
  assert.match(
    run.output,
    /usr\/bin\/danywhere needs OpenSSL from the system: libssl\.so\.3/,
  );
});

for (const requires of [
  "libssl.so.3()(64bit)",
  "openssl-libs",
  "libcrypto.so.3",
]) {
  check(`an rpm that requires the system's OpenSSL fails: ${requires}`, () => {
    const run = audit(null, {}, undefined, {
      requires: ["libgtk-layer-shell.so.0()(64bit)", requires],
    });
    assert.equal(run.code, 1, run.output);
    assert.match(run.output, /requires the system's OpenSSL/);
  });
}

check("an AppImage whose program needs libssl.so.3 fails", () => {
  const run = audit(null, {}, { needs: ["libssl.so.3"] });
  assert.equal(run.code, 1, run.output);
  assert.match(
    run.output,
    /usr\/bin\/danywhere needs OpenSSL from the system: libssl\.so\.3/,
  );
});

// The image's own copies in usr/lib serve system libraries it carries
// (libkrb5-3, libshout3); only DanyWhere's programs are held to it.
check("an AppImage that carries libssl.so.3 for its libraries passes", () => {
  const run = audit(
    null,
    {},
    {
      libraries: ["libgtk-layer-shell.so.0", "libssl.so.3", "libcrypto.so.3"],
      elves: { "danywhere-server": ["libc.so.6"] },
    },
  );
  assert.equal(run.code, 0, run.output);
  assert.match(run.output, /AppImage needs no OpenSSL of the system/);
});

check("an AppImage whose helper library needs libcrypto.so.3 fails", () => {
  const run = audit(
    null,
    {},
    { elves: { "libhelper.so": ["libcrypto.so.3"] } },
  );
  assert.equal(run.code, 1, run.output);
  assert.match(
    run.output,
    /libhelper\.so needs OpenSSL from the system: libcrypto\.so\.3/,
  );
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

check("each package says it carries the lists of common words", () => {
  const run = audit({}, {}, {}, {});
  assert.equal(run.code, 0, run.output);
  for (const label of ["deb", "rpm", "AppImage"]) {
    assert.match(
      run.output,
      new RegExp(
        `${label}: the \\d+ files of the common words, as in src-tauri/resources/common-words/`,
      ),
    );
  }
});

check("a deb without the lists of common words fails, and says so", () => {
  const run = audit({ words: "none" }, {});
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /deb: no lists of common words/);
  assert.match(lastLine(run.stdout), /FAILED/);
});

check("an rpm whose list of common words differs fails", () => {
  const run = audit(null, {}, undefined, { words: "changed" });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /rpm: .*de\.txt is not the source tree's/);
});

check("an AppImage without the lists of common words fails", () => {
  const run = audit(null, {}, { words: "none" });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /AppImage: no lists of common words/);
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
