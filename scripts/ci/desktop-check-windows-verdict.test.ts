// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/desktop-check-windows-verdict.test.ts
//
// scripts/ci/desktop-check-windows-verdict.py against folders made up here,
// each as scripts/ci/desktop-check-windows.py leaves it after it installed
// the app on a Windows desktop and started it: the events with their times,
// what --version printed, the app's log, the windows on the desktop and the
// screen's pictures. No app, no installer and no Windows runs; the pictures
// are drawn here.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { deflateSync } from "node:zlib";

const SCRIPT = resolve(import.meta.dir, "desktop-check-windows-verdict.py");
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const PROGRAM =
  "C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere\\danywhere.exe";

const WIDTH = 640;
const HEIGHT = 400;

type Rect = { left: number; top: number; right: number; bottom: number };
type Window = Rect & {
  pid: number;
  program: string;
  title: string;
  app: boolean;
  visible?: boolean;
  cloaked?: boolean;
  minimized?: boolean;
  foreground?: boolean;
  inside?: Rect;
};

/** The app's window as an installation shows it: 400x260, in front. */
const APP_WINDOW: Window = {
  pid: 4242,
  program: "danywhere.exe",
  title: "DanyWhere",
  app: true,
  foreground: true,
  left: 100,
  top: 60,
  right: 500,
  bottom: 320,
  inside: { left: 104, top: 84, right: 496, bottom: 316 },
};
const TASKBAR: Window = {
  pid: 900,
  program: "explorer.exe",
  title: "",
  app: false,
  left: 0,
  top: 370,
  right: 640,
  bottom: 400,
};

/** What the folder tells. */
type Run = {
  installerCode?: number | null;
  program?: string | null;
  versionCommit?: string | null;
  logCommit?: string | null;
  alive?: boolean;
  /** The windows on the desktop, from the front to the back. */
  windows?: Window[];
  /** What the picture shows inside the app's window: its page, one colour,
   * or the desktop as before the start. */
  drawn?: "page" | "blank" | "nothing";
  without?: "events" | "version" | "log" | "windows" | "picture" | "before";
  /** The second start, after the setup was marked as finished: what the app's
   * log of that start says, or that the flow left the start out. */
  second?:
    | "registers"
    | "left out"
    | "no log"
    | "onboarding"
    | "microphone"
    | "silent"
    | "fails one"
    | "falls back"
    | "input fails"
    | "unfinished"
    | "names none"
    | "dies";
  /** The flow's key press at the second start: Windows took it and the app
   * heard it, the app heard nothing, Windows took none of it, or the flow
   * pressed no key. */
  keys?: "heard" | "unheard" | "refused" | "not pressed";
};

// The app's log names the milliseconds too, since 36e6ef900 (2026-12-12).
const AT = "[2026-12-09][04:01:00.125]";
const REGISTERING = `${AT}[danywhere_core::shortcut_startup][INFO] Registering the shortcuts at the start: the setup is complete and the permissions are there`;
const REGISTERED = [
  `${AT}[danywhere_app_lib::shortcut::handy_keys][DEBUG] Registered handy-keys shortcut: paste_last -> Hotkey { modifiers: CTRL | SHIFT, key: Some(V) }`,
  `${AT}[danywhere_app_lib::shortcut::handy_keys][DEBUG] Registered handy-keys shortcut: transcribe -> Hotkey { modifiers: CTRL, key: Some(Space) }`,
  `${AT}[danywhere_app_lib::shortcut::handy_keys][DEBUG] Registered handy-keys shortcut: start_1795300000001 -> Hotkey { modifiers: CTRL | SHIFT, key: Some(Space) } (tap-through, hold time 300ms)`,
];
const INITIALIZED = [
  `${AT}[danywhere_app_lib::shortcut::handy_keys][INFO] handy-keys shortcuts initialized`,
  `${AT}[danywhere_app_lib::shortcut::lifecycle][INFO] Shortcuts initialized successfully`,
];

