// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/desktop-check-windows.test.ts
//
// scripts/ci/desktop-check-windows.py against a stand-in for the Windows
// desktop: its flow (install, --version, start, wait for the window, the
// pictures, the log, the end) runs here with a desktop and a clock made up in
// Python, and scripts/ci/desktop-check-windows-verdict.py then judges what it
// left. No installer, no app and no Windows runs; what the script asks of
// Windows itself (the registry, the windows, the screen) is not covered here.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "desktop-check-windows.py");
const VERDICT = resolve(import.meta.dir, "desktop-check-windows-verdict.py");
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const PROGRAM =
  "C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere\\danywhere.exe";

/** The stand-in: a desktop and a clock that the scenario steers. The clock
 * only moves when the flow sleeps or the desktop takes its time. */
const DRIVER = String.raw`
import datetime, importlib.util, json, os, sys

spec = importlib.util.spec_from_file_location("flow", sys.argv[1])
flow = importlib.util.module_from_spec(spec)
spec.loader.exec_module(flow)
scenario = json.load(open(sys.argv[2]))
package, out, work = sys.argv[3], sys.argv[4], sys.argv[5]
WIDTH, HEIGHT = 640, 400


class Clock:
    def __init__(self):
        self.seconds = 0.0

    def now(self):
        return datetime.datetime(2026, 12, 9, 4, 0, 0) + datetime.timedelta(seconds=self.seconds)

    def monotonic(self):
        return self.seconds

    def sleep(self, seconds):
        self.seconds += seconds


class App:
    pid = 4242


class Desktop:
    def __init__(self, clock):
        self.clock = clock
        self.calls = []
        self.installed = False
        self.installing = False
        self.started_at = None
        self.ended = False

    def run(self, command, limit):
        self.calls.append({"run": command, "limit": limit})
        if "--version" in command:
            if scenario.get("version") is None:
                self.clock.sleep(limit)
                return None, ""
            return scenario.get("version_code", 0), scenario["version"]
        code = scenario.get("installer_code", 0)
        if code is None:
            self.installing = True
            self.clock.sleep(limit)
            return None, ""
        self.clock.sleep(38)
        self.installed = True
        return code, ""

    def installed_program(self):
        return scenario.get("program") if self.installed else None

    def start(self, program, output):
        self.calls.append({"start": program})
        self.started_at = self.clock.seconds
        with open(output, "w") as target:
            target.write("")
        return App()

    def alive(self, app):
        dies = scenario.get("dies_after")
        return not self.ended and (dies is None or self.clock.seconds - self.started_at < dies)

    def end(self, app):
        self.calls.append({"end": app.pid})
        self.ended = True

    def window_up(self):
        after = scenario.get("window_after", 3.0)
        return self.started_at is not None and after is not None and self.alive(None) and (
            self.clock.seconds - self.started_at >= after
        )

    def windows(self):
        found = []
        if self.installing:
            found.append(dict(handle=7, pid=70, path="C:\\Windows\\Temp\\setup.exe", title="DanyWhere Setup",
                              visible=True, cloaked=False, minimized=False, foreground=True,
                              left=120, top=80, right=520, bottom=300, inside=None))
        if self.window_up():
            found.append(dict(handle=1, pid=4242, path=scenario["program"], title="DanyWhere",
                              visible=True, cloaked=False, minimized=False, foreground=True,
                              left=100, top=60, right=500, bottom=320,
                              inside=dict(left=104, top=84, right=496, bottom=316)))
        found.append(dict(handle=2, pid=900, path="C:\\Windows\\explorer.exe", title="",
                          visible=True, cloaked=False, minimized=False, foreground=False,
                          left=0, top=370, right=640, bottom=400, inside=None))
        return found

    def screen(self):
        self.calls.append({"screen": self.clock.seconds})
        rows = []
        for y in range(HEIGHT):
            row = bytearray(b"\x50" * (WIDTH * 3) if y >= 370 else b"\x20" * (WIDTH * 3))
            if self.window_up() and 60 <= y < 320:
                row[100 * 3:500 * 3] = b"\xff" * (400 * 3)
                if 84 <= y < 316:
                    row[104 * 3:496 * 3] = bytes(v for x in range(104, 496) for v in (x % 256, y % 256, (x + y) % 256))
            rows.append(bytes(row))
        return WIDTH, HEIGHT, b"".join(rows)

    def log_files(self):
        if self.started_at is None or not scenario.get("log", True):
            return []
        path = os.path.join(work, "danywhere.log")
        with open(path, "w") as target:
            target.write("[2026-12-09][04:00:41][danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit %s)\n" % scenario["commit"])
        return [path]

    def data_files(self):
        return ["C:\\Users\\runneradmin\\AppData\\Local\\com.yaccob.danywhere\\logs\\danywhere.log 97"]


clock = Clock()
desktop = Desktop(clock)
code = flow.run_case(desktop, clock, package, out, flow.Limits())
print("CALLS " + json.dumps(desktop.calls))
print("CLOCK %.1f" % clock.seconds)
sys.exit(code)
`;

