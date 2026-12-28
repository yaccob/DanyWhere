// scripts/flow-coverage.ts — Which lines of today's dictation flow the comparison runs
//
// The flow of a dictation is to be replaced. The tests under
// src-tauri/crates/danywhere-core/src/transcription_coordinator/side_by_side/
// play the same keys through today's flow and the new one; a line of today's
// that none of them runs isn't compared. This builds the core's tests with
// coverage, runs only those of the comparison, with today's flow alone, and says for each file that
// decides something during a dictation how many of its lines and regions ran.
// A region is a piece of code between two branches: one that never ran is a
// branch never taken.
//
// Every region that never ran needs an answer in scripts/flow-coverage.tsv: a
// line of tab-separated fields
//
//   file  function  code  kind  why
//
// with the file below src-tauri/crates/danywhere-core/src/, the function as
// `--missing` prints it, a piece of the region's first line that tells it from
// others in that function (`*` for all of the function's), one of KINDS and
// the reason. The script fails on a region without an answer, and on an answer
// no region needs any more. No answer says that a place is fine: `open` and
// `elsewhere` are what still has to be looked at before the flow is replaced.
//
// Tests inside the files (`#[cfg(test)]`) don't count. The numbers are those
// of the system it runs on; code under a `cfg` for another isn't compiled and
// so isn't in them.
//
// Run with (from the repository's root; the build takes a while the first time):
//   bun scripts/flow-coverage.ts                # the table, and what lacks an answer
//   bun scripts/flow-coverage.ts --functions    # also a line per function
//   bun scripts/flow-coverage.ts --missing      # also every place that never ran
//   bun scripts/flow-coverage.ts --test <name>  # only the tests whose name holds this
//   bun scripts/flow-coverage.ts --play <file>  # only the sequences of a file, see side_by_side/reached.rs
//   bun scripts/flow-coverage.ts --measured     # read the last run again, run nothing
//
// It needs `rustup component add llvm-tools`.

import { spawnSync } from "child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "fs";
import { join, resolve } from "path";

/** The folder of the core's sources, from the repository's root. */
export const CORE = "src-tauri/crates/danywhere-core/src/";

/** The tests that play both flows. */
const TESTS = "transcription_coordinator::tests::side_by_side::";
/** The one of them that plays a file's sequences. */
const PLAYS = `${TESTS}proof::plays_the_sequences_of_a_file`;

/** What decides during a dictation, below CORE. */
const DECIDING = [
  /^transcription_coordinator\.rs$/,
  /^transcription_coordinator\/(?!.*tests?\b)(?!by_rules)(?!side_by_side)(?!workflow_sha256)[\w/]+\.rs$/,
  /^workflow\/(run|keys|decide)\.rs$/,
  /^key_combo\/registration\.rs$/,
];

/** What those files call, below CORE: named, for most of each runs elsewhere. */
const CALLED = [
  "app_profiles/held_key.rs",
  "end_keys.rs",
  "instruction_keys.rs",
  "key_combo/rules.rs",
  "key_sides.rs",
  "start_keys.rs",
  "workflow/commands.rs",
  "workflow/registration.rs",
  "workflow/roles.rs",
  "workflow/states.rs",
];

/** What an answer may be. */
export const KINDS = {
  system: "runs on another system, or with another keyboard library, only",
  never: "nothing leads there: a guard, or a line of the log",
  elsewhere: "the comparison has no event for it; tests of its own run it",
  open: "nobody knows yet what leads there",
} as const;
export type Kind = keyof typeof KINDS;

/** Line, column, line, column, how often it ran. */
export type Region = [number, number, number, number, number];
/** Line, column, count, has a count, begins a region, is a gap. */
export type Segment = [number, number, number, boolean, boolean, boolean];

/** The part of `llvm-cov export`'s answer that is read here. */
export interface Exported {
  data: {
    files: { filename: string; segments: Segment[] }[];
    functions: { filenames: string[]; regions: number[][] }[];
  }[];
}

export interface Place {
  file: string;
  /** The function around it, with its type: `Follow::run`. */
  name: string;
  region: Region;
  /** What stands there, its first line only, or that all of it never ran. */
  code: string;
}

export interface Answer {
  file: string;
  name: string;
  code: string;
  kind: Kind;
  why: string;
}

/** The lines of a Rust source, without what strings and comments hold, so
 * that braces can be counted. Good for rustfmt's output, not for any Rust. */
