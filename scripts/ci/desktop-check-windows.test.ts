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
import { dirname, join, resolve } from "node:path";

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
AT = "[2026-12-09][04:01:00]"
FRESH = {
    "settings": {
        "onboarding_completed": False,
        "update_checks": "daily",
        "update_checks_enabled": True,
        "audio_feedback": True,
        "selected_model": "",
        "keyboard_implementation": "handy_keys",
        "bindings": {
            "transcribe": {"id": "transcribe", "name": "Transcribe", "current_binding": "ctrl+space"},
            "cancel": {"id": "cancel", "name": "Cancel", "current_binding": "escape"},
        },
        "start_keys": [{"id": "start_1795300000001", "binding": "ctrl+shift+space"}],
        "hold_keys": [],
        "post_process_api_keys": {"anthropic": "sk-secret-of-the-test"},
    },
    "other": {"kept": True},
}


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
    def __init__(self, pid):
        self.pid = pid


class Desktop:
    def __init__(self, clock):
        self.clock = clock
        self.calls = []
        self.installed = False
        self.installing = False
        self.started_at = None
        self.ended = False
        self.starts = 0
        self.log_path = os.path.join(work, "danywhere.log")
        self.settings_path = os.path.join(work, "settings_store.json")

    def of_start(self, name, default=None):
        """What the scenario says of this start; "second_<name>" of the second one."""
        return scenario.get(("second_" if self.starts > 1 else "") + name, default)

    def run(self, command, limit):
        self.calls.append({"run": command, "limit": limit})
        if "--list-models" in command:
            listed = [{"id": "handy-computer/whisper-small-gguf/whisper-small-Q8_0.gguf",
                       "filename": "whisper-small-Q8_0.gguf", "is_downloaded": False}]
            if scenario.get("model") != "unlisted":
                # As run 48234454211 listed it: a file the catalog does not seed is a custom model, named by its file.
                listed.append({"id": "whisper-tiny.en-Q8_0", "filename": "whisper-tiny.en-Q8_0.gguf",
                               "is_downloaded": True})
            # The app's log goes to the same output as the list, before and after it.
            return 0, (
                AT + "[danywhere_transcription::model][INFO] Discovered custom model: whisper-tiny.en-Q8_0\n"
                + json.dumps(listed, indent=2) + "\n"
                + AT + "[danywhere_app_lib][INFO] [done]\n"
            )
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
        self.starts += 1
        self.started_at = self.clock.seconds
        self.ended = False
        with open(output, "w") as target:
            target.write("")
        kind = scenario.get("settings", "fresh")
        if self.starts == 1 and kind != "none":
            with open(self.settings_path, "w") as target:
                target.write({"broken": "{ no json", "odd": json.dumps({"other": 1})}.get(kind, json.dumps(FRESH)))
        if scenario.get("log", True):
            finished = False
            try:
                finished = json.load(open(self.settings_path))["settings"]["onboarding_completed"]
            except (OSError, ValueError, KeyError):
                pass
            lines = ["%s[danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit %s)" % (AT, scenario["commit"])]
            if finished:
                lines += [
                    AT + "[danywhere_core::shortcut_startup][INFO] Registering the shortcuts at the start: the setup is complete and the permissions are there",
                    AT + "[danywhere_app_lib::shortcut::handy_keys][DEBUG] Registered handy-keys shortcut: transcribe -> Hotkey { modifiers: CTRL, key: Some(Space) }",
                    AT + "[danywhere_app_lib::shortcut::lifecycle][INFO] Shortcuts initialized successfully",
                ]
            else:
                lines.append(AT + "[danywhere_core::shortcut_startup][INFO] Not registering the shortcuts at the start: onboarding isn't finished; the main window's page registers them")
            with open(self.log_path, "a") as target:
                target.write("\n".join(lines) + "\n")
        return App(4242 if self.starts == 1 else 4343)

    def press(self, keys):
        self.calls.append({"press": keys})
        # The app hears its start shortcut, as its log of the second start in run 48222021858 would say it.
        if keys == "ctrl+space" and os.path.isfile(self.log_path):
            with open(self.log_path, "a") as target:
                for state in ("Pressed", "Released"):
                    target.write(
                        AT + "[danywhere_app_lib::shortcut::handy_keys][DEBUG] handy-keys event: "
                        "binding=start_key:start, hotkey=ctrl+space, state=%s\n" % state
                    )
        events = 2 * len(keys.split("+"))
        return "%d of %d key events taken" % (events, events)

    def download(self, url, target, limit):
        self.calls.append({"download": url, "to": target, "limit": limit})
        if scenario.get("model") == "fails":
            return "HTTP Error 404: Not Found"
        with open(target, "wb") as written:
            written.write(b"GGUF")
        return None

    def alive(self, app):
        dies = self.of_start("dies_after")
        return not self.ended and (dies is None or self.clock.seconds - self.started_at < dies)

    def end(self, app):
        self.calls.append({"end": app.pid})
        self.ended = True

    def window_up(self):
        after = self.of_start("window_after", 3.0)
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
            found.append(dict(handle=1, pid=4242 if self.starts == 1 else 4343, path=scenario["program"], title="DanyWhere",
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
        return [self.log_path] if os.path.isfile(self.log_path) else []

    def settings_file(self):
        return self.settings_path if os.path.isfile(self.settings_path) else None

    def data_files(self):
        return ["C:\\Users\\runneradmin\\AppData\\Local\\com.yaccob.danywhere\\logs\\danywhere.log 97"]


clock = Clock()
desktop = Desktop(clock)
code = flow.run_case(
    desktop, clock, package, out, flow.Limits(),
    **({"model_url": scenario["model_url"]} if "model_url" in scenario else {}),
)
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
  /** The settings file the app's first start leaves. */
  settings?: "fresh" | "none" | "broken" | "odd";
  second_window_after?: number | null;
  second_dies_after?: number | null;
  /** The address of a speech model to download before the second start. */
  model_url?: string;
  /** How the download and the app's list of models go: as expected, refused, or without the model. */
  model?: "fails" | "unlisted";
};

type Call = {
  run?: string[];
  limit?: number;
  start?: string;
  end?: number;
  screen?: number;
  download?: string;
  to?: string;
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
    "setup marked as finished",
    "app started again: pid 4343",
    "second start: window seen",
    "pressed ctrl+space: 4 of 4 key events taken",
    "pressed escape: 2 of 2 key events taken",
    "app alive at the end of the second start: yes",
    "app log of the second start: danywhere.log",
    "app ended again",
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
  assert.deepEqual(starts, [{ start: PROGRAM }, { start: PROGRAM }]);
  const ends = outcome.calls.filter((call) => call.end);
  assert.deepEqual(ends, [{ end: 4242 }, { end: 4343 }]);
  assert.deepEqual(outcome.calls.at(-1), { end: 4343 });
  // The first start is over before the second begins.
  const order = outcome.calls.filter((call) => call.start || call.end);
  assert.deepEqual(order[1], { end: 4242 });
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
    "shortcuts",
    "keys",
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
    "shortcuts",
    "keys",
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
  assert.ok(outcome.calls.some((call) => call.end === 4242));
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
  assert.equal(outcome.calls.filter((call) => call.start).length, 2);
  assert.deepEqual(failedChecks(outcome), ["app"]);
});

