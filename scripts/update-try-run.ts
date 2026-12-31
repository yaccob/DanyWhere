// scripts/update-try-run.ts — Try every way of an update, from a version with
// the new updater to a newer one, without a click
//
// The workflow `update-try` (.github/workflows/update-try.yml) runs it on
// macOS, Windows and Linux; a person can run it the same way on a computer of
// their own. It takes two debug builds of the same commit that differ only in
// their version (`--old` and `--new`, as the bundler made them), serves the
// newer one with scripts/update-try.ts on 127.0.0.1, signed by a key made in
// this run (`throwawayKey`), and drives the installed older one through the
// door a debug build opens (`DANYWHERE_UPDATE_TRY_DRIVE`,
// src-tauri/src/app_ports/update_install/drive.rs): it asks it to load, to
// quit, to work; it ends it as a crash would; it starts it again. A release
// build has no such door. Nothing here reads a key of ours, the real
// latest.json or a release, apart from the public packages of an older
// release with `--released` (the way from 0.11.1 or 0.10.1, see below).
//
//   bun scripts/update-try-run.ts --kind appimage|deb|app|nsis|msi
//        --old <package> --new <package> --out <folder>
//        [--cells now,at_quit,…] [--small-cache <folder>]
//        [--released <package> --released-version 0.11.1]
//        [--within <minutes>]
//
// Each cell installs the older package afresh (the data folder stays, as a
// person's would, but what a cell left in the update folder goes with it,
// `endOfCell`, and a cell whose older version starts with an update waiting
// fails, `heldAtStart`), and checks what the table of the issue asks: the newer
// version runs afterwards (`--version` of the installed program and the
// door's `started` line of the process that runs), the settings file and
// History are whole, nothing of the package is left in the update folder or
// the system's temporary folder, and in every failure the older version
// still starts. It writes `results.json` and `summary.md` into `--out`, with
// the time each cell took. Exit 1 when a cell failed.
//
// `--within` limits the whole run: no command waits past it, and once it
// is over the run writes `at-deadline.txt` (where it stood, every process,
// the newest logs of Windows Installer, of the try-out's msiexec and of the
// app) and ends with exit 1, so the workflow's step ends with a log before
// its own limit. On GitHub each cell's begin is an annotation, and so is an
// update whose Windows Installer log asked for a restart: the run's page
// keeps them also where the runner is lost and its log with it.
//
// Where the newer version is to start by itself after installing (now,
// next_start, cut_off_again, during_work), its `started` line says whether
// it got our variables or only the values an earlier start kept in the data
// folder (macOS restarts through LaunchServices, whose process launchd owns;
// Windows' installer starts it), and its parent; one that doesn't come back
// within four minutes fails the cell, and the script starts it itself only
// to check the rest. Each start's output goes to `logs/<cell>-<n>.out`, and
// a start that never says it started shows the end of it.
//
// The cells (`CELLS`):
//   now            "Install … and restart": loads, installs, starts again
//   at_quit        "Install at the next start", then the tray's Quit
//   at_terminate   macOS: the same, then the app menu's Quit on ⌘Q, its
//                  action sent as a press of ⌘Q sends it
//   at_apple_event macOS: the same, then the Apple Event "quit" (osascript),
//                  as the Dock's Quit sends it; the runner may refuse it
//   next_start     "Install at the next start", the process killed as a crash,
//                  started again: installs first (deb: waits as loaded)
//   cut_off_again  the connection ends half-way, then the same again whole
//   stalled        half the package, then nothing on an open connection:
//                  the loading has to fail by itself (a time limit)
//   bad_signature  the package signed by another key: nothing installed
//   missing        the package answers 404
//   withdrawn      loaded for the Quit, then the update file names nothing
//                  newer: the next look lets it go, the Quit installs nothing
//   during_work    work at the moment it wants to install (the gate a
//                  dictation holds, `AppWork`): it waits, then installs
//   disk_full      Linux with `--small-cache`: the cache folder on a tiny
//                  file system: it fails and says so
//   from_released  the public older release installed and started, then the
//                  newer package put in as that release's updater puts it in
//                  (tauri-plugin-updater 2.14.1, the same as this build's),
//                  the newer version started on its settings (in the
//                  folder the release went to), then the older release
//                  put back and started on the newer's

import { spawn, spawnSync } from "child_process";
import {
  appendFileSync,
  chmodSync,
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "fs";
import { homedir, tmpdir } from "os";
import { dirname, join, resolve, win32 } from "path";
import { Database } from "bun:sqlite";
import {
  latestJson,
  serve,
  targetOf,
  throwawayKey,
  type Mode,
} from "./update-try";

export type Kind = "appimage" | "deb" | "app" | "nsis" | "msi";
export const KINDS: Kind[] = ["appimage", "deb", "app", "nsis", "msi"];

export type Cell =
  | "now"
  | "at_quit"
  | "at_terminate"
  | "at_apple_event"
  | "next_start"
  | "cut_off_again"
  | "bad_signature"
  | "missing"
  | "withdrawn"
  | "during_work"
  | "stalled"
  | "disk_full"
  | "from_released";

export const CELLS: Cell[] = [
  "now",
  "at_quit",
  "at_terminate",
  "at_apple_event",
  "next_start",
  "cut_off_again",
  "bad_signature",
  "missing",
  "withdrawn",
  "during_work",
  "stalled",
  "disk_full",
  "from_released",
];

/** The cells a kind can show here, and why a cell can't: macOS's own ways
 * of quitting only on macOS, a full disk only where a small file system
 * can be mounted for the cache folder, the way from a release only with
 * its package. */
export function cellsFor(
  kind: Kind,
  given: { smallCache: boolean; released: boolean },
): { cells: Cell[]; skipped: { cell: Cell; why: string }[] } {
  const cells: Cell[] = [];
  const skipped: { cell: Cell; why: string }[] = [];
  for (const cell of CELLS) {
    let why: string | null = null;
    if (
      (cell === "at_terminate" || cell === "at_apple_event") &&
      kind !== "app"
    ) {
      why = "macOS's own Quit; elsewhere only the tray's Quit installs";
    } else if (
      cell === "disk_full" &&
      !(kind === "appimage" || kind === "deb")
    ) {
      why =
        "needs a tiny file system for the cache folder (Linux, --small-cache)";
    } else if (cell === "disk_full" && !given.smallCache) {
      why = "no --small-cache given";
    } else if (cell === "from_released" && !given.released) {
      why = "no --released package given";
    }
    if (why) skipped.push({ cell, why });
    else cells.push(cell);
  }
  return { cells, skipped };
}

/** The version a package's file name holds, as the bundler names them
 * (DanyWhere_0.98.0_amd64.deb, DanyWhere-0.98.0-1.x86_64.rpm, …). */
export function versionOfPackage(file: string): string | null {
  const name = file.split(/[\\/]/).pop() ?? "";
  const found = name.match(/^DanyWhere[_-](\d+\.\d+\.\d+)[_-]/);
  return found ? found[1] : null;
}

/** Whether installing at a start asks for the password, so that the
 * version waits as loaded there (`install::at_start`). */
export function asksForPassword(kind: Kind): boolean {
  return kind === "deb";
}

/** The version `danywhere --version` printed ("danywhere 0.99.0 (commit …)").
 * That is Cargo's version, which a build with a version of its own in its
 * configuration doesn't change; so it says the version of a release only,
 * and a debug build of the try-out says its own in the door's `started`. */
export function versionIn(output: string): string | null {
  const found = output.match(/\bdanywhere\s+(\d+\.\d+\.\d+[^\s]*)/);
  return found ? found[1] : null;
}

/** Why the program isn't the newer build after the update put it in, or
 * null where it is. `--version` names Cargo's version (`versionIn`), so the
 * try-out's own builds say the checkout's version there (`cargoVersion`,
 * 0.11.0 beside 0.10.1 as beside 0.11.0) with the run's commit: the newer
 * program counts as put in where it names the newer version, or another
 * build than the release's (version and commit) of the release's version
 * or the checkout's. The
 * door's `started` line of the program's next start then shows its real
 * version. */
export function whyNotUpdated(
  releaseSaid: string,
  updatedSaid: string,
  newVersion: string,
  builtAs: string = cargoVersion(),
): string | null {
  const version = versionIn(updatedSaid);
  if (version === null) return "says no version";
  if (version === newVersion) return null;
  const line = (said: string) =>
    said.split("\n").find((l) => versionIn(l) !== null) ?? "";
  if (line(updatedSaid).trim() === line(releaseSaid).trim())
    return `is still the release (${line(releaseSaid).trim()})`;
  // The try-out's builds name the checkout's Cargo version (`builtAs`),
  // which is the release's only when the release is the newest one.
  if (version !== versionIn(releaseSaid) && version !== builtAs)
    return `is ${version}`;
  return null;
}

/** The version of `src-tauri/Cargo.toml` in this checkout, which the
 * try-out's builds name in `--version` (update-try-build.sh sets theirs
 * through Tauri's configuration only). */
export function cargoVersion(): string {
  const manifest = readFileSync(
    join(import.meta.dir, "..", "src-tauri", "Cargo.toml"),
    "utf8",
  );
  const found = manifest.match(/^version\s*=\s*"([^"]+)"/m);
  if (!found) throw new Error("src-tauri/Cargo.toml names no version");
  return found[1];
}