function bare(source: string): string[] {
  const blank = (text: string) => text.replace(/[^\n]/g, " ");
  return source
    .replace(
      /\/\/[^\n]*|\/\*[\s\S]*?\*\/|r#"[\s\S]*?"#|b?"(?:\\[\s\S]|[^"\\])*"|'(?:\\.[^']*|[^'\\])'/g,
      blank,
    )
    .split("\n");
}

/** The last line of the item that begins at line `from` (from 0): the one its
 * braces close at, or the one with the semicolon before any. */
function endOfItem(lines: string[], from: number): number {
  let depth = 0;
  for (let at = from; at < lines.length; at++) {
    for (const sign of lines[at]) {
      if (sign === "{") depth++;
      else if (sign === "}" && --depth === 0) return at;
      else if (sign === ";" && depth === 0) return at;
    }
  }
  return lines.length - 1;
}

/** The lines (from 1) of what is compiled for tests only. */
export function testLines(source: string): Set<number> {
  const lines = bare(source);
  const found = new Set<number>();
  // An attribute's string is blanked in `lines`, so it is read as written.
  source.split("\n").forEach((line, at) => {
    if (!/^\s*#\[cfg\((test|any\(test,.*)\)\]/.test(line)) return;
    for (let one = at; one <= endOfItem(lines, at + 1); one++)
      found.add(one + 1);
  });
  return found;
}

export interface Named {
  name: string;
  from: number;
  to: number;
}

/** Every function of a source with its lines (from 1), the type of its
 * `impl` or `trait` before its name; inner ones after those around them. */
export function functionsOf(source: string): Named[] {
  const lines = bare(source);
  const found: Named[] = [];
  let around = { name: "", to: -1 };
  lines.forEach((line, at) => {
    const block = line.match(
      /^(?:pub(?:\([\w: ]+\))? )?(?:impl(?:<[^{]*?>)? (?:[^{]* for )?|trait )(\w+(?:::\w+)*)/,
    );
    if (block) {
      around = {
        name: `${block[1].split("::").at(-1)}::`,
        to: endOfItem(lines, at),
      };
    }
    const name = line.match(/^\s*(?:pub(?:\([\w: ]+\))? )?(?:const )?fn (\w+)/);
    if (!name) return;
    found.push({
      name: (at <= around.to ? around.name : "") + name[1],
      from: at + 1,
      to: endOfItem(lines, at) + 1,
    });
  });
  return found;
}

/** The innermost function around a line. */
const around = (functions: Named[], line: number): string =>
  functions.filter((one) => one.from <= line && line <= one.to).at(-1)?.name ??
  "(outside any function)";

/** Whether each line with code ran, as `llvm-cov` counts lines: a line runs
 * as often as the busiest region that begins on it, else as the one it is in. */
export function linesRun(segments: Segment[]): Map<number, boolean> {
  const byLine = new Map<number, Segment[]>();
  for (const one of segments) {
    const here = byLine.get(one[0]);
    if (here) here.push(one);
    else byLine.set(one[0], [one]);
  }
  const run = new Map<number, boolean>();
  const last = segments.at(-1)?.[0] ?? 0;
  let within: Segment | undefined;
  for (let line = segments[0]?.[0] ?? 1; line <= last; line++) {
    const here = byLine.get(line) ?? [];
    const begins = here.filter((one) => one[3] && one[4] && !one[5]);
    const skipped = here.length > 0 && !here[0][3] && here[0][4];
    if (!skipped && (within?.[3] || begins.length > 0)) {
      const most = Math.max(
        within?.[3] ? within[2] : 0,
        ...begins.map((one) => one[2]),
      );
      run.set(line, most > 0);
    }
    within = here.at(-1) ?? within;
  }
  return run;
}

export interface Counted {
  lines: [ran: number, all: number];
  regions: [ran: number, all: number];
}

export interface Measured {
  files: Map<string, Counted>;
  functions: Map<string, Counted>;
  /** What never ran; of a region within another that didn't, the outer, and
   * of a function that never ran, one for all of it. */
  missing: Place[];
}

const nothing = (): Counted => ({ lines: [0, 0], regions: [0, 0] });

function add(counted: Counted, of: keyof Counted, ran: boolean) {
  counted[of][0] += Number(ran);
  counted[of][1] += 1;
}

/** The regions of `file` in every function, those of a generic function's
 * several copies counted together. */
function regionsOf(exported: Exported, path: string): Region[] {
  const all = new Map<string, Region>();
  for (const one of exported.data.flatMap((data) => data.functions)) {
    for (const [l1, c1, l2, c2, count, file, , kind] of one.regions) {
      // Kind 0 is code; the others are gaps, skipped text and branches.
      if (kind !== 0 || one.filenames[file] !== path) continue;
      const key = [l1, c1, l2, c2].join(":");
      const known = all.get(key);
      if (known) known[4] += count;
      else all.set(key, [l1, c1, l2, c2, count]);
    }
  }
  return [...all.values()].sort(
    (a, b) => a[0] - b[0] || a[1] - b[1] || b[2] - a[2] || b[3] - a[3],
  );
}

const holds = (outer: Region, inner: Region): boolean =>
  (outer[0] < inner[0] || (outer[0] === inner[0] && outer[1] <= inner[1])) &&
  (outer[2] > inner[2] || (outer[2] === inner[2] && outer[3] >= inner[3]));

/** Where the lines of the log stand in a source, from the bracket on that
 * opens after `debug!` or the like: line, column, line, column. */
export function logLines(source: string): Region[] {
  const lines = bare(source);
  const found: Region[] = [];
  lines.forEach((line, at) => {
    const macro = line.match(/\b(?:trace|debug|info|warn|error)!\(/);
    if (!macro) return;
    const from = macro.index! + macro[0].length;
    let depth = 1;
    for (let one = at; one < lines.length; one++) {
      for (let c = one === at ? from : 0; c < lines[one].length; c++) {
        if (lines[one][c] === "(") depth++;
        if (lines[one][c] === ")" && --depth === 0) {
          found.push([at + 1, from + 1, one + 1, c + 1, 0]);
          return;
        }
      }
    }
  });
  return found;
}

/** What ran of `sources` (by path below CORE), told by `exported`, whose
 * paths begin with `root`. */
export function measure(
  exported: Exported,
  sources: Map<string, string>,
  root: string,
): Measured {
  const measured: Measured = {
    files: new Map(),
    functions: new Map(),
    missing: [],
  };
  const files = exported.data.flatMap((data) => data.files);
  for (const [file, source] of sources) {
    const path = root + file;
    const segments = files.find((one) => one.filename === path)?.segments;
    // Without a function of its own, a file has nothing to run.
    if (!segments) continue;
    const text = source.split("\n");
    const tests = testLines(source);
    const logs = logLines(source);
    const functions = functionsOf(source);
    const counted = nothing();
    measured.files.set(file, counted);
    const of = (line: number): Counted => {
      const key = `${file}\t${around(functions, line)}`;
      const known = measured.functions.get(key) ?? nothing();
      measured.functions.set(key, known);
      return known;
    };
    for (const [line, ran] of linesRun(segments)) {
      if (tests.has(line)) continue;
      add(counted, "lines", ran);
      add(of(line), "lines", ran);
    }
    let outer: Region | undefined;
    const never: [Region, string][] = [];
    for (const region of regionsOf(exported, path)) {
      if (tests.has(region[0])) continue;
      const ran = region[4] > 0;
      add(counted, "regions", ran);
      add(of(region[0]), "regions", ran);
      if (ran || (outer && holds(outer, region))) continue;
      // The tests write no log, so what a line of it says is never worked
      // out. That the line was come by tells the region it stands in.
      if (logs.some((one) => holds(one, region))) continue;
      outer = region;
      never.push([region, around(functions, region[0])]);
    }
    const whole = new Set<string>();
    for (const [region, name] of never) {
      const [l1, c1, l2, c2] = region;
      // Of a function that never ran at all, its first line says it.
      const all = measured.functions.get(`${file}\t${name}`)?.regions[0] === 0;
      if (all && whole.has(name)) continue;
      if (all) whole.add(name);
      const one = text[l1 - 1].slice(c1 - 1, l1 === l2 ? c2 - 1 : undefined);
      const code = all ? "(all of it)" : one.trim();
      measured.missing.push({ file, name, region, code });
    }
  }
  return measured;
}

/** The answers in the text of the file, a problem per line that is none. */
export function readAnswers(text: string): {
  answers: Answer[];
  problems: string[];
} {
  const answers: Answer[] = [];
  const problems: string[] = [];
  text.split("\n").forEach((line, at) => {
    if (line.trim() === "" || line.startsWith("#")) return;
    const [file, name, code, kind, why, ...more] = line.split("\t");
    if (!code || !why?.trim() || more.length > 0) {
      problems.push(`line ${at + 1}: not five fields with a tab between`);
    } else if (!(kind in KINDS)) {
      problems.push(
        `line ${at + 1}: ${kind} is none of ${Object.keys(KINDS).join(", ")}`,
      );
    } else {
      answers.push({ file, name, code, kind: kind as Kind, why });
    }
  });
  return { answers, problems };
}

/** Each place with its answer, and the answers no place needs. One for the
 * place itself goes before one for the whole function. */
export function answered(
  missing: Place[],
  answers: Answer[],
): { places: [Place, Answer | undefined][]; idle: Answer[] } {
  const used = new Set<Answer>();
  const places = missing.map((place): [Place, Answer | undefined] => {
    const here = answers.filter(
      (one) => one.file === place.file && one.name === place.name,
    );
    const answer =
      here.find((one) => one.code !== "*" && place.code.includes(one.code)) ??
      here.find((one) => one.code === "*");
    if (answer) used.add(answer);
    return [place, answer];
  });
  return { places, idle: answers.filter((one) => !used.has(one)) };
}

const share = ([ran, all]: [number, number]): string =>
  `${ran}/${all}`.padStart(11) +
  `${all === 0 ? 100 : Math.floor((100 * ran) / all)} %`.padStart(7);

export function table(rows: Map<string, Counted>): string {
  const wide = Math.max(...[...rows.keys()].map((name) => name.length), 5);
  const sum = nothing();
  const lines = [...rows].map(([name, one]) => {
    for (const of of ["lines", "regions"] as const) {
      sum[of][0] += one[of][0];
      sum[of][1] += one[of][1];
    }
    return `${name.padEnd(wide)}${share(one.lines)}${share(one.regions)}`;
  });
  return [
    `${"".padEnd(wide)}${"lines ran".padStart(18)}${"regions ran".padStart(18)}`,
    ...lines,
    `${"all".padEnd(wide)}${share(sum.lines)}${share(sum.regions)}`,
  ].join("\n");
}

/** Runs a program and hands back what it prints. Where it fails, the script
 * ends, or goes on without a word of it where `goesOn` takes that. */
function run(
  program: string,
  args: string[],
  options: {
    cwd?: string;
    env?: Record<string, string>;
    shown?: boolean;
    goesOn?: () => void;
  } = {},
): string {
  const done = spawnSync(program, args, {
    cwd: options.cwd,
    env: { ...process.env, ...options.env },
    stdio: ["ignore", options.shown ? "inherit" : "pipe", "inherit"],
    encoding: "utf8",
    maxBuffer: 1 << 30,
  });
  // Killed, it has no status: what it ran isn't written then.
  if (typeof done.status === "number" && done.status !== 0 && options.goesOn) {
    options.goesOn();
  } else if (done.status !== 0) {
    console.error(
      `${program} ${args.join(" ")}: ${done.error?.message ?? `exit code ${done.status}`}`,
    );
    process.exit(1);
  }
  return done.stdout ?? "";
}

const where = ({ file, region, name, code }: Place): string =>
  `${CORE}${file}:${region[0]}  ${name}  ${code}`;

function main(args: string[]): number {
  const root = resolve(import.meta.dir, "..");
  const tauri = join(root, "src-tauri");
  const work = join(tauri, "target/flow-coverage");
  const profile = join(work, "flow.profdata");
  const flags = ["--functions", "--missing", "--measured"];
  const named = new Map<string, string>();
  for (let at = 0; at < args.length; at++) {
    if (flags.includes(args[at])) continue;
    if (!["--test", "--play"].includes(args[at]) || !args[at + 1]) {
      console.error(
        `usage: bun scripts/flow-coverage.ts [${flags.join("] [")}] [--test <name> | --play <file>]`,
      );
      return 2;
    }
    named.set(args[at], args[++at]);
  }
  const plays = named.get("--play");
  const only = plays === undefined ? named.get("--test") : PLAYS;

  const host = run("rustc", ["-vV"]).match(/^host: (.+)$/m)![1];
  const sysroot = run("rustc", ["--print", "sysroot"]).trim();
  const tool = (name: string) =>
    join(sysroot, "lib/rustlib", host, "bin", name + (process.platform === "win32" ? ".exe" : "")); // prettier-ignore
  if (!existsSync(tool("llvm-cov"))) {
    console.error("llvm-cov is missing: rustup component add llvm-tools");
    return 1;
  }

  // With --target, build scripts and macros go without coverage.
  const built = run(
    "cargo",
    [
      ...["test", "-p", "danywhere-core", "--lib", "--no-run"],
      ...["--target", host, "--message-format=json-render-diagnostics"],
    ],
    {
      cwd: tauri,
      env: {
        CARGO_TARGET_DIR: work,
        CARGO_PROFILE_DEV_DEBUG: "0",
        CARGO_PROFILE_TEST_DEBUG: "0",
        RUSTFLAGS: "-C instrument-coverage",
      },
    },
  );
  const program = built
    .split("\n")
    .filter((line) => line.startsWith("{"))
    .map((line) => JSON.parse(line).executable)
    .findLast((path) => typeof path === "string");
  if (!program) {
    console.error("cargo named no test program");
    return 1;
  }
  let failed = false;
  if (!args.includes("--measured")) {
    const raw = join(work, "raw");
    rmSync(raw, { recursive: true, force: true });
    mkdirSync(raw, { recursive: true });
    const tests = plays
      ? [PLAYS, "--ignored", "--nocapture"]
      : [only ?? TESTS];
    // None by that name would pass, with nothing measured.
    if (!run(program, [...tests, "--list"]).includes(": test")) {
      console.error(`no test is named ${tests[0]}`);
      return 1;
    }
    const cwd = join(tauri, "crates/danywhere-core");
    const file = plays ? { DANYWHERE_PLAY: resolve(plays) } : {};
    const env = {
      LLVM_PROFILE_FILE: join(raw, "%p-%m.profraw"),
      // The two flows share code: what the new one runs of it isn't measured.
      DANYWHERE_TODAY_ALONE: "1",
      ...file,
    };
    const goesOn = () => {
      failed = true;
    };
    // One at a time and behind all else, for it takes a while: other builds on
    // the computer go first.
    const calm = process.platform === "win32" ? [] : ["nice", "-n", "19"];
    const [first, ...rest] = [...calm, program, ...tests, "--test-threads=1"];
    run(first, rest, { cwd, env, shown: true, goesOn });
    const profiles = readdirSync(raw).map((one) => join(raw, one));
    run(tool("llvm-profdata"), ["merge", "-sparse", "-o", profile, ...profiles]); // prettier-ignore
  }

  const below = join(root, CORE);
  const all = readdirSync(below, { recursive: true, encoding: "utf8" })
    .map((one) => one.replaceAll("\\", "/"))
    .sort();
  const read = (files: string[]) =>
    new Map(files.map((one) => [one, readFileSync(join(below, one), "utf8")]));
  const deciding = all.filter((one) => DECIDING.some((of) => of.test(one)));
  const called = all.filter((one) => CALLED.includes(one));
  const exported: Exported = JSON.parse(
    run(tool("llvm-cov"), [
      ...["export", "-format=text", `-instr-profile=${profile}`, program],
      ...[...deciding, ...called].map((one) => join(below, one)),
    ]),
  );
  const measured = measure(exported, read(deciding), below);
  console.log(`What decides during a dictation\n${table(measured.files)}`);
  const beside = measure(exported, read(called), below);
  console.log(
    `\nWhat it calls (much of it serves the pages and the settings too)\n${table(beside.files)}`,
  );
  if (args.includes("--functions")) {
    const names = (rows: Map<string, Counted>) =>
      new Map([...rows].map(([key, one]) => [key.replace("\t", "  "), one]));
    console.log(`\n${table(names(measured.functions))}`);
    console.log(`\n${table(names(beside.functions))}`);
  }
  if (failed)
    console.log(
      "\nA test failed: what it didn't come to play is missing in these numbers.",
    );
  if (only) {
    if (args.includes("--missing"))
      for (const one of measured.missing) console.log(where(one));
    console.log(`\nOnly the tests named ${only} ran: no answer is looked at.`);
    return 0;
  }

  const file = join(root, "scripts/flow-coverage.tsv");
  const { answers, problems } = readAnswers(readFileSync(file, "utf8"));
  const { places, idle } = answered(measured.missing, answers);
  const count = (kind?: Kind) =>
    places.filter(([, answer]) => answer?.kind === kind).length;
  console.log(`\n${places.length} places never ran`);
  for (const [kind, says] of Object.entries(KINDS))
    console.log(`${String(count(kind as Kind)).padStart(5)} ${kind}: ${says}`);
  const told = ([place, answer]: [Place, Answer | undefined]) =>
    where(place) +
    (answer ? `\n      ${answer.kind}: ${answer.why}` : "");
  if (args.includes("--missing")) console.log(places.map(told).join("\n"));
  const without = places.filter(([, answer]) => !answer);
  for (const one of without) problems.push(`no answer: ${told(one)}`);
  for (const one of idle)
    problems.push(
      `nothing needs it any more: ${one.file}  ${one.name}  ${one.code}`,
    );
  if (problems.length > 0) {
    console.error(
      `\n${problems.length} problems with scripts/flow-coverage.tsv:\n${problems.join("\n")}`,
    );
    return 1;
  }
  return 0;
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