const HEARD = [
  `${AT}[danywhere_app_lib::shortcut::handy_keys][DEBUG] handy-keys event: binding=start_key:start, hotkey=ctrl+space, state=Pressed`,
  `${AT}[danywhere_app_lib::shortcut::handy_keys][DEBUG] handy-keys event: binding=start_key:start, hotkey=ctrl+space, state=Released`,
];

/** What the app's log holds of its second start. */
function secondLog(
  second: NonNullable<Run["second"]>,
  keys: Run["keys"],
): string[] {
  const start = [
    `${AT}[danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit ${COMMIT})`,
    `${AT}[danywhere_app_lib::tray][DEBUG] tray apply: icon=resources/tray_idle_dark.png menu=rebuilt busy=false took=1.2ms`,
  ];
  const not = (why: string) =>
    `${AT}[danywhere_core::shortcut_startup][INFO] Not registering the shortcuts at the start: ${why}; the main window's page registers them`;
  switch (second) {
    case "onboarding":
      return [...start, not("onboarding isn't finished")];
    case "microphone":
      return [...start, not("the microphone isn't allowed")];
    case "silent":
      return start;
    case "fails one":
      return [
        ...start,
        REGISTERING,
        REGISTERED[1],
        `${AT}[danywhere_app_lib::shortcut::lifecycle][ERROR] Failed to register handy-keys shortcut paste_last during init: Failed to register hotkey: the combination is taken`,
        ...INITIALIZED,
      ];
    case "falls back":
      return [
        ...start,
        REGISTERING,
        `${AT}[danywhere_app_lib::shortcut::lifecycle][ERROR] Failed to initialize handy-keys shortcuts: no keyboard hook`,
        `${AT}[danywhere_app_lib::shortcut::lifecycle][WARN] Falling back to Tauri global shortcut implementation and saving fallback to settings`,
        INITIALIZED[1],
      ];
    case "input fails":
      return [
        ...start,
        REGISTERING,
        `${AT}[danywhere_core::shortcut_startup][WARN] Preparing the simulated key presses at the start failed: no input`,
        ...REGISTERED,
        ...INITIALIZED,
      ];
    case "unfinished":
      return [...start, REGISTERING, ...REGISTERED];
    case "names none":
      return [...start, REGISTERING, ...INITIALIZED];
    default:
      return [
        ...start,
        REGISTERING,
        ...REGISTERED,
        ...INITIALIZED,
        ...(keys === undefined || keys === "heard" ? HEARD : []),
      ];
  }
}

const sandboxes: string[] = [];

function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(Bun.hash.crc32(body) >>> 0);
  return Buffer.concat([length, body, crc]);
}