export type DoorLine = {
  kind: "started" | "load" | "done";
  pid: number;
  at_ms: number;
  version?: string;
  door?: string;
  parent_pid?: number | null;
  update_dir?: string;
  data_dir?: string | null;
  load?: { state: string; [key: string]: unknown };
  command?: string;
  ok?: boolean;
  answer?: string;
};

/** The door's lines in `state.jsonl`; a line cut off at the end (being
 * written) is left for the next read. */
export function doorLines(text: string): DoorLine[] {
  const lines: DoorLine[] = [];
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    try {
      lines.push(JSON.parse(line) as DoorLine);
    } catch {
      // being written
    }
  }
  return lines;
}

/** A package, a wish or a part written in the update folder. */
const UPDATE_FILE = /^danywhere-.*\.(update|wish\.json|partial)$/i;

/** What of an update is left in a folder's listing: a package, a wish, a
 * part written, or the folder tauri-plugin-updater unpacks a Windows
 * installer into (`<app>-<version>-updater-…`, which it keeps). */
export function leftovers(names: string[]): string[] {
  return names.filter(
    (name) =>
      UPDATE_FILE.test(name) ||
      /^danywhere-[^-]+-updater-/i.test(name) ||
      /^DanyWhere_.*(\.AppImage|\.deb|-setup\.exe|\.msi|\.app\.tar\.gz)$/i.test(
        name,
      ),
  );
}

/** What a start of the newer version says of how it came: by itself, with
 * our variables or with the values kept in the data folder, and its
 * parent (`name` null where that process ended already). */
export function cameBack(
  line: DoorLine,
  parent: { pid: number; name: string | null } | null,
): string {
  const from = !parent
    ? "parent not known"
    : parent.name
      ? `parent ${parent.name}, pid ${parent.pid}`
      : `parent pid ${parent.pid}, already ended`;
  const door =
    line.door === "kept_file"
      ? ", without our variables"
      : line.door === "variables"
        ? ", with our variables"
        : "";
  return `came back by itself (pid ${line.pid}, ${from})${door}`;
}

/** The folders tauri-plugin-updater 2.14.1 unpacks a Windows installer
 * into (`make_temp_dir`, `<app>-<version>-updater-…` in the temporary
 * folder, kept with `keep()` for the installer that runs after the app
 * ended, and removed by nobody), each with what it holds. */
/** A folder tauri-plugin-updater puts the installer in on Windows. */
export function isUpdaterFolder(name: string): boolean {
  return /^danywhere-[^-]+-updater-/i.test(name);
}

export function updaterFolders(
  names: string[],
  holds: (name: string) => { name: string; bytes: number }[],
): string[] {
  return names.filter(isUpdaterFolder).map((name) => {
    const files = holds(name);
    const inside = files.length
      ? files
          .map((f) => `${f.name}, ${(f.bytes / 1024 / 1024).toFixed(1)} MB`)
          .join("; ")
      : "empty";
    return `${name} (${inside})`;
  });
}

/** How many of the processes' command lines are an installer the updater
 * started from its folder (msiexec /i …-updater-…\x.msi, or the NSIS
 * setup itself). */
export function installerRuns(commandLines: string[]): number {
  return commandLines.filter((line) => /-updater-[^\\/]*[\\/]/i.test(line))
    .length;
}

/** The end of a program's output on one line, at most 300 characters. */
export function tailOf(text: string, lines: number): string {
  const kept = text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(-lines)
    .join(" / ");
  return kept ? kept.slice(-300) : "(nothing)";
}

/** Whether the settings after an update keep what was there before: the
 * file reads, and every key it had is still there. */
export function settingsKept(before: string, after: string): string | null {
  let old: Record<string, unknown>;
  let now: Record<string, unknown>;
  try {
    old = JSON.parse(before);
  } catch {
    return "the settings before don't read";
  }
  try {
    now = JSON.parse(after);
  } catch {
    return "the settings after don't read";
  }
  const settingsOf = (file: Record<string, unknown>) =>
    (file.settings as Record<string, unknown> | undefined) ?? file;
  const lost = Object.keys(settingsOf(old)).filter(
    (key) => !(key in settingsOf(now)),
  );
  return lost.length ? `keys lost: ${lost.join(", ")}` : null;
}

/** The manufacturer tauri-bundler names the MSI's registry key after
 * (`Software\\<manufacturer>\\<product>`): the bundle's publisher, else
 * the identifier's second part. */
export function manufacturerOf(conf: {
  identifier: string;
  bundle?: { publisher?: string };
}): string {
  return conf.bundle?.publisher ?? conf.identifier.split(".")[1] ?? "";
}

/** The folder the MSI installs into, from `reg query` of the product's key
 * under HKCU, as the INSTALLDIR of Tauri's WiX template (tauri-cli 2.11.4,
 * `main.wxs`) finds it: the MSI's own `InstallDir`, else the key's default
 * value, which the NSIS installer writes and its silent uninstall leaves
 * behind; null where neither is there, for the template's Program Files. */
export function msiInstallDir(regQuery: string): string | null {
  const values = new Map<string, string>();
  for (const line of regQuery.split(/\r?\n/)) {
    const found = line.match(/^\s+(.+?)\s{4}REG_(?:EXPAND_)?SZ\s{4}(.*)$/);
    if (found && found[2].trim()) values.set(found[1], found[2].trim());
  }
  const unnamed = [...values.keys()].find((name) => /^\(.*\)$/.test(name));
  return (
    values.get("InstallDir") ?? (unnamed ? values.get(unnamed)! : null) ?? null
  );
}

/** Where the MSI's program lies, by `msiInstallDir`. */
export function msiProgram(regQuery: string, programFiles: string): string {
  return win32.join(
    msiInstallDir(regQuery) ?? win32.join(programFiles, "DanyWhere"),
    "danywhere.exe",
  );
}

export type Result = {
  cell: Cell;
  ok: boolean;
  seconds: number;
  said: string[];
};

/** The table for the job's summary. */
export function summary(
  kind: Kind,
  results: Result[],
  skipped: { cell: Cell; why: string }[],
): string {
  const rows = results.map(
    (r) =>
      `| ${r.cell} | ${r.ok ? "✅" : "❌"} | ${r.seconds.toFixed(0)} s | ${r.said.join("; ").replaceAll("|", "\\|")} |`,
  );
  const skips = skipped.map((s) => `| ${s.cell} | – | | ${s.why} |`);
  return [
    `### Update try-out: ${kind}`,
    "",
    "| Cell | Result | Time | What happened |",
    "|---|---|---|---|",
    ...rows,
    ...skips,
    "",
  ].join("\n");
}

// ---------------------------------------------------------------------------
// The run itself: everything below touches the computer.

type Options = {
  kind: Kind;
  old: string;
  new: string;
  out: string;
  cells: Cell[] | null;
  smallCache: string | null;
  released: string | null;
  releasedVersion: string | null;
  /** Minutes the whole run may take (`--within`); null for no limit. */
  within: number | null;
};

const MINUTE = 60_000;
/** How long the check waits for the new version to remove the updater's
 * folder from the temporary folder: its tries within the first half
 * minute, and room for an installer that ends late. */
const TIDY_WITHIN = 90_000;

export class Failed extends Error {}

/** The file each step of a run is noted in as it happens, `<out>/progress.log`,
 * written line by line, so a run whose machine is lost (the Windows runner
 * lost its server in the middle of the MSI's step once) leaves where it
 * stood; null notes nothing. */
let progressFile: string | null = null;

export function progressTo(file: string | null) {
  progressFile = file;
}

