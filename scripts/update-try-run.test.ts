// Standalone check of scripts/update-try-run.ts: what it decides without an
// app (the cells of each kind, the version read, the door's lines, what is
// left behind, the settings kept, the summary) and its side of the door
// against a stand-in that answers as the app's door does. Run with:
//   bun scripts/update-try-run.test.ts
import assert from "node:assert";
import { spawn, spawnSync } from "child_process";
import {
  appendFileSync,
  chmodSync,
  writeFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "fs";
import { tmpdir } from "os";
import { join } from "path";
import {
  asksForPassword,
  CELLS,
  cellsFor,
  cameBack,
  Door,
  doorLines,
  endOfCell,
  heldAtStart,
  Failed,
  KINDS,
  installerRuns,
  manufacturerOf,
  msiInstallDir,
  msiProgram,
  startProgram,
  leftovers,
  settingsKept,
  tailOf,
  updaterFolders,
  summary,
  versionIn,
  versionOfPackage,
  whyNotUpdated,
  cargoVersion,
  isDanyWhere,
  killAll,
  msiexecCommand,
  progressTo,
  sh,
  annotation,
  Annotations,
  logText,
  restartAskedIn,
  waitingForRestartIn,
  appLogDir,
  endBy,
  reportAtDeadline,
  type DoorLine,
} from "./update-try-run";

let passed = 0;
const check = async (name: string, body: () => Promise<void> | void) => {
  await body();
  passed += 1;
  console.log(`ok - ${name}`);
};

await check("every kind runs the table's four columns and the failures", () => {
  for (const kind of KINDS) {
    const { cells } = cellsFor(kind, { smallCache: false, released: false });
    for (const cell of [
      "now",
      "at_quit",
      "next_start",
      "cut_off_again",
      "bad_signature",
      "missing",
      "withdrawn",
      "during_work",
      "stalled",
    ] as const) {
      assert.ok(cells.includes(cell), `${kind} lacks ${cell}`);
    }
  }
});

await check(
  "macOS's own Quit only for the app, a full disk only on Linux",
  () => {
    const app = cellsFor("app", { smallCache: true, released: true });
    assert.ok(app.cells.includes("at_terminate"));
    assert.ok(app.cells.includes("at_apple_event"));
    assert.ok(!app.cells.includes("disk_full"));
    const nsis = cellsFor("nsis", { smallCache: true, released: true });
    assert.ok(!nsis.cells.includes("at_terminate"));
    assert.ok(nsis.skipped.some((s) => s.cell === "at_terminate"));
    assert.ok(
      cellsFor("appimage", {
        smallCache: true,
        released: false,
      }).cells.includes("disk_full"),
    );
    const noTmpfs = cellsFor("deb", { smallCache: false, released: false });
    assert.ok(
      noTmpfs.skipped.some(
        (s) => s.cell === "disk_full" && /--small-cache/.test(s.why),
      ),
    );
  },
);

await check("every cell is either run or said why not", () => {
  for (const kind of KINDS) {
    for (const smallCache of [false, true]) {
      for (const released of [false, true]) {
        const { cells, skipped } = cellsFor(kind, { smallCache, released });
        assert.equal(cells.length + skipped.length, CELLS.length, kind);
        assert.equal(
          new Set([...cells, ...skipped.map((s) => s.cell)]).size,
          CELLS.length,
        );
      }
    }
  }
  assert.ok(
    cellsFor("nsis", { smallCache: false, released: true }).cells.includes(
      "from_released",
    ),
  );
  assert.ok(
    !cellsFor("nsis", { smallCache: false, released: false }).cells.includes(
      "from_released",
    ),
  );
});

await check(
  "the release counts as replaced when its program says another build, whatever Cargo's version",
  () => {
    const release =
      "danywhere 0.11.0 (commit 1111111111111111111111111111111111111111)\n";
    // The try-out's own build names Cargo's version, the release's, with
    // the run's commit (the fourth run read it as "is 0.11.0").
    assert.equal(
      whyNotUpdated(
        release,
        "danywhere 0.11.0 (commit 2222222222222222222222222222222222222222)\n",
        "0.99.0",
      ),
      null,
    );
    // A build whose Cargo version is the new one.
    assert.equal(
      whyNotUpdated(release, "danywhere 0.99.0 (commit 3)\n", "0.99.0"),
      null,
    );
    // The release still there.
    assert.match(
      whyNotUpdated(release, release, "0.99.0") ?? "",
      /still the release/,
    );
    // No program, or one that says no version.
    assert.match(whyNotUpdated(release, "", "0.99.0") ?? "", /no version/);
    // Another release, neither the one before nor the new one.
    assert.match(
      whyNotUpdated(release, "danywhere 0.10.1 (commit 4)\n", "0.99.0") ?? "",
      /is 0\.10\.1/,
    );
  },
);

await check(
  "from an older release the try-out's build says the checkout's Cargo version and counts as replaced",
  () => {
    const release =
      "danywhere 0.10.1 (commit 1111111111111111111111111111111111111111)\n";
    // The fifth run read the update from 0.10.1 as "is 0.11.0": the newer
    // build names the checkout's Cargo version, which is no release's here.
    assert.equal(
      whyNotUpdated(
        release,
        `danywhere ${cargoVersion()} (commit 2222222222222222222222222222222222222222)\n`,
        "0.99.0",
      ),
      null,
    );
    // A version that is neither the release's, the new one nor the
    // checkout's is no program of this run.
    assert.match(
      whyNotUpdated(release, "danywhere 0.10.2 (commit 3)\n", "0.99.0") ?? "",
      /is 0\.10\.2/,
    );
    assert.match(cargoVersion(), /^\d+\.\d+\.\d+/);
  },
);

await check("only the deb asks for the password at a start", () => {
  assert.deepEqual(KINDS.filter(asksForPassword), ["deb"]);
});

await check(
  "the version comes from --version, with or without the commit",
  () => {
    assert.equal(versionIn("danywhere 0.99.0 (commit abc1234)\n"), "0.99.0");
    assert.equal(versionIn("danywhere 0.11.0\n"), "0.11.0");
    assert.equal(
      versionIn("some log line\ndanywhere 0.98.0-try.1 (commit x)"),
      "0.98.0-try.1",
    );
    assert.equal(versionIn(""), null);
    assert.equal(versionIn("DanyWhere is starting"), null);
  },
);

await check("the version comes from a package's name, for every kind", () => {
  const cases: [string, string | null][] = [
    ["/tmp/old/DanyWhere_0.98.0_amd64.AppImage", "0.98.0"],
    ["DanyWhere_0.98.0_amd64.deb", "0.98.0"],
    ["DanyWhere-0.98.0-1.x86_64.rpm", "0.98.0"],
    ["C:\\a\\DanyWhere_0.99.0_x64-setup.exe", "0.99.0"],
    ["DanyWhere_0.99.0_x64_en-US.msi", "0.99.0"],
    ["DanyWhere_0.11.0_aarch64.app.tar.gz", "0.11.0"],
    ["DanyWhere.app.tar.gz", null],
    ["Other_1.2.3_x64-setup.exe", null],
  ];
  for (const [file, version] of cases)
    assert.equal(versionOfPackage(file), version, file);
});

await check(
  "a door's line cut off at the end is left for the next read",
  () => {
    const text =
      '{"kind":"started","pid":1,"at_ms":2,"version":"0.98.0"}\n' +
      '{"kind":"load","pid":1,"at_ms":3,"load":{"state":"looking"}}\n' +
      '{"kind":"lo';
    const lines = doorLines(text);
    assert.equal(lines.length, 2);
    assert.equal(lines[1].load?.state, "looking");
  },
);

await check("what of an update is left behind, and what isn't", () => {
  const names = [
    "danywhere-0.99.0.update",
    "danywhere-0.99.0.wish.json",
    "danywhere-0.99.0.partial",
    "DanyWhere-0.99.0-updater-AbC123",
    "danywhere-0.99.0-updater-x",
    "DanyWhere_0.99.0_amd64.AppImage",
    "DanyWhere_0.99.0_x64-setup.exe",
    "DanyWhere.AppImage",
    "settings_store.json",
    "danywhere.log",
    "danywhere-update-try-abc",
  ];
  assert.deepEqual(leftovers(names), names.slice(0, 7));
});

await check("a cell leaves no update waiting for the next one", () => {
  // deb's next_start: the start after the crash asks for the password, so
  // 0.99.0 waits as loaded, its package and wish in the update folder.
  // cut_off_again starts on the same folders next; finding them, its start
  // shows 0.99.0 loaded and "load now" installs that whole package without
  // asking the server, which was to cut the download off.
  const root = mkdtempSync(join(tmpdir(), "update-try-cell-"));
  const updateDir = join(root, "cache", "update");
  const dataDir = join(root, "data");
  mkdirSync(updateDir, { recursive: true });
  mkdirSync(dataDir, { recursive: true });
  const left = [
    "danywhere-0.99.0.update",
    "danywhere-0.99.0.wish.json",
    "danywhere-0.99.0.partial",
  ];
  for (const name of [...left, "unrelated.txt"])
    writeFileSync(join(updateDir, name), "x");
  writeFileSync(join(dataDir, "update-try.json"), "{}");
  writeFileSync(join(dataDir, "settings_store.json"), "{}");
  const started: DoorLine = {
    kind: "started",
    pid: 4711,
    at_ms: 0,
    version: "0.98.0",
    update_dir: updateDir,
    data_dir: dataDir,
    load: {
      state: "loaded",
      version: "0.99.0",
      when: "at_quit",
      failed_before: null,
    },
  };
  endOfCell([started]);
  try {
    assert.deepEqual(readdirSync(updateDir).sort(), ["unrelated.txt"]);
    assert.deepEqual(readdirSync(dataDir), ["settings_store.json"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

await check(
  "a cell begins only where the older version holds no update",
  () => {
    const line = (load?: DoorLine["load"]): DoorLine => ({
      kind: "started",
      pid: 4711,
      at_ms: 0,
      version: "0.98.0",
      load,
    });
    assert.equal(heldAtStart(line({ state: "idle" })), null);
    assert.equal(heldAtStart(line()), null);
    const held = heldAtStart(
      line({ state: "loaded", version: "0.99.0", when: "at_quit" }),
    );
    assert.ok(held?.startsWith("0.98.0 started with an update waiting"), held!);
    assert.ok(held?.includes('"version":"0.99.0"'), held!);
    assert.ok(heldAtStart(line({ state: "failed", reason: "offline" })));
  },
);

await check("the settings are kept when every key stays, more may come", () => {
  const before = JSON.stringify({
    settings: { a: 1, update_checks_enabled: true },
  });
  const after = JSON.stringify({
    settings: { a: 2, update_checks_enabled: true, update_checks: "daily" },
  });
  assert.equal(settingsKept(before, after), null);
  assert.match(
    settingsKept(before, JSON.stringify({ settings: { a: 1 } }))!,
    /update_checks_enabled/,
  );
  assert.match(settingsKept(before, "{")!, /after don't read/);
  // A file without the wrapper reads as the settings themselves.
  assert.equal(settingsKept('{"a":1}', '{"a":1,"b":2}'), null);
});

await check(
  "the summary names every cell, its time, and why one was left out",
  () => {
    const text = summary(
      "nsis",
      [
        { cell: "now", ok: true, seconds: 61.4, said: ["0.99.0 runs"] },
        { cell: "missing", ok: false, seconds: 3, said: ["FAILED: a | b"] },
      ],
      [{ cell: "at_terminate", why: "macOS only" }],
    );
    assert.match(text, /\| now \| ✅ \| 61 s \| 0\.99\.0 runs \|/);
    assert.match(text, /\| missing \| ❌ \| 3 s \| FAILED: a \\\| b \|/);
    assert.match(text, /\| at_terminate \| – \| \| macOS only \|/);
  },
);

await check(
  "the door: a command goes in whole, the answer of its process comes back",
  async () => {
    const dir = mkdtempSync(join(tmpdir(), "update-try-run-test-"));
    try {
      const door = new Door(join(dir, "door"));
      const state = join(door.dir, "state.jsonl");
      // A stand-in for the app's door: takes each whole command, answers it
      // as pid 7, and once as another process that must not count.
      const standIn = setInterval(() => {
        const inbox = join(door.dir, "in");
        for (const name of readdirSync(inbox)
          .filter((n) => n.endsWith(".cmd"))
          .sort()) {
          const command = readFileSync(join(inbox, name), "utf8");
          rmSync(join(inbox, name));
          appendFileSync(
            state,
            JSON.stringify({
              kind: "done",
              pid: 8,
              at_ms: 1,
              command,
              ok: true,
            }) + "\n",
          );
          appendFileSync(
            state,
            JSON.stringify({
              kind: "done",
              pid: 7,
              at_ms: 2,
              command,
              ok: true,
              answer: "started: true",
            }) + "\n",
          );
          appendFileSync(
            state,
            JSON.stringify({
              kind: "load",
              pid: 7,
              at_ms: 3,
              load: { state: "loaded", when: "at_quit" },
            }) + "\n",
          );
        }
      }, 50);
      try {
        const answer = await door.send("load at_quit", 7);
        assert.equal(answer.pid, 7);
        assert.equal(answer.answer, "started: true");
        const loaded = await door.load(
          0,
          7,
          (l) => l.state === "loaded",
          "loaded",
          2000,
        );
        assert.equal(loaded.load?.when, "at_quit");
        // A second command gets its own answer, not the first one's.
        const second = await door.send("quit", 7);
        assert.equal(second.command, "quit");
        assert.ok(!existsSync(join(door.dir, "in", "0001.cmd")));
        await assert.rejects(
          door.started(0, "9.9.9", 300),
          /no start of 9\.9\.9 within/,
        );
      } finally {
        clearInterval(standIn);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);

await check(
  "a start says whether the version came back by itself, and from whom",
  () => {
    const line = (door?: string, parent_pid?: number) => ({
      kind: "started" as const,
      pid: 500,
      at_ms: 1,
      version: "0.99.0",
      door,
      parent_pid,
    });
    assert.equal(
      cameBack(line("kept_file"), { pid: 1, name: "launchd" }),
      "came back by itself (pid 500, parent launchd, pid 1), without our variables",
    );
    assert.equal(
      cameBack(line("variables"), { pid: 42, name: "msiexec.exe" }),
      "came back by itself (pid 500, parent msiexec.exe, pid 42), with our variables",
    );
    assert.equal(
      cameBack(line("variables"), { pid: 42, name: null }),
      "came back by itself (pid 500, parent pid 42, already ended), with our variables",
    );
    // A build from before the door kept its values says neither.
    assert.equal(
      cameBack(line(), null),
      "came back by itself (pid 500, parent not known)",
    );
  },
);

await check(
  "the updater's folders in the temporary folder are named with what they hold",
  () => {
    const listed = updaterFolders(
      ["DanyWhere-0.99.0-updater-fvtBBa", "other", "danywhere-0.99.0.update"],
      (name) => [{ name: `${name}.msi`, bytes: 3 * 1024 * 1024 }],
    );
    assert.deepEqual(listed, [
      "DanyWhere-0.99.0-updater-fvtBBa (DanyWhere-0.99.0-updater-fvtBBa.msi, 3.0 MB)",
    ]);
    assert.deepEqual(
      updaterFolders(["DanyWhere-0.99.0-updater-x"], () => []),
      ["DanyWhere-0.99.0-updater-x (empty)"],
    );
  },
);

await check("an installer still at work is told by its command line", () => {
  const lines = [
    "C:\\Windows\\System32\\msiexec.exe /i C:\\Users\\r\\AppData\\Local\\Temp\\DanyWhere-0.99.0-updater-abc\\DanyWhere_0.99.0_x64_en-US.msi /passive",
    "C:\\Users\\r\\AppData\\Local\\Temp\\DanyWhere-0.99.0-updater-def\\DanyWhere_0.99.0_x64-setup.exe /P /UPDATE",
    "C:\\Windows\\system32\\msiexec.exe /V",
    "C:\\Program Files\\DanyWhere\\danywhere.exe",
  ];
  assert.equal(installerRuns(lines), 2);
  assert.equal(installerRuns(lines.slice(2)), 0);
});

await check("the end of a program's output, on few lines", () => {
  assert.equal(tailOf("", 3), "(nothing)");
  assert.equal(tailOf("a\n\nb\nc\nd\n", 2), "c / d");
  assert.equal(tailOf("x".repeat(500), 1).length, 300);
});

// `reg query "HKCU\Software\yaccob\DanyWhere"` as Windows prints it.
const regAfterNsis = [
  "",
  "HKEY_CURRENT_USER\\Software\\yaccob\\DanyWhere",
  "    (Default)    REG_SZ    C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere",
  "    Installer Language    REG_SZ    1033",
  "",
].join("\r\n");
const regAfterMsi = [
  "",
  "HKEY_CURRENT_USER\\Software\\yaccob\\DanyWhere",
  "    (Default)    REG_SZ    C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere",
  "    InstallDir    REG_SZ    D:\\Apps\\DanyWhere\\",
  "    Start Menu Shortcut    REG_DWORD    0x1",
  "",
].join("\r\n");

await check(
  "the MSI installs where the registry says, as Tauri's WiX template reads it",
  () => {
    // Its own value wins over the one the NSIS installer left.
    assert.equal(msiInstallDir(regAfterMsi), "D:\\Apps\\DanyWhere\\");
    // Only NSIS's: the MSI takes the NSIS copy's folder.
    assert.equal(
      msiInstallDir(regAfterNsis),
      "C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere",
    );
    // No key, or an empty default value: Program Files.
    assert.equal(msiInstallDir(""), null);
    assert.equal(
      msiInstallDir(
        "HKEY_CURRENT_USER\\Software\\yaccob\\DanyWhere\r\n    (Default)    REG_SZ    \r\n",
      ),
      null,
    );
    assert.equal(
      msiProgram(regAfterNsis, "C:\\Program Files"),
      "C:\\Users\\runneradmin\\AppData\\Local\\DanyWhere\\danywhere.exe",
    );
    assert.equal(
      msiProgram(regAfterMsi, "C:\\Program Files"),
      "D:\\Apps\\DanyWhere\\danywhere.exe",
    );
    assert.equal(
      msiProgram("", "C:\\Program Files"),
      "C:\\Program Files\\DanyWhere\\danywhere.exe",
    );
  },
);

await check(
  "the manufacturer is the bundler's: the publisher, else the identifier's second part",
  () => {
    assert.equal(
      manufacturerOf({ identifier: "com.yaccob.danywhere" }),
      "yaccob",
    );
    assert.equal(
      manufacturerOf({
        identifier: "com.yaccob.danywhere",
        bundle: { publisher: "Someone" },
      }),
      "Someone",
    );
    const conf = JSON.parse(
      readFileSync(
        join(import.meta.dir, "..", "src-tauri", "tauri.conf.json"),
        "utf8",
      ),
    );
    assert.equal(manufacturerOf(conf), "yaccob");
  },
);

await check(
  "a program that isn't there fails its cell, not the whole run",
  async () => {
    const dir = mkdtempSync(join(tmpdir(), "update-try-start-"));
    try {
      const out = join(dir, "start.out");
      assert.throws(
        () => startProgram(join(dir, "missing", "danywhere.exe"), {}, out),
        (error: unknown) =>
          error instanceof Failed &&
          /isn't there/.test((error as Error).message),
      );
      // There but not startable: the spawn's error lands in its output
      // instead of ending this process.
      const notAProgram = join(dir, "not-a-program");
      writeFileSync(notAProgram, "just text");
      chmodSync(notAProgram, 0o644);
      startProgram(notAProgram, {}, out);
      await Bun.sleep(300);
      assert.match(readFileSync(out, "utf8"), /could not start/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);

await check(
  "only a process that still is DanyWhere is killed by its id",
  () => {
    // tasklist /FO CSV /NH, Windows
    assert.equal(
      isDanyWhere('"danywhere.exe","4312","Console","1","210,412 K"'),
      true,
    );
    // An id Windows gave to another process since: the runner's own, say.
    assert.equal(
      isDanyWhere('"Runner.Worker.exe","4312","Services","0","120,000 K"'),
      false,
    );
    assert.equal(
      isDanyWhere('"msiexec.exe","4312","Console","1","9,000 K"'),
      false,
    );
    assert.equal(
      isDanyWhere(
        "INFO: No tasks are running which match the specified criteria.",
      ),
      false,
    );
    assert.equal(isDanyWhere(""), false);
    // ps -o comm=, Linux and macOS
    assert.equal(isDanyWhere("danywhere"), true);
    assert.equal(
      isDanyWhere("/Users/runner/Apps/DanyWhere.app/Contents/MacOS/danywhere"),
      true,
    );
    assert.equal(isDanyWhere("danywhere-live-host"), false);
    assert.equal(
      isDanyWhere('"danywhere-live-host.exe","1","Console","1","1 K"'),
      false,
    );
  },
);

await check(
  "each command is in the progress file before it ends and with its end",
  () => {
    const dir = mkdtempSync(join(tmpdir(), "update-try-progress-"));
    try {
      const file = join(dir, "progress.log");
      progressTo(file);
      sh(
        [
          "bun",
          "-e",
          `require("fs").appendFileSync(${JSON.stringify(file)}, "inside\\n")`,
        ],
        { quiet: true },
      );
      progressTo(null);
      const lines = readFileSync(file, "utf8").trim().split("\n");
      assert.equal(lines.length, 3, lines.join("\n"));
      assert.match(lines[0], /^\d{2}:\d{2}:\d{2} \$ bun -e /);
      assert.equal(lines[1], "inside");
      assert.match(lines[2], /^\d{2}:\d{2}:\d{2} → 0 after \d+ s: bun$/);
    } finally {
      progressTo(null);
      rmSync(dir, { recursive: true, force: true });
    }
  },
);

// macOS's relauncher (relaunch.rs) watches the process LaunchServices
// started for 3 s and starts the program itself where it ended by then. A
// clean-up that ended the new version within those 3 s, by its id and by
// the program's name, left the relauncher, still a `/bin/sh` then, to start
// it a moment later: the next cell's older version handed its start to
// that one and ended without a word.
if (process.platform !== "win32") {
  await check(
    "a clean-up leaves no relauncher behind that starts the program after it",
    async () => {
      const dir = mkdtempSync(join(tmpdir(), "update-try-run-test-"));
      const name = `dwk${process.pid % 100_000}`;
      const names = { program: name, starters: [`${name}-relaunch`] };
      const running = () =>
        spawnSync("pgrep", ["-x", name], { encoding: "utf8" })
          .stdout.trim()
          .split("\n")
          .filter(Boolean);
      try {
        // A program of its own name (a copy of `sleep` may answer to its
        // own name only), as relaunch.rs's tests make it.
        writeFileSync(
          join(dir, "sleeps.c"),
          "#include <stdlib.h>\n#include <unistd.h>\nint main(int c, char **v) { sleep(c > 1 ? atoi(v[1]) : 0); return 0; }\n",
        );
        const made = spawnSync("cc", [
          "-o",
          join(dir, name),
          join(dir, "sleeps.c"),
        ]);
        assert.equal(made.status, 0, "a C compiler, cc");
        const program = join(dir, name);
        // The new version as LaunchServices started it, and the relauncher
        // watching it, which starts the program directly in a moment.
        const started = spawn(program, ["30"], {
          stdio: "ignore",
          detached: true,
        });
        spawn(
          "/bin/sh",
          ["-c", 'sleep 1; exec "$1" 30', names.starters[0], program],
          { stdio: "ignore", detached: true },
        ).unref();
        started.unref();
        await killAll([started.pid as number], names);
        await Bun.sleep(2500);
        assert.deepEqual(
          running(),
          [],
          "a process of the program's name runs after the clean-up",
        );
      } finally {
        spawnSync("pkill", ["-KILL", "-f", names.starters[0]]);
        spawnSync("pkill", ["-KILL", "-x", name]);
        rmSync(dir, { recursive: true, force: true });
      }
    },
  );
}

await check("an msiexec of the try-out writes its own log", () => {
  assert.deepEqual(
    msiexecCommand("C:\\p\\x.msi", "/qn", "C:\\o\\logs\\msiexec-1.log"),
    [
      "msiexec",
      "/i",
      "C:\\p\\x.msi",
      "/qn",
      "/norestart",
      "/l*v",
      "C:\\o\\logs\\msiexec-1.log",
    ],
  );
});

await check(
  "an annotation keeps its text on one line and its title apart",
  () => {
    assert.equal(
      annotation("notice", "update try-out: msi, now", "50% done\r\nnext"),
      "::notice title=update try-out%3A msi%2C now::50%25 done%0D%0Anext",
    );
  },
);

await check("annotations go out only on GitHub, ten of a level at most", () => {
  const written: string[] = [];
  const off = new Annotations(false, (line) => written.push(line));
  off.notice("t", "nothing on a computer of one's own");
  assert.deepEqual(written, []);
  const on = new Annotations(true, (line) => written.push(line));
  for (let i = 1; i <= 12; i++) on.notice("t", `cell ${i}`);
  on.error("t", "the end");
  assert.equal(written.length, 11);
  assert.equal(written[9], "::notice title=t::cell 10");
  assert.equal(written[10], "::error title=t::the end");
});

await check(
  "a log of Windows Installer that asked for a restart is told",
  () => {
    const ok = [
      "MSI (s) (A0:B4) [10:00:01:000]: Product: DanyWhere -- Installation completed successfully.",
      "MSI (c) (C8:D0) [10:00:02:000]: MainEngineThread is returning 0",
    ].join("\r\n");
    assert.equal(restartAskedIn(ok), null);
    for (const line of [
      "MSI (c) (C8:D0) [10:00:02:000]: MainEngineThread is returning 3010",
      "MSI (s) (A0:B4) [10:00:02:000]: MainEngineThread is returning 1641",
      "Info 1903.Scheduling reboot operation: Deleting file C:\\Program Files\\DanyWhere\\danywhere.exe. Must reboot to complete operation.",
      "MSI (s) (A0:B4) [10:00:01:000]: Windows Installer requires a system restart. Product Name: DanyWhere.",
      "Property(S): ReplacedInUseFiles = 1",
    ]) {
      assert.equal(restartAskedIn(`${ok}\r\n${line}\r\nMore`), line);
    }
  },
);

await check("a file only a restart puts in its place is told", () => {
  // Microsoft's texts of 1902 and 1903 ("Must reboot" in the logs of older
  // Windows, "Must restart" in today's list of messages).
  const moved =
    "Info 1902.Scheduling reboot operation: Renaming file C:\\Program Files\\DanyWhere\\TBM4E.tmp to C:\\Program Files\\DanyWhere\\danywhere.exe. Must reboot to complete operation.";
  const today =
    "Info 1902. Scheduling restart operation: Renaming file C:\\D\\a.tmp to C:\\D\\onnx.dll. Must restart to complete operation.";
  const old =
    "Info 1903.Scheduling reboot operation: Deleting file C:\\Config.Msi\\2841496c.rbf. Must reboot to complete operation.";
  const oldToday =
    "Info 1903. Scheduling restart operation: Deleting file C:\\Config.Msi\\2.rbf. Must restart to complete operation.";
  assert.deepEqual(waitingForRestartIn([old, moved, "x", today].join("\r\n")), [
    moved,
    today,
  ]);
  // The old file, moved out of the way, only waits to be deleted.
  assert.deepEqual(waitingForRestartIn(`${old}\n${oldToday}`), []);
  for (const line of [moved, today, old, oldToday])
    assert.equal(restartAskedIn(line), line);
});

await check("a log of Windows Installer is read in either encoding", () => {
  const line =
    "MSI (c) (C8:D0) [10:00:02:000]: MainEngineThread is returning 3010";
  const text = `=== Verbose logging started ===\r\n${line}\r\n`;
  const wide = Buffer.concat([
    Buffer.from([0xff, 0xfe]),
    Buffer.from(text, "utf16le"),
  ]);
  assert.equal(logText(wide), text);
  assert.equal(logText(Buffer.from(text)), text);
  assert.equal(restartAskedIn(logText(wide)), line);

  // The report at the deadline names it too.
  const out = mkdtempSync(join(tmpdir(), "update-try-wide-"));
  writeFileSync(join(out, "MSI1a2b.LOG"), wide);
  const report = reportAtDeadline(out, 1, { temp: [out], appLogs: null });
  assert.ok(report.includes(`asked for a restart: ${line}`), report);
  rmSync(out, { recursive: true, force: true });
});

await check("the app's log folder is Tauri's on each system", () => {
  assert.equal(
    appLogDir(
      "win32",
      { LOCALAPPDATA: "C:\\Users\\r\\AppData\\Local" },
      "C:\\Users\\r",
    ),
    "C:\\Users\\r\\AppData\\Local\\com.yaccob.danywhere\\logs",
  );
  assert.equal(
    appLogDir("darwin", {}, "/Users/r"),
    "/Users/r/Library/Logs/com.yaccob.danywhere",
  );
  assert.equal(
    appLogDir("linux", {}, "/home/r"),
    "/home/r/.local/share/com.yaccob.danywhere/logs",
  );
  assert.equal(
    appLogDir("linux", { XDG_DATA_HOME: "/d" }, "/home/r"),
    "/d/com.yaccob.danywhere/logs",
  );
});

await check("a command ends with the run's time limit", () => {
  endBy(Date.now() + 1000);
  const begun = Date.now();
  try {
    const done = sh(["sleep", "30"], { quiet: true });
    assert.notEqual(done.status, 0);
  } finally {
    endBy(null);
  }
  assert.ok(Date.now() - begun < 15_000, `${Date.now() - begun} ms`);
});

await check(
  "at the time limit the run keeps what runs and what was written last",
  () => {
    const out = mkdtempSync(join(tmpdir(), "update-try-run-test-"));
    const temp = join(out, "temp");
    const appLogs = join(out, "app-logs");
    mkdirSync(join(out, "logs"), { recursive: true });
    mkdirSync(temp);
    mkdirSync(appLogs);
    writeFileSync(
      join(out, "progress.log"),
      "10:00:00 cell now begins\n10:00:01 waits for start of 9.0.1, 240 s at most\n",
    );
    writeFileSync(
      join(temp, "MSI1a2b.LOG"),
      "line one\r\nMainEngineThread is returning 3010\r\n",
    );
    writeFileSync(join(temp, "other.txt"), "not a log of Windows Installer");
    writeFileSync(join(out, "logs", "msiexec-1.log"), "our own msiexec\n");
    writeFileSync(join(out, "logs", "now-1.out"), "the app's output\n");
    writeFileSync(join(appLogs, "danywhere.log"), "the app's last line\n");
    const report = reportAtDeadline(out, 20, { temp: [temp], appLogs });
    for (const part of [
      "no end within 20 min",
      "waits for start of 9.0.1",
      "MSI1a2b.LOG",
      "asked for a restart: MainEngineThread is returning 3010",
      "our own msiexec",
      "the app's output",
      "the app's last line",
    ])
      assert.ok(report.includes(part), `the report lacks ${part}:\n${report}`);
    assert.ok(!report.includes("not a log of Windows Installer"));
    assert.equal(readFileSync(join(out, "at-deadline.txt"), "utf8"), report);
    rmSync(out, { recursive: true, force: true });
  },
);

console.log(`update-try-run: ${passed} passed`);