/** A PNG as the check's own writer makes it: 8 bit RGB, no filter. */
function png(pixels: Buffer): Buffer {
  const row = WIDTH * 3;
  const rows = Buffer.alloc((row + 1) * HEIGHT);
  for (let y = 0; y < HEIGHT; y++) {
    pixels.copy(rows, y * (row + 1) + 1, y * row, (y + 1) * row);
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(WIDTH, 0);
  head.writeUInt32BE(HEIGHT, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", head),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** The desktop without the app: one colour and the taskbar. */
function desktop(): Buffer {
  const pixels = Buffer.alloc(WIDTH * HEIGHT * 3, 0x20);
  for (let y = 370; y < HEIGHT; y++) {
    pixels.fill(0x50, y * WIDTH * 3, (y + 1) * WIDTH * 3);
  }
  return pixels;
}

/** The desktop with the app's window on it. */
function withWindow(window: Window, drawn: Run["drawn"]): Buffer {
  const pixels = desktop();
  if (drawn === "nothing") return pixels;
  const inside = window.inside ?? window;
  for (
    let y = Math.max(0, window.top);
    y < Math.min(HEIGHT, window.bottom);
    y++
  ) {
    for (
      let x = Math.max(0, window.left);
      x < Math.min(WIDTH, window.right);
      x++
    ) {
      const within =
        x >= inside.left &&
        x < inside.right &&
        y >= inside.top &&
        y < inside.bottom;
      let colour = [0xf0, 0xf0, 0xf0];
      if (!within) {
        // The title bar and the frame, with a title in many shades.
        colour = [0xff, 0xff, (x * 7) % 256];
      } else if (drawn === "page" && x % 4 !== 0) {
        colour = [x % 256, y % 256, (x + y) % 256];
      }
      pixels.set(colour, (y * WIDTH + x) * 3);
    }
  }
  return pixels;
}

function stamp(second: number): string {
  const whole = Math.floor(second);
  const ms = String(Math.round((second - whole) * 1000)).padStart(3, "0");
  const clock = new Date(Date.UTC(2026, 11, 9, 4, 0, whole)).toISOString();
  return `${clock.slice(0, 10)} ${clock.slice(11, 19)}.${ms}`;
}

function folderOf(run: Run = {}): string {
  const dir = mkdtempSync(join(tmpdir(), "desktop-check-windows-verdict-"));
  sandboxes.push(dir);
  const installerCode = run.installerCode === undefined ? 0 : run.installerCode;
  const program = run.program === undefined ? PROGRAM : run.program;
  const versionCommit =
    run.versionCommit === undefined ? COMMIT : run.versionCommit;
  const logCommit = run.logCommit === undefined ? COMMIT : run.logCommit;
  const windows = run.windows ?? [APP_WINDOW, TASKBAR];
  const second = run.second ?? "registers";

  const events = [
    `${stamp(1)} installer started`,
    installerCode === null
      ? `${stamp(601)} installer ended: none within 600 s`
      : `${stamp(40)} installer ended: ${installerCode}`,
    `${stamp(40.2)} installed program: ${program ?? "none"}`,
    `${stamp(41)} app started: pid 4242`,
    `${stamp(44)} window seen`,
    `${stamp(57)} app alive at the end: ${run.alive === false ? "no" : "yes"}`,
    `${stamp(57.5)} app log: danywhere.log`,
    `${stamp(58)} app ended`,
    ...(second === "left out"
      ? [`${stamp(58.1)} second start left out: the app left no settings file`]
      : [
          `${stamp(58.1)} setup marked as finished`,
          `${stamp(58.2)} app started again: pid 4343`,
          `${stamp(59)} second start: window seen`,
          ...(run.keys === "not pressed"
            ? []
            : [
                `${stamp(66)} pressed ctrl+space: ${run.keys === "refused" ? 0 : 4} of 4 key events taken`,
                `${stamp(68)} pressed escape: 2 of 2 key events taken`,
              ]),
          `${stamp(69)} app alive at the end of the second start: ${second === "dies" ? "no" : "yes"}`,
          `${stamp(69.2)} app log of the second start: danywhere.log`,
          `${stamp(69.5)} app ended again`,
        ]),
  ];
  if (second !== "left out" && second !== "no log") {
    mkdirSync(join(dir, "second-start"));
    writeFileSync(
      join(dir, "second-start", "danywhere.log"),
      secondLog(second, run.keys).join("\n") + "\n",
    );
  }
  if (run.without !== "events") {
    writeFileSync(join(dir, "events.log"), events.join("\n") + "\n");
  }
  if (run.without !== "version") {
    writeFileSync(
      join(dir, "version.txt"),
      versionCommit === null
        ? "danywhere 0.9.5\n"
        : `danywhere 0.9.5 (commit ${versionCommit})\n`,
    );
  }
  if (run.without !== "log") {
    const lines = [
      "[2026-12-09][04:00:41.041][danywhere_app_lib][INFO] Settings: no file yet, the factory settings apply",
      logCommit === null
        ? "[2026-12-09][04:00:41.041][danywhere_app_lib][INFO] DanyWhere started"
        : `[2026-12-09][04:00:41.041][danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit ${logCommit})`,
      "[2026-12-09][04:00:42.042][danywhere_app_lib::shortcut][INFO] handy-keys shortcuts initialized",
    ];
    writeFileSync(join(dir, "danywhere.log"), lines.join("\n") + "\n");
  }
  const taken = "window-3_12040ms.png";
  if (run.without !== "windows") {
    writeFileSync(
      join(dir, "windows.json"),
      JSON.stringify(
        {
          screen: { width: WIDTH, height: HEIGHT },
          app: { pid: 4242, program: program ?? "" },
          taken,
          windows: windows.map((window, index) => ({
            handle: 65536 + index,
            class: window.app ? "Tauri Window" : "Shell_TrayWnd",
            visible: true,
            cloaked: false,
            minimized: false,
            foreground: false,
            ...window,
          })),
        },
        null,
        2,
      ),
    );
  }
  mkdirSync(join(dir, "shots"));
  if (run.without !== "before") {
    writeFileSync(join(dir, "shots", "before.png"), png(desktop()));
  }
  if (run.without !== "picture") {
    const app = windows.find((window) => window.app);
    writeFileSync(
      join(dir, "shots", taken),
      png(app ? withWindow(app, run.drawn ?? "page") : desktop()),
    );
  }
  return dir;
}

type Verdict = { code: number | null; out: string; lines: Map<string, string> };

function verdictOf(dir: string, ...more: string[]): Verdict {
  const run = spawnSync(
    "python3",
    [SCRIPT, dir, "--commit", COMMIT, "--label", "case", ...more],
    { encoding: "utf8" },
  );
  const out = `${run.stdout}${run.stderr}`;
  const lines = new Map<string, string>();
  for (const line of run.stdout.split("\n")) {
    const found = /^case: ([a-z ]+): (.*)$/.exec(line);
    if (found) lines.set(found[1], found[2]);
  }
  return { code: run.status, out, lines };
}

/** The verdict of a folder in which exactly these checks failed. */
function failing(run: Run, ...checks: string[]): Verdict {
  const verdict = verdictOf(folderOf(run));
  assert.equal(verdict.code, 1, verdict.out);
  assert.doesNotMatch(verdict.out, /Traceback/, verdict.out);
  for (const name of [
    "install",
    "app",
    "window",
    "screen",
    "shortcuts",
    "keys",
  ]) {
    const line = verdict.lines.get(name) ?? "";
    assert.equal(
      line.startsWith("FAILED: "),
      checks.includes(name),
      `${name}: ${line}\n${verdict.out}`,
    );
  }
  assert.match(
    verdict.out,
    new RegExp(`case: VERDICT FAILED: ${checks.length} of 6 checks`),
  );
  return verdict;
}

const tests: Array<[string, () => void]> = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("an installed app with its window passes, and says what it found", () => {
  const verdict = verdictOf(folderOf());
  assert.equal(verdict.code, 0, verdict.out);
  assert.match(verdict.out, /case: VERDICT passed/);
  assert.match(
    verdict.lines.get("install") ?? "",
    /^passed: the installer ended with 0 after 39 s; the program is C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere\\danywhere\.exe$/,
  );
  assert.match(
    verdict.lines.get("app") ?? "",
    /^passed: DanyWhere 0\.9\.5 \(commit 0123456789ab\), by --version and by the log; alive at the end$/,
  );
  assert.match(
    verdict.lines.get("window") ?? "",
    /^passed: "DanyWhere", 400x260 at 100,60, in front$/,
  );
  assert.match(
    verdict.lines.get("screen") ?? "",
    /^passed: window-3_12040ms\.png shows \d+ colours inside the window, \d+% of it other than before the start$/,
  );
  assert.equal(
    verdict.lines.get("shortcuts"),
    "passed: the app registered 3 at its second start, by its log: paste_last, transcribe, start_1795300000001; no line of a failure; alive at the end",
  );
});

test("the verdict says which key each registered shortcut has, as the log names it", () => {
  const verdict = verdictOf(folderOf());
  assert.match(
    verdict.out,
    /^case: shortcut: paste_last -> Hotkey \{ modifiers: CTRL \| SHIFT, key: Some\(V\) \}$/m,
  );
  assert.match(
    verdict.out,
    /^case: shortcut: start_1795300000001 -> Hotkey \{ modifiers: CTRL \| SHIFT, key: Some\(Space\) \} \(tap-through, hold time 300ms\)$/m,
  );
  assert.equal(verdict.out.match(/^case: shortcut: /gm)?.length, 3);
});

test("a second start the flow left out fails the shortcuts, with the flow's reason", () => {
  const verdict = failing({ second: "left out" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the app was not started a second time: the app left no settings file$/,
  );
});

test("a second start without a log fails the shortcuts", () => {
  const verdict = failing({ second: "no log" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the folder has no second-start\/danywhere\.log/,
  );
});

test("an app that leaves the shortcuts to its page fails, with the app's reason", () => {
  for (const [second, why] of [
    ["onboarding", "onboarding isn't finished"],
    ["microphone", "the microphone isn't allowed"],
  ] as const) {
    const verdict = failing({ second }, "shortcuts", "keys");
    assert.equal(
      verdict.lines.get("shortcuts"),
      `FAILED: the app did not register its shortcuts at the second start: ${why}`,
    );
  }
});

test("a log that says nothing about the shortcuts fails", () => {
  const verdict = failing({ second: "silent" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the log of the second start says nothing about the shortcuts$/,
  );
});

test("a shortcut the app could not register fails, and the line is named", () => {
  const verdict = failing({ second: "fails one" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the log of the second start has 1 line of a failure: Failed to register handy-keys shortcut paste_last during init: Failed to register hotkey: the combination is taken$/,
  );
});

test("a fall back to the other way of registering fails", () => {
  const verdict = failing({ second: "falls back" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the log of the second start has 2 lines of a failure: Failed to initialize handy-keys shortcuts: no keyboard hook$/,
  );
});

test("key presses the app could not prepare fail the shortcuts", () => {
  const verdict = failing({ second: "input fails" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /has 1 line of a failure: Preparing the simulated key presses at the start failed: no input$/,
  );
});

test("a registration the log does not see end fails", () => {
  const verdict = failing({ second: "unfinished" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the app began to register its shortcuts, and its log does not say that it ended$/,
  );
});

test("a registration that names no shortcut fails", () => {
  const verdict = failing({ second: "names none" }, "shortcuts", "keys");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the app says that it registered its shortcuts, and its log names none$/,
  );
});

test("an app that did not live to the end of its second start fails the shortcuts", () => {
  const verdict = failing({ second: "dies" }, "shortcuts");
  assert.match(
    verdict.lines.get("shortcuts") ?? "",
    /^FAILED: the app registered 3 at its second start and was not alive at the end of it$/,
  );
});

test("the commit may be given short", () => {
  const verdict = verdictOf(folderOf(), "--commit", COMMIT.slice(0, 12));
  assert.equal(verdict.code, 0, verdict.out);
  assert.match(verdict.out, /case: VERDICT passed/);
});

test("an installer that ended with an error fails the installation", () => {
  const verdict = failing({ installerCode: 3 }, "install");
  assert.match(verdict.lines.get("install") ?? "", /ended with 3/);
});

test("an installer that did not end fails the installation", () => {
  const verdict = failing({ installerCode: null }, "install");
  assert.match(verdict.lines.get("install") ?? "", /none within 600 s/);
});

test("an installation without the program fails", () => {
  const verdict = failing(
    { program: null, without: "version" },
    "install",
    "app",
  );
  assert.match(verdict.lines.get("install") ?? "", /left no program/);
});

test("--version naming another commit fails the app", () => {
  const verdict = failing({ versionCommit: "f".repeat(40) }, "app");
  assert.match(
    verdict.lines.get("app") ?? "",
    /--version names commit ffffffffffff, and 0123456789ab is asked for/,
  );
});

test("--version naming no commit fails the app", () => {
  failing({ versionCommit: null }, "app");
});

test("a log naming another commit fails the app", () => {
  const verdict = failing({ logCommit: "e".repeat(40) }, "app");
  assert.match(
    verdict.lines.get("app") ?? "",
    /the log names commit eeeeeeeeeeee/,
  );
});

test("a log naming no version fails the app", () => {
  failing({ logCommit: null }, "app");
});

test("an app that did not live to the end fails", () => {
  const verdict = failing({ alive: false }, "app");
  assert.match(verdict.lines.get("app") ?? "", /not alive at the end/);
});

test("a desktop without a window of the app fails, and names what is there", () => {
  const dialog: Window = {
    pid: 77,
    program: "SystemSettings.exe",
    title: "Privacy settings",
    app: false,
    left: 50,
    top: 50,
    right: 450,
    bottom: 350,
  };
  const verdict = failing({ windows: [dialog, TASKBAR] }, "window", "screen");
  assert.match(
    verdict.lines.get("window") ?? "",
    /no window of the app among the 2 on the desktop: "Privacy settings" of SystemSettings\.exe/,
  );
});

test("a window too small to be the app's fails", () => {
  const verdict = failing(
    {
      windows: [
        { ...APP_WINDOW, right: 260, bottom: 100, inside: undefined },
        TASKBAR,
      ],
    },
    "window",
    "screen",
  );
  assert.match(verdict.lines.get("window") ?? "", /160x40/);
});

test("a hidden, a cloaked or a minimized window is no window", () => {
  for (const flag of [
    { visible: false },
    { cloaked: true },
    { minimized: true },
  ]) {
    failing(
      { windows: [{ ...APP_WINDOW, ...flag }, TASKBAR] },
      "window",
      "screen",
    );
  }
});

test("a window beside the screen fails", () => {
  const moved = {
    ...APP_WINDOW,
    left: 600,
    right: 1000,
    inside: { left: 604, top: 84, right: 996, bottom: 316 },
  };
  const verdict = failing({ windows: [moved, TASKBAR] }, "window", "screen");
  assert.match(verdict.lines.get("window") ?? "", /on the screen/);
});

test("a window that is not in front passes, and says who is", () => {
  const editor: Window = {
    pid: 60,
    program: "notepad.exe",
    title: "Untitled - Notepad",
    app: false,
    foreground: true,
    left: 520,
    top: 20,
    right: 630,
    bottom: 120,
  };
  const verdict = verdictOf(
    folderOf({
      windows: [editor, { ...APP_WINDOW, foreground: false }, TASKBAR],
    }),
  );
  assert.equal(verdict.code, 0, verdict.out);
  assert.match(
    verdict.lines.get("window") ?? "",
    /not in front: "Untitled - Notepad" of notepad\.exe is$/,
  );
});

test("a window with nothing drawn in it fails the screen", () => {
  const verdict = failing({ drawn: "blank" }, "screen");
  assert.match(verdict.lines.get("screen") ?? "", /only 1 colour/);
});

test("a picture that shows the desktop as before fails the screen", () => {
  failing({ drawn: "nothing" }, "screen");
});

test("another window over the app's fails the screen", () => {
  const dialog: Window = {
    pid: 77,
    program: "SystemSettings.exe",
    title: "Privacy settings",
    app: false,
    left: 50,
    top: 50,
    right: 450,
    bottom: 350,
  };
  const verdict = failing({ windows: [dialog, APP_WINDOW, TASKBAR] }, "screen");
  assert.match(
    verdict.lines.get("screen") ?? "",
    /"Privacy settings" of SystemSettings\.exe lies over \d+% of the window/,
  );
});

test("a cloaked window over the app's, or one behind it, covers nothing", () => {
  const ghost: Window = {
    pid: 78,
    program: "TextInputHost.exe",
    title: "Windows Input Experience",
    app: false,
    cloaked: true,
    left: 0,
    top: 0,
    right: 640,
    bottom: 400,
  };
  const behind: Window = { ...ghost, cloaked: false, title: "Program Manager" };
  const verdict = verdictOf(
    folderOf({ windows: [ghost, APP_WINDOW, behind, TASKBAR] }),
  );
  assert.equal(verdict.code, 0, verdict.out);
  assert.match(verdict.out, /case: VERDICT passed/);
});

test("a window that covers only an edge does not fail the screen", () => {
  const taskbarInFront = { ...TASKBAR, top: 310 };
  const verdict = verdictOf(
    folderOf({ windows: [taskbarInFront, APP_WINDOW] }),
  );
  assert.equal(verdict.code, 0, verdict.out);
  assert.match(verdict.out, /case: VERDICT passed/);
});

test("a missing picture fails the screen", () => {
  failing({ without: "picture" }, "screen");
  failing({ without: "before" }, "screen");
});

test("a folder without the events fails what needs them, without a traceback", () => {
  failing({ without: "events" }, "install", "app", "shortcuts", "keys");
});

test("a folder without the log or --version's output fails the app", () => {
  failing({ without: "log" }, "app");
  failing({ without: "version" }, "app");
});

test("a folder without the windows fails window and screen", () => {
  failing({ without: "windows" }, "window", "screen");
});

test("a key press that reached the app passes, with each key event its log names", () => {
  const verdict = verdictOf(folderOf());
  assert.equal(verdict.code, 0, verdict.out);
  assert.equal(
    verdict.lines.get("keys"),
    "passed: Windows took 4 of 4 key events of ctrl+space, and the app's log names 2: start_key:start Pressed, start_key:start Released",
  );
  assert.match(
    verdict.out,
    /^case: key: start_key:start \(ctrl\+space\) Released$/m,
  );
});

test("a key press the app's log does not name fails", () => {
  const verdict = failing({ keys: "unheard" }, "keys");
  assert.equal(
    verdict.lines.get("keys"),
    "FAILED: Windows took 4 of 4 key events of ctrl+space, and the app's log of the second start names no key event",
  );
});

test("a key press Windows did not take fails, and says so", () => {
  const verdict = failing({ keys: "refused" }, "keys");
  assert.match(
    verdict.lines.get("keys") ?? "",
    /^FAILED: Windows took 0 of 4 key events of ctrl\+space: /,
  );
});

test("a second start at which the flow pressed no key fails the keys", () => {
  const verdict = failing({ keys: "not pressed" }, "keys");
  assert.equal(
    verdict.lines.get("keys"),
    "FAILED: the flow pressed no key at the second start",
  );
});

test("a picture that is no PNG fails the screen, without a traceback", () => {
  const dir = folderOf();
  writeFileSync(join(dir, "shots", "window-3_12040ms.png"), "not a picture");
  const verdict = verdictOf(dir);
  assert.equal(verdict.code, 1, verdict.out);
  assert.doesNotMatch(verdict.out, /Traceback/);
  assert.match(verdict.lines.get("screen") ?? "", /^FAILED: /);
});

test("windows.json that is no JSON fails window and screen, without a traceback", () => {
  const dir = folderOf();
  unlinkSync(join(dir, "windows.json"));
  writeFileSync(join(dir, "windows.json"), "{ not json");
  const verdict = verdictOf(dir);
  assert.equal(verdict.code, 1, verdict.out);
  assert.doesNotMatch(verdict.out, /Traceback/);
  assert.match(verdict.lines.get("window") ?? "", /^FAILED: /);
  assert.match(verdict.lines.get("screen") ?? "", /^FAILED: /);
});

test("the log of a release from before the milliseconds is read too", () => {
  const dir = folderOf();
  for (const log of ["danywhere.log", "second-start/danywhere.log"]) {
    const path = join(dir, log);
    writeFileSync(
      path,
      readFileSync(path, "utf8").replace(/(:\d{2})\.\d{3}\]/g, "$1]"),
    );
  }
  const verdict = verdictOf(dir);
  assert.equal(verdict.code, 0, verdict.out);
});

test("wrong use", () => {
  const missing = spawnSync("python3", [SCRIPT], { encoding: "utf8" });
  assert.equal(missing.status, 2);
  assert.equal(verdictOf(join(folderOf(), "nowhere")).code, 2);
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
    `desktop-check-windows-verdict: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`desktop-check-windows-verdict: all ${tests.length} checks passed`);