/** Notes `text` with the time of day (UTC) in the progress file. */
export function note(text: string) {
  if (!progressFile) return;
  const time = new Date().toISOString().slice(11, 19);
  appendFileSync(progressFile, `${time} ${text}\n`);
}

/** When the whole run has to end (`--within`), in ms of the clock; null
 * for no limit of its own. Every command waits only until then, so the
 * run's timer reaches its report (`reportAtDeadline`) before the
 * workflow's step limit ends the step without one. */
let deadline: number | null = null;

export function endBy(at: number | null) {
  deadline = at;
}

/** How long a command may run: 10 min, never past the run's limit, 5 s at
 * least. */
function commandLimit(): number {
  if (deadline === null) return 10 * MINUTE;
  return Math.max(5000, Math.min(10 * MINUTE, deadline - Date.now()));
}

/** A workflow command of GitHub that makes an annotation: it reaches the
 * run's page as the step runs, apart from the step's log, which a runner
 * lost on the way never uploads (the MSI's step, twice). */
export function annotation(
  level: "notice" | "warning" | "error",
  title: string,
  text: string,
): string {
  const data = (value: string) =>
    value.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
  const property = (value: string) =>
    data(value).replace(/:/g, "%3A").replace(/,/g, "%2C");
  return `::${level} title=${property(title)}::${data(text)}`;
}

/** The annotations of one run: only on GitHub, and ten of a level at most,
 * since GitHub keeps no more of a level per step. */
export class Annotations {
  private counts = { notice: 0, warning: 0, error: 0 };
  constructor(
    private readonly on: boolean,
    private readonly write: (line: string) => void = console.log,
  ) {}

  private add(
    level: "notice" | "warning" | "error",
    title: string,
    text: string,
  ) {
    if (!this.on || this.counts[level] >= 10) return;
    this.counts[level] += 1;
    this.write(annotation(level, title, text));
  }

  notice(title: string, text: string) {
    this.add("notice", title, text);
  }
  warning(title: string, text: string) {
    this.add("warning", title, text);
  }
  error(title: string, text: string) {
    this.add("error", title, text);
  }
}

const annotations = new Annotations(process.env.GITHUB_ACTIONS === "true");

/** What a log says: Windows Installer writes its own in UTF-16, with the mark
 * in front, the app writes UTF-8. */
export function logText(bytes: Buffer): string {
  return bytes[0] === 0xff && bytes[1] === 0xfe
    ? bytes.toString("utf16le", 2)
    : bytes.toString("utf8");
}

/** The lines of a Windows Installer log that name a file only a restart puts
 * in its place (1902): the installed program is part old, part new until
 * then. An old file moved out of the way that only waits to be deleted
 * (1903) isn't one. */
export function waitingForRestartIn(log: string): string[] {
  return log
    .split(/\r?\n/)
    .filter((line) =>
      /\b1902\. ?Scheduling (reboot|restart) operation/i.test(line),
    )
    .map((line) => line.trim());
}

/** The line of a Windows Installer log that says the install asked for a
 * restart: msiexec's exit 3010 (restart required) or 1641 (restart begun),
 * a file in use left for the restart (1902, 1903, `ReplacedInUseFiles`), or
 * the restart named outright; null where there is none. */
export function restartAskedIn(log: string): string | null {
  const asks = [
    /\breturning (3010|1641)\b/,
    /\b190[23]\..*(reboot|restart)/i,
    /requires a (system )?restart/i,
    /initiated a (system )?restart/i,
    /ReplacedInUseFiles = 1/,
  ];
  for (const line of log.split(/\r?\n/)) {
    if (asks.some((ask) => ask.test(line))) return line.trim();
  }
  return null;
}

/** Where the app writes its log: Tauri's `app_log_dir` for the bundle
 * identifier (src-tauri/tauri.conf.json). */
export function appLogDir(
  platform: string,
  env: Record<string, string | undefined>,
  home: string,
): string {
  const id = "com.yaccob.danywhere";
  if (platform === "win32")
    return win32.join(
      env.LOCALAPPDATA ?? win32.join(home, "AppData", "Local"),
      id,
      "logs",
    );
  if (platform === "darwin") return join(home, "Library", "Logs", id);
  return join(env.XDG_DATA_HOME ?? join(home, ".local", "share"), id, "logs");
}

/** The newest files of `dir` whose names `name` takes, newest first. */
function newestIn(dir: string, name: RegExp, count: number): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((file) => name.test(file))
    .map((file) => join(dir, file))
    .filter((file) => {
      try {
        return statSync(file).isFile();
      } catch {
        return false;
      }
    })
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)
    .slice(0, count);
}

function lastLines(file: string, count: number): string {
  try {
    return logText(readFileSync(file))
      .split(/\r?\n/)
      .slice(-count - 1)
      .join("\n")
      .trimEnd();
  } catch (error) {
    return `(unreadable: ${error})`;
  }
}

/** Every process with its parent and command line, as far as the system
 * says. */
function processList(): string {
  if (process.platform === "win32")
    return sh(
      [
        "powershell",
        "-NoProfile",
        "-Command",
        'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $($_.Name) $($_.CommandLine)" }',
      ],
      { quiet: true, poll: true },
    ).output;
  return sh(["ps", "-eo", "pid=,ppid=,etime=,args="], {
    quiet: true,
    poll: true,
  }).output;
}

/** What the run leaves where it has to end before its work did: where it
 * stood, what runs, and what Windows Installer, the try-out's msiexec and
 * the app wrote last, in `<out>/at-deadline.txt`; gives the text. */
export function reportAtDeadline(
  out: string,
  minutes: number,
  dirs: { temp: string[]; appLogs: string | null },
  processes = "",
): string {
  const parts = [
    `no end within ${minutes} min; the run's state at ${new Date().toISOString()}`,
  ];
  const progress = join(out, "progress.log");
  if (existsSync(progress))
    parts.push(`--- the end of ${progress}:\n${lastLines(progress, 30)}`);
  if (processes) parts.push(`--- the processes:\n${processes.trimEnd()}`);
  for (const dir of dirs.temp) {
    for (const file of newestIn(dir, /^MSI.*\.LOG$/i, 3)) {
      const asked = restartAskedIn(lastLines(file, 100_000));
      parts.push(
        `--- ${file}${asked ? `, asked for a restart: ${asked}` : ""}:\n${lastLines(file, 40)}`,
      );
    }
  }
  const logs = join(out, "logs");
  for (const file of [
    ...newestIn(logs, /^msiexec-\d+\.log$/, 2),
    ...newestIn(logs, /\.out$/, 2),
  ])
    parts.push(`--- ${file}:\n${lastLines(file, 30)}`);
  if (dirs.appLogs)
    for (const file of newestIn(dirs.appLogs, /\.log$/, 1))
      parts.push(`--- ${file}:\n${lastLines(file, 40)}`);
  const report = `${parts.join("\n")}\n`;
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, "at-deadline.txt"), report);
  return report;
}

export function sh(
  command: string[],
  options: {
    env?: Record<string, string>;
    quiet?: boolean;
    poll?: boolean;
  } = {},
) {
  const begun = Date.now();
  // A poll repeated every second would bury what the file is for.
  const noted = options.poll ? () => {} : note;
  noted(`$ ${command.join(" ").slice(0, 300)}`);
  const done = spawnSync(command[0], command.slice(1), {
    env: { ...process.env, ...options.env },
    encoding: "utf8",
    timeout: commandLimit(),
  });
  const output = `${done.stdout ?? ""}${done.stderr ?? ""}`;
  noted(
    `→ ${done.status ?? done.signal ?? done.error?.message} after ${((Date.now() - begun) / 1000).toFixed(0)} s: ${command[0].split(/[\\/]/).pop()}`,
  );
  if (!options.quiet) console.log(`$ ${command.join(" ")} → ${done.status}`);
  return { status: done.status, output };
}

/** The try-out's own msiexec: never a restart, and its log beside the
 * cell's (`/l*v`), which says what Windows Installer did and whether it
 * asked for a restart. */
export function msiexecCommand(
  file: string,
  ui: "/qn" | "/passive",
  log: string,
): string[] {
  return ["msiexec", "/i", file, ui, "/norestart", "/l*v", log];
}

/** Whether a process listing names DanyWhere's main program: a line of
 * `tasklist /FO CSV /NH` (Windows) or of `ps -o comm=` (Linux, macOS);
 * no helper of it, no other program. */