type Scenario = {
  installer_code?: number | null;
  program?: string | null;
  version?: string | null;
  version_code?: number;
  window_after?: number | null;
  dies_after?: number | null;
  log?: boolean;
};

type Call = {
  run?: string[];
  limit?: number;
  start?: string;
  end?: number;
  screen?: number;
};

type Outcome = {
  code: number | null;
  out: string;
  dir: string;
  calls: Call[];
  clock: number;
  events: string[];
  verdict: { code: number | null; out: string };
};

const sandboxes: string[] = [];

function flowOf(
  scenario: Scenario = {},
  packageName = "DanyWhere_0.9.5_x64-setup.exe",
): Outcome {
  const work = mkdtempSync(join(tmpdir(), "desktop-check-windows-"));
  sandboxes.push(work);
  const dir = join(work, "out");
  const driver = join(work, "driver.py");
  const file = join(work, "scenario.json");
  const pkg = join(work, packageName);
  writeFileSync(driver, DRIVER);
  writeFileSync(pkg, "an installer");
  writeFileSync(
    file,
    JSON.stringify({
      program: PROGRAM,
      version: `danywhere 0.9.5 (commit ${COMMIT})\n`,
      commit: COMMIT,
      ...scenario,
    }),
  );
  const run = spawnSync("python3", [driver, SCRIPT, file, pkg, dir, work], {
    encoding: "utf8",
  });
  const out = `${run.stdout}${run.stderr}`;
  const calls = /^CALLS (.*)$/m.exec(run.stdout);
  const clock = /^CLOCK (.*)$/m.exec(run.stdout);
  const events = existsSync(join(dir, "events.log"))
    ? readFileSync(join(dir, "events.log"), "utf8")
        .split("\n")
        .filter((line) => line !== "")
        .map((line) => line.replace(/^\S+ \S+ /, ""))
    : [];
  const verdict = spawnSync(
    "python3",
    [VERDICT, dir, "--commit", COMMIT, "--label", "case"],
    { encoding: "utf8" },
  );
  return {
    code: run.status,
    out,
    dir,
    calls: calls ? JSON.parse(calls[1]) : [],
    clock: clock ? Number(clock[1]) : NaN,
    events,
    verdict: {
      code: verdict.status,
      out: `${verdict.stdout}${verdict.stderr}`,
    },
  };
}

function shots(outcome: Outcome): string[] {
  const dir = join(outcome.dir, "shots");
  return existsSync(dir) ? readdirSync(dir).sort() : [];
}

/** The checks the verdict failed. */
function failedChecks(outcome: Outcome): string[] {
  return [...outcome.verdict.out.matchAll(/^case: ([a-z ]+): FAILED: /gm)].map(
    (found) => found[1],
  );
}

const tests: Array<[string, () => void]> = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("an installation that shows its window leaves what the verdict passes", () => {
  const outcome = flowOf();
  assert.equal(outcome.code, 0, outcome.out);
  assert.equal(outcome.verdict.code, 0, outcome.verdict.out);
  assert.match(outcome.verdict.out, /case: VERDICT passed/);
  assert.deepEqual(outcome.events, [
    "installer started",
    "installer ended: 0",
    `installed program: ${PROGRAM}`,
    "version printed: exit 0",
    "app started: pid 4242",
    "window seen",
    "app alive at the end: yes",
    "app log: danywhere.log",
    "app ended",
  ]);
});

