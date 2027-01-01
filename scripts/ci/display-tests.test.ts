// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/display-tests.test.ts
//
// scripts/ci/display-tests.sh in a made-up repository, against stand-ins for
// cargo, xvfb-run and sway: it is green only when its filters find every test
// whose `#[ignore]` names a display or a D-Bus, and red, with the test's
// name, for one they miss. What the real tests say of the real X server and
// compositor is the `test` workflow's to find out.
//
// Only on Linux, as the script.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

if (process.platform !== "linux") {
  console.log("display-tests: only on Linux, see the head of this file");
  process.exit(0);
}

const SCRIPT = resolve(import.meta.dir, "display-tests.sh");

const X11 = "needs an X server of its own and xclip";
const WAYLAND = "needs a Wayland compositor with data-control";
const DBUS = "starts a private D-Bus and a stand-in desktop";

/** A test left out of a plain run: its path in the crate and the reason; none
 * for a bare `#[ignore]`. */
type Ignored = {
  path: string;
  reason?: string;
  /** Left out on this system only, through `cfg_attr`. */
  on?: string;
  fails?: boolean;
};

/** One test for each of the three, where the script's filters look. */
const FOUND: Ignored[] = [
  { path: "shortcut::work::tests::on_x11::a_key", reason: "needs an X server" },
  { path: "clipboard::tests::x11::plain_text", reason: X11 },
  { path: "clipboard::tests::wayland::plain_text", reason: WAYLAND },
  { path: "focused_field::atspi::tests::a_look", reason: DBUS },
  {
    path: "selection::tests::x11::owner_program",
    reason: "the other program of the tests above",
  },
  {
    path: "clipboard::tests::an_image",
    reason: "needs the pasteboard of a login session",
  },
];

const STAND_INS: Record<string, string> = {
  // xvfb-run -a -s <arguments> <command …>
  "xvfb-run": `#!/usr/bin/env bash
shift 3
exec "$@"
`,
  // cargo test … -- <filters> --skip <filter> --ignored --test-threads=1, on
  // the tests of the file \`built\`: "<path> <ok or FAILED>" a line.
  cargo: `#!/usr/bin/env bash
while [ "$1" != -- ]; do shift; done
filters=() skip=
while shift; [ $# -gt 0 ]; do
  case "$1" in
    --skip) skip=$2; shift ;;
    --*) ;;
    *) filters+=("$1") ;;
  esac
done
code=0
while read -r path verdict; do
  [ -z "$skip" ] || [[ "$path" != *"$skip"* ]] || continue
  for filter in "\${filters[@]}"; do
    [[ "$path" == *"$filter"* ]] || continue
    echo "test $path ... $verdict"
    [ "$verdict" = ok ] || code=101
    break
  done
done < "$BUILT"
echo "test result: of no matter here"
exit $code
`,
  sway: `#!${process.execPath}
Bun.listen({
  unix: process.env.XDG_RUNTIME_DIR + "/wayland-1",
  socket: { data() {} },
});
`,
  swaymsg: `#!/usr/bin/env bash
[ -S "$XDG_RUNTIME_DIR/wayland-1" ]
`,
};
for (const tool of [
  ...["setxkbmap", "xclip", "xdotool", "wl-copy", "wl-paste", "wtype"],
  ...["dbus-daemon", "python3"],
]) {
  STAND_INS[tool] = "#!/bin/sh\n";
}