export function isDanyWhere(listed: string): boolean {
  const first = listed.trim().split(/\r?\n/)[0] ?? "";
  const csv = first.match(/^"([^"]*)"/);
  const name = (csv ? csv[1] : first).split(/[\\/]/).pop() ?? "";
  return /^danywhere(\.exe)?$/i.test(name);
}

function must(command: string[], what: string) {
  const done = sh(command);
  if (done.status !== 0)
    throw new Failed(
      `${what}: exit ${done.status}: ${done.output.slice(-400)}`,
    );
  return done.output;
}

/** The MSI's key under HKCU, named after this build's tauri.conf.json. */
function msiKey(): string {
  const conf = JSON.parse(
    readFileSync(
      join(import.meta.dir, "..", "src-tauri", "tauri.conf.json"),
      "utf8",
    ),
  );
  return `HKCU\\Software\\${manufacturerOf(conf)}\\${conf.productName}`;
}

/** Starts the installed program with its output in `outFile`. One that
 * isn't there fails the cell; one that can't be started says so in its
 * output, where the cell's wait for it finds it, instead of ending the
 * whole run with an error event nobody listens to. */
export function startProgram(
  program: string,
  env: Record<string, string>,
  outFile: string,
) {
  if (!existsSync(program))
    throw new Failed(`the program isn't there: ${program}`);
  note(`starts ${program}`);
  const out = openSync(outFile, "a");
  const child = spawn(program, [], {
    env: { ...process.env, ...env },
    stdio: ["ignore", out, out],
    detached: process.platform !== "win32",
  });
  closeSync(out);
  child.on("error", (error) =>
    appendFileSync(outFile, `could not start ${program}: ${error.message}\n`),
  );
  child.unref();
  return child;
}

/** Where a kind's package is installed and how. */
class Place {
  constructor(
    readonly kind: Kind,
    readonly work: string,
  ) {}

  private msiLogs = 0;

  /** The next log of an msiexec of ours, beside the cells' logs. */
  msiLog(): string {
    const logs = join(dirname(this.work), "logs");
    mkdirSync(logs, { recursive: true });
    return join(logs, `msiexec-${++this.msiLogs}.log`);
  }

  get program(): string {
    switch (this.kind) {
      case "appimage":
        return join(this.work, "DanyWhere.AppImage");
      case "deb":
        return "/usr/bin/danywhere";
      case "app":
        return join(
          this.work,
          "Apps",
          "DanyWhere.app",
          "Contents",
          "MacOS",
          "danywhere",
        );
      case "nsis":
        return join(
          process.env.LOCALAPPDATA ?? "",
          "DanyWhere",
          "danywhere.exe",
        );
      case "msi":
        // Not always Program Files: the MSI goes where the registry names
        // (`msiInstallDir`), the folder of an NSIS copy removed before too.
        return msiProgram(
          sh(["reg", "query", msiKey()], { quiet: true }).output,
          process.env.ProgramFiles ?? "C:\\Program Files",
        );
    }
  }

  /** Installs `pkg` as a person installs it the first time. */
  install(pkg: string) {
    const file = resolve(pkg);
    switch (this.kind) {
      case "appimage":
        mkdirSync(this.work, { recursive: true });
        copyFileSync(file, this.program);
        chmodSync(this.program, 0o755);
        return;
      case "deb":
        must(
          ["sudo", "apt-get", "install", "-y", "--allow-downgrades", file],
          "apt-get install",
        );
        return;
      case "app": {
        const apps = join(this.work, "Apps");
        rmSync(apps, { recursive: true, force: true });
        mkdirSync(apps, { recursive: true });
        must(["tar", "-xzf", file, "-C", apps], "unpack the app");
        return;
      }
      case "nsis":
        must([file, "/S"], "the NSIS installer");
        return;
      case "msi":
        must(msiexecCommand(file, "/qn", this.msiLog()), "msiexec");
        return;
    }
  }

  /** Puts `pkg` in as tauri-plugin-updater 2.14.1 does (`install_inner`
   * of each system), for the way from a public release, whose updater
   * can't be pointed at a local file. */
  installAsTheUpdaterDoes(pkg: string) {
    const file = resolve(pkg);
    switch (this.kind) {
      case "appimage": {
        // A new file beside it, renamed into place.
        const beside = `${this.program}.new`;
        copyFileSync(file, beside);
        chmodSync(beside, 0o755);
        renameSync(beside, this.program);
        return;
      }
      case "deb":
        must(["sudo", "dpkg", "-i", file], "dpkg -i");
        return;
      case "app": {
        // Unpacked aside, then the bundle swapped in.
        const aside = join(this.work, "unpacked");
        rmSync(aside, { recursive: true, force: true });
        mkdirSync(aside, { recursive: true });
        must(["tar", "-xzf", file, "-C", aside], "unpack the app");
        const bundle = join(this.work, "Apps", "DanyWhere.app");
        rmSync(bundle, { recursive: true, force: true });
        renameSync(join(aside, "DanyWhere.app"), bundle);
        return;
      }
      case "nsis":
        // `installMode` passive: "/P", then "/UPDATE".
        must(
          [file, "/P", "/UPDATE"],
          "the NSIS installer as the updater runs it",
        );
        return;
      case "msi":
        must(
          msiexecCommand(file, "/passive", this.msiLog()),
          "msiexec as the updater runs it",
        );
        return;
    }
  }

  installedVersion(): string | null {
    return versionIn(this.versionSaid());
  }

  /** What `--version` of the program says, "" where there is none. */
  versionSaid(): string {
    if (!existsSync(this.program)) return "";
    return sh([this.program, "--version"], { quiet: true }).output;
  }
}

/** The door's folder and the processes it saw. */
export class Door {
  private read = 0;
  private seen: DoorLine[] = [];
  private sent = 0;
  constructor(readonly dir: string) {
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(join(dir, "in"), { recursive: true });
  }

  lines(): DoorLine[] {
    const file = join(this.dir, "state.jsonl");
    if (existsSync(file)) {
      const text = readFileSync(file, "utf8");
      const whole = text.slice(0, text.lastIndexOf("\n") + 1);
      if (whole.length > this.read) {
        this.seen.push(...doorLines(whole.slice(this.read)));
        this.read = whole.length;
      }
    }
    return this.seen;
  }

  async until<T>(
    what: string,
    find: (lines: DoorLine[]) => T | undefined,
    within: number,
  ): Promise<T> {
    const end = Date.now() + within;
    note(`waits for ${what}, ${within / 1000} s at most`);
    for (;;) {
      const found = find(this.lines());
      if (found !== undefined) {
        note(`found ${what}`);
        return found;
      }
      if (Date.now() > end) {
        note(`no ${what}`);
        throw new Failed(`no ${what} within ${within / 1000} s`);
      }
      await Bun.sleep(250);
    }
  }

  /** Hands the door a command and waits for the answer of `pid`. */
  async send(command: string, pid: number): Promise<DoorLine> {
    const before = this.lines().length;
    const name = String(++this.sent).padStart(4, "0");
    const part = join(this.dir, "in", `${name}.part`);
    writeFileSync(part, command);
    renameSync(part, join(this.dir, "in", `${name}.cmd`));
    return this.until(
      `answer to "${command}" from ${pid}`,
      (lines) =>
        lines
          .slice(before)
          .find(
            (l) => l.kind === "done" && l.pid === pid && l.command === command,
          ),
      MINUTE,
    );
  }

  started(after: number, version: string, within: number): Promise<DoorLine> {
    return this.until(
      `start of ${version}`,
      (lines) =>
        lines
          .slice(after)
          .find((l) => l.kind === "started" && l.version === version),
      within,
    );
  }

  load(
    after: number,
    pid: number,
    match: (load: NonNullable<DoorLine["load"]>) => boolean,
    what: string,
    within: number,
  ) {
    return this.until(
      what,
      (lines) =>
        lines
          .slice(after)
          .find(
            (l) =>
              l.kind === "load" && l.pid === pid && l.load && match(l.load),
          ),
      within,
    );
  }
}

/** Windows gives an ended process's id to the next process soon, so there
 * an id counts as DanyWhere's only while the process that has it is
 * DanyWhere's main program: one of the runner's own, msiexec or a service
 * started since must never be ended or waited for in its place. */
function stillDanyWhere(pid: number): boolean {
  if (process.platform !== "win32") return true;
  return isDanyWhere(
    sh(["tasklist", "/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], {
      quiet: true,
      poll: true,
    }).output,
  );
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
  } catch {
    return false;
  }
  return stillDanyWhere(pid);
}