test("the NSIS installer runs the ordinary way: silent, and nothing else", () => {
  const outcome = flowOf();
  const runs = outcome.calls.filter((call) => call.run);
  assert.equal(runs.length, 2, outcome.out);
  assert.equal(runs[0].run?.length, 2);
  assert.match(runs[0].run?.[0] ?? "", /DanyWhere_0\.9\.5_x64-setup\.exe$/);
  assert.equal(runs[0].run?.[1], "/S");
  assert.deepEqual(runs[1].run, [PROGRAM, "--version"]);
});

test("an MSI is installed with msiexec, without a question and with a log", () => {
  const outcome = flowOf({}, "DanyWhere_0.9.5_x64_en-US.msi");
  assert.equal(outcome.code, 0, outcome.out);
  const install = outcome.calls.find((call) => call.run)?.run ?? [];
  assert.equal(install[0], "msiexec.exe");
  assert.equal(install[1], "/i");
  assert.match(install[2], /DanyWhere_0\.9\.5_x64_en-US\.msi$/);
  assert.deepEqual(install.slice(3, 5), ["/qn", "/norestart"]);
  assert.equal(install[5], "/L*v");
  assert.equal(install[6], join(outcome.dir, "msi-install.log"));
});

test("the app is started as a user starts it, and ended at the end", () => {
  const outcome = flowOf();
  const starts = outcome.calls.filter((call) => call.start);
  assert.deepEqual(starts, [{ start: PROGRAM }]);
  assert.deepEqual(outcome.calls.at(-1), { end: 4242 });
});

test("the screen is kept before the start and three times with the window", () => {
  const outcome = flowOf();
  const names = shots(outcome);
  assert.equal(names.length, 4, names.join(" "));
  assert.equal(names[0], "before.png");
  assert.match(names[1], /^window-1_\d+ms\.png$/);
  assert.match(names[3], /^window-3_\d+ms\.png$/);
  const desktop = JSON.parse(
    readFileSync(join(outcome.dir, "windows.json"), "utf8"),
  );
  assert.equal(desktop.taken, names[3]);
  assert.deepEqual(desktop.screen, { width: 640, height: 400 });
  assert.equal(desktop.windows.length, 2);
  assert.equal(desktop.windows[0].app, true);
  assert.equal(desktop.windows[0].program, "danywhere.exe");
  assert.equal(desktop.windows[1].app, false);
  assert.equal(desktop.windows[1].program, "explorer.exe");
  // The picture before the start is taken after the installation.
  const before = outcome.calls.findIndex((call) => call.screen !== undefined);
  const install = outcome.calls.findIndex((call) => call.run);
  const start = outcome.calls.findIndex((call) => call.start);
  assert.ok(install < before && before < start, JSON.stringify(outcome.calls));
});