test("an app that wrote no log leaves none, and the events say so", () => {
  const outcome = flowOf({ log: false });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(outcome.events.includes("app log: none found"), outcome.out);
  assert.ok(!existsSync(join(outcome.dir, "danywhere.log")));
  assert.ok(
    outcome.events.includes("app log of the second start: none found"),
    outcome.out,
  );
  assert.deepEqual(failedChecks(outcome), ["app", "shortcuts", "keys"]);
});

/** The app's settings file as the flow left it. */
function settingsOf(outcome: Outcome): string {
  return readFileSync(join(outcome.dir, "..", "settings_store.json"), "utf8");
}

test("the setup is marked as finished in the settings, and the rest of them stays", () => {
  const outcome = flowOf();
  const stored = JSON.parse(settingsOf(outcome));
  assert.equal(stored.settings.onboarding_completed, true);
  // What would draw or sound by itself in a check is switched off.
  // The setting the app reads; the switch beside it is the one a build
  // from before read, which the app writes beside it for such a build.
  assert.equal(stored.settings.update_checks, "never");
  assert.equal(stored.settings.update_checks_enabled, false);
  assert.equal(stored.settings.audio_feedback, false);
  assert.equal(stored.settings.selected_model, "");
  assert.equal(
    stored.settings.bindings.transcribe.current_binding,
    "ctrl+space",
  );
  assert.equal(
    stored.settings.post_process_api_keys.anthropic,
    "sk-secret-of-the-test",
  );
  assert.deepEqual(stored.other, { kept: true });
  assert.equal(Object.keys(stored.settings).length, 10);
});

test("what the second start added to the log is kept apart", () => {
  const outcome = flowOf();
  const first = readFileSync(join(outcome.dir, "danywhere.log"), "utf8");
  const second = readFileSync(
    join(outcome.dir, "second-start", "danywhere.log"),
    "utf8",
  );
  assert.match(first, /Not registering the shortcuts at the start/);
  assert.doesNotMatch(
    first,
    /Registering the shortcuts at the start: the setup/,
  );
  assert.match(
    second,
    /^\[2026-12-09\]\[04:01:00\]\[danywhere_app_lib\]\[INFO\] DanyWhere 0\.9\.5/,
  );
  assert.match(second, /Registering the shortcuts at the start: the setup/);
  assert.doesNotMatch(second, /Not registering/);
  // Four lines of the start, two of the key press it heard.
  assert.equal(second.split("\n").filter((line) => line !== "").length, 6);
  assert.match(second, /handy-keys event: binding=start_key:start/);
});