async function gone(pid: number, within: number) {
  const end = Date.now() + within;
  while (alive(pid)) {
    if (Date.now() > end)
      throw new Failed(`process ${pid} still runs after ${within / 1000} s`);
    await Bun.sleep(250);
  }
}

/** What a clean-up ends by name: the app's program, and the starters that
 * start it once the process before ended, by the `$0` of their
 * `/bin/sh -c`: the macOS relauncher after an update
 * (src-tauri/src/app_ports/update_install/relaunch.rs) and the restarter
 * after a package replaced while it ran
 * (src-tauri/src/app_ports/package_replaced.rs). */
export const PROCESS_NAMES = {
  program: "danywhere",
  starters: ["danywhere-relaunch", "danywhere-restart"],
};

/** How long a clean-up keeps looking: until nothing of DanyWhere's came
 * for `QUIET_FOR`, `LOOK_AT_MOST` in all. */
const QUIET_FOR = 1500;
const LOOK_AT_MOST = 20_000;

/** The ids of the processes of a name (`-f`: in their whole command line). */
function pidsOf(name: string, whole = false): number[] {
  if (process.platform === "win32") return [];
  return sh(["pgrep", whole ? "-f" : "-x", name], { quiet: true, poll: true })
    .output.split("\n")
    .map((l) => Number(l.trim()))
    .filter((pid) => pid > 0);
}

/** Ends every process of DanyWhere's: `pids`, then its starters, then
 * each process of the program's name, and keeps looking until none came
 * for a moment. The starters come first: while the macOS relauncher
 * watches the process LaunchServices started (3 s, `NEW_STAYS`) it is a
 * `/bin/sh`, and where that process ended meanwhile it starts the program
 * itself, after a clean-up by the program's name alone (the next cell's
 * older version handed its start to that one and said nothing). And a
 * start LaunchServices still spawns (`xpcproxy` until it carries the
 * program) gets its name only later. Gives what it ended besides `pids`. */
export async function killAll(
  pids: number[],
  names = PROCESS_NAMES,
): Promise<string[]> {
  for (const pid of pids) {
    if (!stillDanyWhere(pid)) continue;
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // already gone
    }
  }
  if (process.platform === "win32") {
    sh(["taskkill", "/F", "/IM", `${names.program}.exe`], { quiet: true });
    return [];
  }
  const ended: string[] = [];
  const begun = Date.now();
  let quietSince = begun;
  for (;;) {
    const starters = names.starters.flatMap((name) => pidsOf(name, true));
    const programs = pidsOf(names.program).filter((p) => !pids.includes(p));
    for (const pid of [...starters, ...programs]) {
      try {
        process.kill(pid, "SIGKILL");
      } catch {
        // already gone
      }
    }
    if (starters.length)
      ended.push(`a starter still ran (pid ${starters.join(", ")})`);
    if (programs.length)
      ended.push(
        `${names.program} ran besides the cell's (pid ${programs.join(", ")})`,
      );
    if (starters.length || programs.length) quietSince = Date.now();
    if (Date.now() - quietSince >= QUIET_FOR) break;
    if (Date.now() - begun >= LOOK_AT_MOST) {
      ended.push(`still something after ${LOOK_AT_MOST / 1000} s`);
      break;
    }
    await Bun.sleep(250);
  }
  return ended;
}

function listing(dir: string | null | undefined): string[] {
  if (!dir || !existsSync(dir)) return [];
  return readdirSync(dir);
}

/** The file in the data folder in which a start with the door keeps its
 * values for a start without them (drive.rs, `KEPT_FILE`). */
const KEPT_FILE = "update-try.json";

/** What a cell leaves for the next one to find, taken away once its
 * processes ended: the values kept for a start without the variables, and
 * every package, wish and part written in the update folder. Without the
 * latter, deb's next_start (0.99.0 waits as loaded, as the start asks for
 * the password) handed cut_off_again a whole package to install, and no
 * download was ever cut off. */
export function endOfCell(lines: DoorLine[]) {
  for (const line of lines) {
    if (line.kind !== "started") continue;
    if (line.data_dir) rmSync(join(line.data_dir, KEPT_FILE), { force: true });
    for (const name of listing(line.update_dir)) {
      if (UPDATE_FILE.test(name))
        rmSync(join(line.update_dir as string, name), { force: true });
    }
  }
}

/** Why a cell can't begin with the older version's start, `line`: it
 * holds an update already (one an earlier run left), so what the cell asks
 * wouldn't be what the app does; null where nothing waits. */
export function heldAtStart(line: DoorLine): string | null {
  const load = line.load;
  if (!load || load.state === "idle") return null;
  return `${line.version ?? "the older version"} started with an update waiting from before: ${JSON.stringify(load).slice(0, 200)}`;
}

/** The parent of a running process: its id and name, `name` null where it
 * ended already; null where nothing can be read. */
function parentOf(line: DoorLine): { pid: number; name: string | null } | null {
  if (process.platform === "win32") {
    const asked = sh(
      [
        "powershell",
        "-NoProfile",
        "-Command",
        `$p = Get-CimInstance Win32_Process -Filter "ProcessId=${line.pid}"; if ($p) { $q = Get-CimInstance Win32_Process -Filter "ProcessId=$($p.ParentProcessId)"; "$($p.ParentProcessId) $($q.Name)" }`,
      ],
      { quiet: true },
    );
    const found = asked.output.trim().match(/^(\d+)\s*(.*)$/);
    if (!found) return null;
    return { pid: Number(found[1]), name: found[2].trim() || null };
  }
  const pid =
    line.parent_pid ??
    Number(
      sh(["ps", "-o", "ppid=", "-p", String(line.pid)], {
        quiet: true,
      }).output.trim(),
    );
  if (!pid) return null;
  const name = sh(["ps", "-o", "comm=", "-p", String(pid)], { quiet: true })
    .output.trim()
    .split("/")
    .pop();
  return { pid, name: name || null };
}

/** The DanyWhere processes that run, with their parents, on one line. */
function danywhereProcesses(): string {
  const listed =
    process.platform === "win32"
      ? sh(
          [
            "powershell",
            "-NoProfile",
            "-Command",
            `Get-CimInstance Win32_Process -Filter "Name='danywhere.exe'" | ForEach-Object { "pid $($_.ProcessId) parent $($_.ParentProcessId)" }`,
          ],
          { quiet: true },
        ).output
      : sh(["ps", "-eo", "pid=,ppid=,comm="], { quiet: true })
          .output.split("\n")
          .filter((l) => /danywhere$/i.test(l.trim()))
          .map((l) => {
            const [pid, ppid] = l.trim().split(/\s+/);
            return `pid ${pid} parent ${ppid}`;
          })
          .join("\n");
  return tailOf(listed, 5) === "(nothing)" ? "none" : tailOf(listed, 5);
}

/** The temporary folders Windows Installer writes its logs in (the
 * policy the workflow sets, MSI*.LOG): the user's, and Windows' own. */
function tempDirs(): string[] {
  const dirs = [tmpdir()];
  if (process.platform === "win32") {
    if (process.env.LOCALAPPDATA)
      dirs.push(win32.join(process.env.LOCALAPPDATA, "Temp"));
    if (process.env.WINDIR) dirs.push(win32.join(process.env.WINDIR, "Temp"));
  }
  return [...new Set(dirs.map((dir) => dir.toLowerCase()))].map(
    (lower) => dirs.find((dir) => dir.toLowerCase() === lower) as string,
  );
}

/** Windows: what the logs of Windows Installer written since `since` say of
 * a restart: the first line that asked for one, with its file's name, null
 * where none did, and the files that wait for one (`waitingForRestartIn`).
 * Elsewhere nothing. */
function restartAskedSince(since: number): {
  asked: string | null;
  waiting: string[];
} {
  const said: { asked: string | null; waiting: string[] } = {
    asked: null,
    waiting: [],
  };
  if (process.platform !== "win32") return said;
  for (const dir of tempDirs()) {
    for (const file of listing(dir)) {
      if (!/^MSI.*\.LOG$/i.test(file)) continue;
      const path = join(dir, file);
      try {
        if (statSync(path).mtimeMs < since) continue;
        const log = logText(readFileSync(path));
        const asked = restartAskedIn(log);
        if (asked) said.asked ??= `${file}: ${asked}`;
        said.waiting.push(...waitingForRestartIn(log));
      } catch {
        // gone or held: the next look
      }
    }
  }
  return said;
}