test("the log, --version's output and the list of the app's files are kept", () => {
  const outcome = flowOf();
  assert.match(
    readFileSync(join(outcome.dir, "danywhere.log"), "utf8"),
    /DanyWhere 0\.9\.5 \(commit 0123456789abcdef/,
  );
  assert.match(
    readFileSync(join(outcome.dir, "version.txt"), "utf8"),
    /danywhere 0\.9\.5 \(commit 0123456789abcdef/,
  );
  assert.match(
    readFileSync(join(outcome.dir, "data-files.txt"), "utf8"),
    /com\.yaccob\.danywhere\\logs\\danywhere\.log 97/,
  );
});

test("an installer that fails starts no app, and the screen is kept", () => {
  const outcome = flowOf({ installer_code: 5 });
  assert.equal(outcome.code, 0, outcome.out);
  assert.deepEqual(outcome.events.slice(0, 3), [
    "installer started",
    "installer ended: 5",
    `installed program: ${PROGRAM}`,
  ]);
  assert.equal(outcome.calls.filter((call) => call.start).length, 0);
  assert.deepEqual(shots(outcome), ["installer.png"]);
  assert.equal(outcome.verdict.code, 1, outcome.verdict.out);
  assert.doesNotMatch(outcome.verdict.out, /Traceback/);
  assert.deepEqual(failedChecks(outcome), [
    "install",
    "app",
    "window",
    "screen",
  ]);
});

test("an installer that does not end is given up, and what hangs is kept", () => {
  const outcome = flowOf({ installer_code: null });
  assert.equal(outcome.code, 0, outcome.out);
  assert.match(outcome.events[1], /^installer ended: none within \d+ s$/);
  assert.equal(outcome.calls.filter((call) => call.start).length, 0);
  assert.deepEqual(shots(outcome), ["installer.png"]);
  const desktop = JSON.parse(
    readFileSync(join(outcome.dir, "windows.json"), "utf8"),
  );
  assert.equal(desktop.windows[0].title, "DanyWhere Setup");
  assert.equal(desktop.taken, "installer.png");
  assert.deepEqual(failedChecks(outcome), [
    "install",
    "app",
    "window",
    "screen",
  ]);
});

test("an installation that left no program starts nothing", () => {
  const outcome = flowOf({ program: null });
  assert.equal(outcome.code, 0, outcome.out);
  assert.equal(outcome.events[2], "installed program: none");
  assert.equal(outcome.calls.filter((call) => call.start).length, 0);
  assert.ok(failedChecks(outcome).includes("install"));
});

test("an app without a window is waited for, photographed and ended", () => {
  const outcome = flowOf({ window_after: null });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(!outcome.events.includes("window seen"));
  assert.ok(outcome.events.includes("no window within 90 s"), outcome.out);
  assert.deepEqual(outcome.calls.at(-1), { end: 4242 });
  assert.deepEqual(failedChecks(outcome), ["window", "screen"]);
  assert.equal(shots(outcome).length, 2, shots(outcome).join(" "));
});

test("an app that dies before its window is not waited for to the limit", () => {
  const outcome = flowOf({ window_after: null, dies_after: 2 });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(outcome.events.includes("app alive at the end: no"));
  assert.ok(outcome.events.includes("app ended before a window"), outcome.out);
  assert.ok(outcome.clock < 38 + 30, `the flow took ${outcome.clock} s`);
  assert.deepEqual(failedChecks(outcome), ["app", "window", "screen"]);
});

test("a --version that does not answer is given up, and the app still starts", () => {
  const outcome = flowOf({ version: null });
  assert.equal(outcome.code, 0, outcome.out);
  assert.match(outcome.events[3], /^version printed: none within \d+ s$/);
  assert.equal(outcome.calls.filter((call) => call.start).length, 1);
  assert.deepEqual(failedChecks(outcome), ["app"]);
});

test("an app that wrote no log leaves none, and the events say so", () => {
  const outcome = flowOf({ log: false });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(outcome.events.includes("app log: none found"), outcome.out);
  assert.ok(!existsSync(join(outcome.dir, "danywhere.log")));
  assert.deepEqual(failedChecks(outcome), ["app"]);
});

test("wrong use", () => {
  const none = spawnSync("python3", [SCRIPT], { encoding: "utf8" });
  assert.equal(none.status, 2);
  const work = mkdtempSync(join(tmpdir(), "desktop-check-windows-"));
  sandboxes.push(work);
  const missing = spawnSync(
    "python3",
    [
      SCRIPT,
      "--package",
      join(work, "nothing.exe"),
      "--out",
      join(work, "out"),
    ],
    { encoding: "utf8" },
  );
  assert.equal(missing.status, 2, `${missing.stdout}${missing.stderr}`);
  const other = join(work, "package.zip");
  writeFileSync(other, "no installer");
  const kind = spawnSync(
    "python3",
    [SCRIPT, "--package", other, "--out", join(work, "out")],
    { encoding: "utf8" },
  );
  assert.equal(kind.status, 2, `${kind.stdout}${kind.stderr}`);
});

test("off Windows the script says so instead of failing somewhere inside", () => {
  if (process.platform === "win32") return;
  const work = mkdtempSync(join(tmpdir(), "desktop-check-windows-"));
  sandboxes.push(work);
  const pkg = join(work, "DanyWhere_0.9.5_x64-setup.exe");
  writeFileSync(pkg, "an installer");
  const run = spawnSync(
    "python3",
    [SCRIPT, "--package", pkg, "--out", join(work, "out")],
    { encoding: "utf8" },
  );
  assert.equal(run.status, 2, `${run.stdout}${run.stderr}`);
  assert.match(run.stderr, /only runs on Windows/);
  assert.doesNotMatch(run.stderr, /Traceback/);
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 14).join("\n")}\n`,
    );
  }
}
for (const dir of sandboxes) rmSync(dir, { recursive: true, force: true });
if (failed > 0) {
  console.error(
    `desktop-check-windows: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`desktop-check-windows: all ${tests.length} checks passed`);