function run(tests: Ignored[]): { code: number | null; output: string } {
  const dir = mkdtempSync(join(tmpdir(), "display-tests-"));
  try {
    const write = (path: string, text: string) => {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), text);
    };
    for (const [name, text] of Object.entries(STAND_INS)) {
      write(`bin/${name}`, text);
      chmodSync(join(dir, "bin", name), 0o755);
    }
    mkdirSync(join(dir, "scripts/ci"), { recursive: true });
    cpSync(SCRIPT, join(dir, "scripts/ci/display-tests.sh"));
    const source = (some: Ignored[]) =>
      some
        .map(({ path, reason, on }) => {
          const why = reason ? `ignore = "${reason}"` : "ignore";
          const ignore = on
            ? `#[cfg_attr(target_os = "${on}", ${why})]`
            : `#[${why}]`;
          const name = path.split("::").pop();
          return `    #[test]\n    ${ignore}\n    fn ${name}() {}\n`;
        })
        .join("\n");
    write("src-tauri/src/shortcut.rs", source(tests.slice(0, 1)));
    write(
      "src-tauri/crates/danywhere-platform/src/a/tests.rs",
      source(tests.slice(1)),
    );
    write(
      "built",
      tests
        .map(({ path, fails }) => `${path} ${fails ? "FAILED" : "ok"}\n`)
        .join(""),
    );
    const { DANYWHERE_IN_XVFB: _, ...env } = process.env;
    const done = spawnSync(
      "bash",
      [join(dir, "scripts/ci/display-tests.sh"), "--workspace"],
      {
        encoding: "utf8",
        timeout: 60_000,
        env: {
          ...env,
          PATH: `${join(dir, "bin")}:${process.env.PATH}`,
          BUILT: join(dir, "built"),
        },
      },
    );
    return { code: done.status, output: done.stdout + done.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

let passed = 0;
function test(name: string, check: () => void) {
  try {
    check();
  } catch (error) {
    console.error(`FAILED: ${name}`);
    throw error;
  }
  passed += 1;
}

/** Red, and the output says `line`. */
function red(tests: Ignored[], line: string) {
  const { code, output } = run(tests);
  assert.equal(code, 1, output);
  assert.ok(output.includes(line), `no "${line}" in:\n${output}`);
}

test("green when each test that needs a display or a D-Bus ran", () => {
  const { code, output } = run(FOUND);
  assert.equal(code, 0, output);
  for (const line of [
    'D-Bus: 1 tests ran, 1 say "starts a private D-Bus …"',
    'X11 (Xvfb): 2 tests ran, 2 say "needs an X server …"',
    'Wayland (sway): 1 tests ran, 1 say "needs a Wayland compositor …"',
  ]) {
    assert.ok(output.includes(line), `no "${line}" in:\n${output}`);
  }
});

test("red for a new test no filter finds, in the app and in the crate", () => {
  const missed = { path: "tray::tests::a_window", reason: X11 };
  const line = "  says so and did not run: a_window";
  red([...FOUND, missed], line);
  red([missed, ...FOUND], line);
  red(
    [...FOUND, { path: "input::tests::a_paste", reason: WAYLAND }],
    "  says so and did not run: a_paste",
  );
  red(
    [...FOUND, { path: "input::tests::a_name", reason: DBUS }],
    "  says so and did not run: a_name",
  );
});

test("red for a missed test also when another one makes up the number", () => {
  red(
    [
      ...FOUND,
      { path: "tray::tests::a_window", reason: X11 },
      { path: "tray::x11::a_measurement", reason: "run by hand" },
    ],
    "  says so and did not run: a_window",
  );
});

test("red when a filter finds nothing at all", () => {
  red(
    FOUND.filter(({ reason }) => reason !== WAYLAND),
    "error: Wayland (sway): the filters",
  );
});

test("red for a reason nobody sorted, and for none", () => {
  const line = "error: no run for these reasons";
  red([...FOUND, { path: "tray::x::one", reason: "needs Xvfb" }], line);
  red([...FOUND, { path: "tray::x::one" }], line);
  red([...FOUND, { path: "tray::x::one", reason: X11, on: "linux" }], line);
});

test("red for a test that fails, after the others ran", () => {
  const [app, ...rest] = FOUND;
  const { code, output } = run([{ ...app, fails: true }, ...rest]);
  assert.equal(code, 1, output);
  assert.ok(output.includes("error: X11 (Xvfb): a test failed"), output);
  assert.ok(output.includes("Wayland (sway): 1 tests ran"), output);
});

console.log(`display-tests: ${passed} checks passed`);