/** The run's time limit came: keeps what runs and what was written last
 * (`reportAtDeadline`), says so on the run's page, ends DanyWhere's
 * processes (the cell's `pids` among them) and the run, so the workflow's next steps keep the logs. */
async function atDeadline(
  out: string,
  minutes: number,
  title: string,
  pids: number[],
) {
  note(`no end within ${minutes} min`);
  const report = reportAtDeadline(
    out,
    minutes,
    {
      temp: tempDirs(),
      appLogs: appLogDir(process.platform, process.env, homedir()),
    },
    processList(),
  );
  console.log(report);
  const stood =
    report.match(/\d\d:\d\d:\d\d cell \S+ begins/g)?.pop() ?? "before a cell";
  annotations.error(
    title,
    `no end within ${minutes} min, the last cell begun: ${stood}; its state in at-deadline.txt`,
  );
  try {
    await killAll(pids);
  } catch {
    // the end comes all the same
  }
  process.exit(1);
}

/** Windows: waits until no installer the updater started runs any more,
 * five minutes at most, so the program isn't started half replaced. */
async function installerDone(said: string[]) {
  if (process.platform !== "win32") return;
  const begun = Date.now();
  for (;;) {
    const lines = sh(
      [
        "powershell",
        "-NoProfile",
        "-Command",
        "Get-CimInstance Win32_Process | ForEach-Object { $_.CommandLine }",
      ],
      { quiet: true, poll: true },
    ).output.split("\n");
    if (installerRuns(lines) === 0) break;
    if (Date.now() - begun > 5 * MINUTE)
      throw new Failed("the installer still runs after 5 min");
    await Bun.sleep(1000);
  }
  const waited = (Date.now() - begun) / 1000;
  if (waited >= 2) said.push(`waited ${waited.toFixed(0)} s for the installer`);
}

/** macOS: where a process that doesn't end hangs, as `sample` sees it:
 * kept in `logs/<cell>.sample.txt`, its main thread printed. */
function stacksOf(pid: number, logs: string, cell: string): string {
  if (process.platform !== "darwin") return "";
  const file = join(logs, `${cell}.sample.txt`);
  sh(["sample", String(pid), "3", "-file", file], { quiet: true });
  if (!existsSync(file)) return "; no sample of it";
  const text = readFileSync(file, "utf8");
  const at = text.indexOf("com.apple.main-thread");
  const main = at < 0 ? text : text.slice(at);
  console.log(
    `--- the main thread of ${pid} (${file}):\n${main.split("\n").slice(0, 40).join("\n")}\n---`,
  );
  return `; its stacks: logs/${cell}.sample.txt`;
}

/** What a folder holds, its files' names and sizes. */
function holdings(dir: string) {
  return (name: string) => {
    const folder = join(dir, name);
    try {
      return readdirSync(folder).map((file) => ({
        name: file,
        bytes: statSync(join(folder, file)).size,
      }));
    } catch {
      return [];
    }
  };
}

function historySummary(dataDir: string): string {
  const db = join(dataDir, "history.db");
  if (!existsSync(db)) return "none";
  // bun:sqlite reads it without the app; a copy, so no lock is taken.
  const copy = join(tmpdir(), `history-check-${process.pid}.db`);
  copyFileSync(db, copy);
  const database = new Database(copy, { readonly: true });
  try {
    const check = database.query("PRAGMA integrity_check").get() as Record<
      string,
      string
    >;
    const rows = database
      .query("SELECT count(*) AS n FROM transcription_history")
      .get() as { n: number } | null;
    return `${Object.values(check)[0]}, ${rows?.n ?? "?"} entries`;
  } catch (error) {
    return `unreadable: ${error}`;
  } finally {
    database.close();
    rmSync(copy, { force: true });
  }
}