test("the second start leaves its picture, its windows and its output in a folder of its own", () => {
  const outcome = flowOf();
  const names = readdirSync(join(outcome.dir, "second-start")).sort();
  assert.equal(names.length, 6, names.join(" "));
  assert.deepEqual(
    names.filter((name) => !name.endsWith(".png")),
    [
      "app-output.txt",
      "danywhere.log",
      "press",
      "settings-shortcuts.json",
      "windows.json",
    ],
  );
  const picture = names.find((name) => name.endsWith(".png")) ?? "";
  assert.match(picture, /^window_\d+ms\.png$/);
  const desktop = JSON.parse(
    readFileSync(join(outcome.dir, "second-start", "windows.json"), "utf8"),
  );
  assert.equal(desktop.taken, picture);
  assert.equal(desktop.app.pid, 4343);
  assert.equal(desktop.windows[0].app, true);
  // The first start's files stay as they were.
  assert.equal(shots(outcome).length, 4, shots(outcome).join(" "));
  const first = JSON.parse(
    readFileSync(join(outcome.dir, "windows.json"), "utf8"),
  );
  assert.equal(first.app.pid, 4242);
  // The page is given time to draw before the one picture.
  const screens = outcome.calls.filter((call) => call.screen !== undefined);
  const again = outcome.calls.findLastIndex((call) => call.start);
  // Five pictures of the starts and one after the key press.
  assert.equal(screens.length, 6);
  assert.ok(outcome.calls.indexOf(screens[4]) > again);
});

test("the start shortcut is pressed after the second start's picture, then Escape, with a picture between", () => {
  const outcome = flowOf();
  assert.equal(outcome.code, 0, outcome.out);
  const presses = outcome.calls
    .filter((call) => call.press)
    .map((call) => call.press);
  assert.deepEqual(presses, ["ctrl+space", "escape"]);
  assert.ok(
    outcome.events.includes("pressed ctrl+space: 4 of 4 key events taken"),
    outcome.out,
  );
  assert.ok(
    outcome.events.includes("pressed escape: 2 of 2 key events taken"),
    outcome.out,
  );
  const ends = outcome.calls
    .map((call, index) => (call.end !== undefined ? index : -1))
    .filter((index) => index >= 0);
  const first = outcome.calls.findIndex((call) => call.press);
  assert.ok(ends[0] < first && first < ends[1], JSON.stringify(outcome.calls));
  assert.ok(
    existsSync(join(outcome.dir, "second-start", "press", "windows.json")),
  );
});

test("an app that is gone at its second start is pressed no key", () => {
  const outcome = flowOf({ second_dies_after: 1 });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(!outcome.calls.some((call) => call.press));
  assert.ok(
    outcome.events.includes("no key pressed: the app is gone"),
    outcome.out,
  );
});

test("of the settings only what they say of the shortcuts is kept", () => {
  const outcome = flowOf();
  const kept = JSON.parse(
    readFileSync(
      join(outcome.dir, "second-start", "settings-shortcuts.json"),
      "utf8",
    ),
  );
  assert.deepEqual(kept, {
    onboarding_completed: true,
    keyboard_implementation: "handy_keys",
    bindings: { transcribe: "ctrl+space", cancel: "escape" },
    start_keys: [{ id: "start_1795300000001", binding: "ctrl+shift+space" }],
    hold_keys: [],
  });
  // Nothing else of the settings reaches the folder a run keeps.
  const all = spawnSync("grep", ["-rl", "sk-secret-of-the-test", outcome.dir], {
    encoding: "utf8",
  });
  assert.equal(all.stdout, "", all.stdout);
});

test("an app that left no settings is not started again, and the events say why", () => {
  const outcome = flowOf({ settings: "none" });
  assert.equal(outcome.code, 0, outcome.out);
  assert.equal(
    outcome.events.at(-1),
    "second start left out: the app left no settings file",
  );
  assert.equal(outcome.calls.filter((call) => call.start).length, 1);
  assert.ok(!existsSync(join(outcome.dir, "second-start")));
  assert.deepEqual(failedChecks(outcome), ["shortcuts", "keys"]);
});

test("settings the flow can't read or does not know are left as they are", () => {
  const broken = flowOf({ settings: "broken" });
  assert.equal(broken.code, 0, broken.out);
  assert.equal(
    broken.events.at(-1),
    "second start left out: the settings file can't be read",
  );
  assert.equal(settingsOf(broken), "{ no json");
  const odd = flowOf({ settings: "odd" });
  assert.equal(
    odd.events.at(-1),
    "second start left out: the settings file holds no settings",
  );
  assert.equal(settingsOf(odd), '{"other": 1}');
  assert.equal(odd.calls.filter((call) => call.start).length, 1);
});