async function main(options: Options) {
  const { cells: possible, skipped } = cellsFor(options.kind, {
    smallCache: Boolean(options.smallCache),
    released: Boolean(options.released),
  });
  const cells = options.cells
    ? possible.filter((c) => options.cells!.includes(c))
    : possible;
  mkdirSync(options.out, { recursive: true });
  const work = join(options.out, "work");
  const place = new Place(options.kind, work);

  // The two versions, from the packages' names; each start says its own
  // in the door's `started`, which the cells compare with them.
  const newVersion = versionOfPackage(options.new);
  const oldVersion = versionOfPackage(options.old);
  if (!newVersion || !oldVersion || newVersion === oldVersion) {
    throw new Failed(
      `two versions needed, got ${oldVersion} and ${newVersion}`,
    );
  }
  console.log(`older ${oldVersion}, newer ${newVersion}`);

  const keyDir = join(options.out, "key");
  mkdirSync(keyDir, { recursive: true });
  const key = throwawayKey(keyDir);
  const bytes = new Uint8Array(readFileSync(resolve(options.new)));
  const signature = key.sign(resolve(options.new));
  const other = join(keyDir, "other-bytes");
  writeFileSync(other, "not the package");
  const otherSignature = key.sign(other);
  const target = targetOf(
    options.kind === "app" ? "x.app.tar.gz" : options.new,
    process.arch,
  );
  if (!target) throw new Failed(`no entry of latest.json for ${options.new}`);
  const served = { mode: "ok" as Mode, version: newVersion };
  const server = serve(
    bytes,
    (base) =>
      latestJson(
        served.version,
        target,
        `${base}/package`,
        served.mode === "bad-signature" ? otherSignature : signature,
      ),
    () => served.mode,
  );

  const results: Result[] = [];
  const pids: number[] = [];
  const logs = join(options.out, "logs");
  mkdirSync(logs, { recursive: true });
  progressTo(join(options.out, "progress.log"));
  note(`${options.kind}: ${cells.join(", ")}`);
  const title = `update try-out: ${options.kind}`;
  if (options.within !== null) {
    const minutes = options.within;
    endBy(Date.now() + minutes * MINUTE);
    setTimeout(
      () => void atDeadline(options.out, minutes, title, pids),
      minutes * MINUTE,
    );
  }

  for (const cell of cells) {
    note(`cell ${cell} begins`);
    annotations.notice(
      title,
      `cell ${cell} begins at ${new Date().toISOString().slice(11, 19)} UTC`,
    );
    const said: string[] = [];
    const begun = Date.now();
    const door = new Door(join(options.out, "door", cell));
    served.mode = "ok";
    served.version = newVersion;
    const env: Record<string, string> = {
      DANYWHERE_UPDATE_TRY_ENDPOINT: server.url,
      DANYWHERE_UPDATE_TRY_PUBKEY: key.pubkey,
      DANYWHERE_UPDATE_TRY_DRIVE: door.dir,
    };
    if (cell === "disk_full" && options.smallCache)
      env.XDG_CACHE_HOME = options.smallCache;
    // Each start's output in a file of its own: a start that never says
    // it started shows its end.
    let starts = 0;
    let lastOutput: string | null = null;
    const start = (program = place.program) => {
      lastOutput = join(logs, `${cell}-${++starts}.out`);
      const child = startProgram(program, env, lastOutput);
      if (child.pid) pids.push(child.pid);
    };
    const outputOfLastStart = () =>
      lastOutput && existsSync(lastOutput)
        ? readFileSync(lastOutput, "utf8")
        : "";
    const withOutput = async <T>(waiting: Promise<T>): Promise<T> => {
      try {
        return await waiting;
      } catch (error) {
        if (!(error instanceof Failed)) throw error;
        const text = outputOfLastStart();
        console.log(
          `--- the end of ${lastOutput}:\n${text.split("\n").slice(-30).join("\n")}\n---`,
        );
        throw new Failed(
          `${error.message}; its output: ${tailOf(text, 4)}; running: ${danywhereProcesses()}`,
        );
      }
    };
    const startedOld = async () => {
      const at = door.lines().length;
      start();
      const line = await withOutput(door.started(at, oldVersion, 3 * MINUTE));
      pids.push(line.pid);
      return line;
    };
    const tmpBefore = listing(tmpdir());
    let ok = true;
    try {
      if (cell === "from_released") {
        await fromReleased(
          place,
          options,
          newVersion,
          door,
          start,
          withOutput,
          outputOfLastStart,
          said,
        );
      } else {
        place.install(options.old);
        const first = await startedOld();
        const held = heldAtStart(first);
        if (held) throw new Failed(held);
        const settingsFile = first.data_dir
          ? join(first.data_dir, "settings_store.json")
          : null;
        await Bun.sleep(3000);
        const settingsBefore =
          settingsFile && existsSync(settingsFile)
            ? readFileSync(settingsFile, "utf8")
            : null;
        const historyBefore = first.data_dir
          ? historySummary(first.data_dir)
          : "no data folder";
        const at = door.lines().length;
        const pid = first.pid;
        const loaded = (when: string) =>
          door.load(
            at,
            pid,
            (l) => l.state === "loaded" && l.when === when,
            `loaded for ${when}`,
            5 * MINUTE,
          );
        const failed = (reason: string) =>
          door.load(
            at,
            pid,
            (l) => l.state === "failed" && l.reason === reason,
            `failure "${reason}"`,
            5 * MINUTE,
          );

        /** The newer version runs from the installed program, and kept
         * what was there. `byItself`: it is to start by itself after
         * installing, and fails the cell where it doesn't come back; else
         * the script starts it, once the installer ended. */
        const newerRuns = async (from: number, byItself: boolean) => {
          const faults: string[] = [];
          let line: DoorLine | undefined;
          if (byItself) {
            try {
              line = await door.started(from, newVersion, 4 * MINUTE);
              said.push(`${newVersion} ${cameBack(line, parentOf(line))}`);
            } catch (error) {
              if (!(error instanceof Failed)) throw error;
              faults.push(
                `${newVersion} did not come back by itself within 4 min (DanyWhere running: ${danywhereProcesses()})`,
              );
            }
          } else {
            await installerDone(said);
            line = door
              .lines()
              .slice(from)
              .find((l) => l.kind === "started" && l.version === newVersion);
            if (line) {
              faults.push(
                `${newVersion} started by itself after the Quit: ${cameBack(line, parentOf(line))}`,
              );
            }
          }
          if (!line) {
            await killAll(pids);
            await installerDone(said);
            const again = door.lines().length;
            start();
            line = await withOutput(
              door.started(again, newVersion, 3 * MINUTE),
            );
            said.push(
              `started by the script: ${newVersion} runs (pid ${line.pid})`,
            );
          }
          pids.push(line.pid);
          const restart = restartAskedSince(begun);
          if (restart.asked) {
            const asked = `the updater's install needs a restart, which the package leaves to the person: ${restart.asked}`;
            said.push(asked);
            annotations.warning(title, `cell ${cell}: ${asked}`);
          }
          if (restart.waiting.length)
            faults.push(
              `the update isn't whole before a restart of Windows: ${restart.waiting.join("; ")}`,
            );
          await Bun.sleep(3000);
          if (settingsBefore && settingsFile) {
            const lost = settingsKept(
              settingsBefore,
              readFileSync(settingsFile, "utf8"),
            );
            if (lost) throw new Failed(lost);
            said.push("settings kept");
          }
          const history = line.data_dir
            ? historySummary(line.data_dir)
            : "no data folder";
          if (!history.startsWith("ok") && history !== historyBefore)
            throw new Failed(`History: ${history}`);
          said.push(`History ${history}`);
          const left = [
            ...leftovers(listing(line.update_dir)),
            ...leftovers(
              listing(work).filter((n) => n !== "DanyWhere.AppImage"),
            ),
          ];
          const tmpNew = listing(tmpdir()).filter(
            (n) => !tmpBefore.includes(n),
          );
          // The new version removes the updater's folders at its start, on
          // a thread of its own, and tries again while the installer that
          // started it still holds them (`updates::leftovers::AGAIN_AFTER`).
          const tidyFrom = Date.now();
          let folders = updaterFolders(tmpNew, holdings(tmpdir()));
          while (folders.length && Date.now() - tidyFrom < TIDY_WITHIN) {
            await Bun.sleep(2000);
            const now = listing(tmpdir());
            folders = updaterFolders(
              tmpNew.filter((n) => now.includes(n)),
              holdings(tmpdir()),
            );
          }
          if (!folders.length && tmpNew.some(isUpdaterFolder))
            said.push(
              `the installer's folder gone ${((Date.now() - tidyFrom) / 1000).toFixed(0)} s after the check began`,
            );
          const tmpLeft = leftovers(tmpNew).filter((n) => !isUpdaterFolder(n));
          if (left.length || tmpLeft.length)
            faults.push(`left behind: ${[...left, ...tmpLeft].join(", ")}`);
          if (folders.length)
            faults.push(
              `left behind in ${tmpdir()}: ${folders.join(", ")}; tauri-plugin-updater keeps the installer's folder, and ${newVersion} didn't remove it within ${TIDY_WITHIN / 1000} s of the check`,
            );
          if (!left.length && !tmpLeft.length && !folders.length)
            said.push("nothing left behind");
          if (faults.length) throw new Failed(faults.join("; "));
          return line;
        };
        /** After a failure: the older version runs on, and starts again. */
        const olderStillStarts = async () => {
          if (!alive(pid))
            throw new Failed("the older version ended after the failure");
          const answer = await door.send("quit", pid);
          if (!answer.ok) throw new Failed(`quit: ${answer.answer}`);
          await gone(pid, 2 * MINUTE);
          // The program in its place starts as the older version.
          await startedOld();
          said.push(`${oldVersion} still installed and starts again`);
          const left = leftovers(listing(first.update_dir));
          if (left.length) said.push(`kept for later: ${left.join(", ")}`);
        };

        switch (cell) {
          case "now":
            await door.send("load now", pid);
            await newerRuns(at, true);
            break;
          case "at_quit":
          case "at_terminate":
          case "at_apple_event": {
            await door.send("load at_quit", pid);
            await loaded("at_quit");
            const from = door.lines().length;
            if (cell === "at_quit") await door.send("quit", pid);
            else if (cell === "at_terminate") await door.send("terminate", pid);
            else {
              const asked = sh([
                "osascript",
                "-e",
                'tell application id "com.yaccob.danywhere" to quit',
              ]);
              said.push(
                `osascript: exit ${asked.status} ${asked.output.trim().slice(0, 120)}`,
              );
              if (asked.status !== 0)
                throw new Failed(
                  "the runner refused the Apple Event (TCC): a person's step",
                );
            }
            try {
              await gone(pid, 6 * MINUTE);
            } catch (error) {
              if (!(error instanceof Failed)) throw error;
              throw new Failed(`${error.message}${stacksOf(pid, logs, cell)}`);
            }
            if (
              door
                .lines()
                .slice(from)
                .some((l) => l.kind === "started")
            ) {
              throw new Failed("it started again after the Quit");
            }
            said.push(`ended at the Quit`);
            await newerRuns(from, false);
            break;
          }
          case "next_start": {
            await door.send("load at_quit", pid);
            await loaded("at_quit");
            process.kill(pid, "SIGKILL");
            await gone(pid, MINUTE);
            said.push("killed as a crash");
            const again = door.lines().length;
            start();
            if (asksForPassword(options.kind)) {
              const line = await door.started(again, oldVersion, 3 * MINUTE);
              pids.push(line.pid);
              if (line.load?.state !== "loaded")
                throw new Failed(`at the start: ${JSON.stringify(line.load)}`);
              said.push(
                `${oldVersion} starts with ${newVersion} waiting as loaded`,
              );
            } else {
              await newerRuns(again, true);
            }
            break;
          }
          case "cut_off_again":
            served.mode = "cut-off";
            await door.send("load now", pid);
            await door.load(
              at,
              pid,
              (l) => l.state === "failed",
              "a failure",
              5 * MINUTE,
            );
            said.push("cut off: failed");
            if (!alive(pid)) throw new Failed("the older version ended");
            served.mode = "ok";
            await door.send("load now", pid);
            await newerRuns(at, true);
            break;
          case "bad_signature":
            served.mode = "bad-signature";
            await door.send("load now", pid);
            await failed("signature");
            said.push("refused: signature");
            await olderStillStarts();
            break;
          case "missing":
            served.mode = "missing";
            await door.send("load now", pid);
            await door.load(
              at,
              pid,
              (l) => l.state === "failed",
              "a failure",
              5 * MINUTE,
            );
            said.push("404: failed");
            await olderStillStarts();
            break;
          case "withdrawn": {
            await door.send("load at_quit", pid);
            await loaded("at_quit");
            served.version = oldVersion;
            const look = door.lines().length;
            await door.send("load at_quit", pid);
            await door.load(
              look,
              pid,
              (l) => l.state === "idle",
              "nothing newer",
              2 * MINUTE,
            );
            said.push("withdrawn: let go");
            await olderStillStarts();
            break;
          }
          case "during_work":
            await door.send("work on", pid);
            await door.send("load now", pid);
            await door.load(
              at,
              pid,
              (l) => l.state === "waiting_for_dictation",
              "a wait for the work",
              5 * MINUTE,
            );
            await Bun.sleep(5000);
            if (
              door
                .lines()
                .slice(at)
                .some((l) => l.kind === "started")
            )
              throw new Failed("restarted while at work");
            said.push("waited while at work");
            await door.send("work off", pid);
            await newerRuns(at, true);
            break;
          case "stalled": {
            served.mode = "stalled";
            const asked = Date.now();
            await door.send("load now", pid);
            let failure: DoorLine | undefined;
            try {
              // The app gives up after a minute without a byte
              // (`SILENCE_LIMIT`); three minutes leave room for the look.
              failure = await door.load(
                at,
                pid,
                (l) => l.state === "failed",
                "a failure",
                3 * MINUTE,
              );
            } catch (error) {
              if (!(error instanceof Failed)) throw error;
              throw new Failed(
                "the loading hangs: no failure within 180 s while the server sends nothing more on an open connection",
              );
            }
            const reason = failure.load?.reason;
            if (reason !== "stalled") {
              throw new Failed(
                `the loading failed as ${JSON.stringify(reason)}, not as "stalled"`,
              );
            }
            said.push(
              `stalled: failed as stalled after ${((Date.now() - asked) / 1000).toFixed(0)} s`,
            );
            await olderStillStarts();
            break;
          }
          case "disk_full":
            await door.send("load now", pid);
            await failed("disk_full");
            said.push("refused: disk full");
            await olderStillStarts();
            break;
        }
      }
    } catch (error) {
      ok = false;
      said.push(
        `FAILED: ${error instanceof Error ? error.message : String(error)}`,
      );
      const last = door
        .lines()
        .filter((l) => l.kind === "load")
        .pop();
      if (last)
        said.push(
          `last state of pid ${last.pid}: ${JSON.stringify(last.load).slice(0, 200)}`,
        );
    } finally {
      const late = await killAll(pids);
      if (late.length) said.push(`at the clean-up: ${late.join("; ")}`);
      pids.length = 0;
      await Bun.sleep(1000);
      endOfCell(door.lines());
    }
    const seconds = (Date.now() - begun) / 1000;
    results.push({ cell, ok, seconds, said });
    note(
      `cell ${cell} ${ok ? "ok" : "FAILED"}: ${said.join("; ").slice(0, 400)}`,
    );
    console.log(
      `${ok ? "ok" : "FAILED"} - ${cell} (${seconds.toFixed(0)} s): ${said.join("; ")}`,
    );
    if (existsSync(join(door.dir, "state.jsonl"))) {
      copyFileSync(
        join(door.dir, "state.jsonl"),
        join(logs, `${cell}.state.jsonl`),
      );
    }
  }
  server.stop();
  rmSync(keyDir, { recursive: true, force: true });
  writeFileSync(
    join(options.out, "results.json"),
    JSON.stringify(
      { kind: options.kind, oldVersion, newVersion, results, skipped },
      null,
      2,
    ),
  );
  writeFileSync(
    join(options.out, "summary.md"),
    summary(options.kind, results, skipped),
  );
  note("the run ends");
  return results.every((r) => r.ok);
}

/** The way from a public release: its package installed and started (a
 * release, no door: it runs until its settings file is there), the newer
 * package put in as its updater would, the newer started on its settings,
 * then the release put back the same way and started on the newer's. */
async function fromReleased(
  place: Place,
  options: Options,
  newVersion: string,
  door: Door,
  start: (program?: string) => void,
  withOutput: <T>(waiting: Promise<T>) => Promise<T>,
  outputOfLastStart: () => string,
  said: string[],
) {
  const stillRuns = (what: string) => {
    const back = sh(
      process.platform === "win32"
        ? ["tasklist", "/FI", "IMAGENAME eq danywhere.exe"]
        : ["pgrep", "-x", "danywhere"],
      { quiet: true },
    );
    const runs =
      process.platform === "win32"
        ? /danywhere\.exe/i.test(back.output)
        : back.status === 0;
    if (!runs)
      throw new Failed(
        `${what}; its output: ${tailOf(outputOfLastStart(), 4)}`,
      );
  };
  const released = options.released!;
  const releasedVersion = options.releasedVersion ?? "?";
  place.install(released);
  // Where the release put its program is where its updater has to put the
  // newer one (the MSI: by the registry, `msiInstallDir`).
  const releasedAt = place.program;
  const releaseSaid = place.versionSaid();
  const installed = versionIn(releaseSaid);
  if (installed !== releasedVersion)
    throw new Failed(
      `the release installed as ${installed}${existsSync(releasedAt) ? "" : `, no program at ${releasedAt}`}`,
    );
  said.push(`${releasedVersion} installed at ${releasedAt}`);
  start();
  await Bun.sleep(20_000);
  stillRuns(`${releasedVersion} doesn't run 20 s after its start`);
  await killAll([]);
  said.push(`${releasedVersion} ran`);
  place.installAsTheUpdaterDoes(options.new);
  if (place.program !== releasedAt)
    throw new Failed(
      `${newVersion} went to ${place.program}, not where ${releasedVersion} is (${releasedAt})`,
    );
  const notUpdated = whyNotUpdated(
    releaseSaid,
    place.versionSaid(),
    newVersion,
  );
  if (notUpdated !== null)
    throw new Failed(
      `${releasedAt} ${notUpdated} after the update to ${newVersion}`,
    );
  const at = door.lines().length;
  start();
  const line = await withOutput(door.started(at, newVersion, 3 * MINUTE));
  said.push(`${newVersion} starts after ${releasedVersion}`);
  const settingsFile = line.data_dir
    ? join(line.data_dir, "settings_store.json")
    : null;
  await Bun.sleep(5000);
  const settings =
    settingsFile && existsSync(settingsFile)
      ? JSON.parse(readFileSync(settingsFile, "utf8"))
      : null;
  const flat = (settings?.settings ?? settings ?? {}) as Record<
    string,
    unknown
  >;
  if (!("update_checks" in flat) || !("update_checks_enabled" in flat)) {
    throw new Failed("the newer version didn't write both update settings");
  }
  said.push(
    `update_checks=${JSON.stringify(flat.update_checks)}, update_checks_enabled=${JSON.stringify(flat.update_checks_enabled)}`,
  );
  await killAll([line.pid]);
  await Bun.sleep(1000);
  place.installAsTheUpdaterDoes(released);
  if (place.installedVersion() !== releasedVersion)
    throw new Failed("the release didn't go back in");
  start();
  await Bun.sleep(20_000);
  stillRuns(`${releasedVersion} didn't keep running on the newer settings`);
  said.push(`${releasedVersion} runs again on ${newVersion}'s settings`);
}

function option(name: string): string | null {
  const at = process.argv.indexOf(`--${name}`);
  return at > 0 ? (process.argv[at + 1] ?? null) : null;
}

if (import.meta.main) {
  const kind = option("kind") as Kind | null;
  const old = option("old");
  const new_ = option("new");
  const out = option("out");
  if (!kind || !KINDS.includes(kind) || !old || !new_ || !out) {
    console.error(
      "Usage: bun scripts/update-try-run.ts --kind appimage|deb|app|nsis|msi --old <package> --new <package> --out <folder> [--cells now,at_quit,…] [--small-cache <folder>] [--released <package> --released-version <version>] [--within <minutes>]",
    );
    process.exit(2);
  }
  const cells = option("cells")?.split(",").filter(Boolean) as
    | Cell[]
    | undefined;
  const unknown = cells?.filter((c) => !CELLS.includes(c));
  if (unknown?.length) {
    console.error(
      `unknown cells: ${unknown.join(", ")}; known: ${CELLS.join(", ")}`,
    );
    process.exit(2);
  }
  const withinSaid = option("within");
  const within = withinSaid === null ? null : Number(withinSaid);
  if (within !== null && !(within > 0)) {
    console.error(`--within takes minutes, not ${withinSaid}`);
    process.exit(2);
  }
  main({
    kind,
    old,
    new: new_,
    out: resolve(out),
    cells: cells ?? null,
    smallCache: option("small-cache"),
    released: option("released"),
    releasedVersion: option("released-version"),
    within: within ?? null,
  }).then(
    (ok) => process.exit(ok ? 0 : 1),
    (error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exit(1);
    },
  );
}