test("a second start without a window is waited for, photographed and ended", () => {
  const outcome = flowOf({ second_window_after: null });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(
    outcome.events.includes("second start: no window within 90 s"),
    outcome.out,
  );
  assert.ok(!outcome.events.includes("second start: window seen"));
  assert.equal(outcome.events.at(-1), "app ended again");
  assert.deepEqual(outcome.calls.at(-1), { end: 4343 });
  assert.equal(
    readdirSync(join(outcome.dir, "second-start")).filter((name) =>
      name.endsWith(".png"),
    ).length,
    1,
  );
});

test("an app that dies at its second start is not waited for to the limit", () => {
  const outcome = flowOf({ second_window_after: null, second_dies_after: 2 });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(
    outcome.events.includes("second start: app ended before a window"),
    outcome.out,
  );
  assert.ok(
    outcome.events.includes("app alive at the end of the second start: no"),
  );
  assert.ok(outcome.clock < 38 + 30 + 30, `the flow took ${outcome.clock} s`);
  assert.deepEqual(failedChecks(outcome), ["shortcuts", "keys"]);
});

const MODEL_URL =
  "https://huggingface.co/handy-computer/whisper-tiny.en-gguf/resolve/becb8bcb804405dc97b380a523d9975888820986/whisper-tiny.en-Q8_0.gguf";
const MODEL_ID = "whisper-tiny.en-Q8_0";

function storedSettings(outcome: Outcome): Record<string, unknown> {
  const path = join(dirname(outcome.dir), "settings_store.json");
  return JSON.parse(readFileSync(path, "utf8")).settings;
}

test("a model's address: downloaded beside the settings, found in the app's list and selected before the second start", () => {
  const outcome = flowOf({ model_url: MODEL_URL });
  assert.equal(outcome.code, 0, outcome.out);
  const download = outcome.calls.find((call) => call.download);
  assert.equal(download?.download, MODEL_URL);
  assert.equal(
    download?.to,
    join(dirname(outcome.dir), "models", "whisper-tiny.en-Q8_0.gguf"),
  );
  assert.ok(
    outcome.events.includes(
      "model downloaded: whisper-tiny.en-Q8_0.gguf, 4 bytes",
    ),
    outcome.out,
  );
  assert.ok(
    outcome.events.includes(
      `model listed by the app: ${MODEL_ID}, downloaded: True`,
    ),
    outcome.out,
  );
  assert.ok(
    outcome.events.includes(`model selected: ${MODEL_ID}`),
    outcome.out,
  );
  const settings = storedSettings(outcome);
  assert.equal(settings.selected_model, MODEL_ID);
  assert.equal(settings.onboarding_completed, true);
  assert.ok(existsSync(join(outcome.dir, "models.json")));
  const listed = outcome.calls.findIndex((call) =>
    call.run?.includes("--list-models"),
  );
  const starts = outcome.calls
    .map((call, index) => (call.start ? index : -1))
    .filter((index) => index >= 0);
  assert.ok(
    starts[0] < listed && listed < starts[1],
    JSON.stringify(outcome.calls),
  );
});

test("a model the app does not list is not selected, and the second start goes on", () => {
  const outcome = flowOf({ model_url: MODEL_URL, model: "unlisted" });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(
    outcome.events.includes(
      "model not listed by the app: whisper-tiny.en-Q8_0.gguf",
    ),
    outcome.out,
  );
  assert.equal(storedSettings(outcome).selected_model, "");
  assert.ok(
    outcome.events.some((line) => line.startsWith("app started again")),
  );
});

test("a failed download selects nothing, and the second start goes on", () => {
  const outcome = flowOf({ model_url: MODEL_URL, model: "fails" });
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(
    outcome.events.includes("model download failed: HTTP Error 404: Not Found"),
    outcome.out,
  );
  assert.ok(!outcome.calls.some((call) => call.run?.includes("--list-models")));
  assert.equal(storedSettings(outcome).selected_model, "");
  assert.ok(
    outcome.events.some((line) => line.startsWith("app started again")),
  );
});

test("without a model's address nothing is downloaded and nothing selected", () => {
  const outcome = flowOf();
  assert.equal(outcome.code, 0, outcome.out);
  assert.ok(!outcome.calls.some((call) => call.download));
  assert.ok(!outcome.calls.some((call) => call.run?.includes("--list-models")));
  assert.ok(!outcome.events.some((line) => line.startsWith("model ")));
  assert.equal(storedSettings(outcome).selected_model, "");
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
