// scripts/dictation-run.ts — One ordinary dictation from start to end in the
// running app, case by case, for every candidate before it goes to a computer
//
// scripts/dictation-run.sh builds what this needs and calls it; a person can
// call it the same way with a debug build of their own:
//
//   bun scripts/dictation-run.ts --app <program> --live-host <program>
//        --model <file.gguf> --model-id <catalog id> --audio <16 kHz WAV>
//        --expect "<the words spoken>" --out <folder> [--cases 1,2,3,4,5,6,7]
//        [--text-within <ms>]   (how long a case waits for a text, 120000)
//        [--times '{"afterAudio":200,…}']   (any of TIMES, for a stand-in)
//
// --app is the program of a **debug build with the bundle identifier of the
// test build Dev** (com.pais.handy.dev): only a debug build opens the door
// (`DANYWHERE_UPDATE_TRY_DRIVE`, src-tauri/src/app_ports/update_install/drive.rs)
// and only a test build plays `DANYWHERE_TEST_AUDIO_FILE` in the
// microphone's place (src-tauri/crates/danywhere-core/src/test_audio.rs).
//
// It starts the app with a home of its own under --out, empty but for a
// settings file that ends the onboarding, chooses --model (linked into the
// models folder), English, handy-keys for the shortcuts and no update
// looks; nothing is signed in, no key and no server is set, so nothing
// leaves the computer. It runs as with Accessibility: it never takes
// onboarding's way without it, so the dictation shortcuts stay registered
// during a locked recording, as for a person who granted it. It has the
// shortcuts registered as the page does once the permissions are there
// (`shortcuts`), which a start leaves to the page where macOS grants
// neither Accessibility nor the microphone, and adds a hold shortcut alone
// on ALONE_KEYS through the settings page's command (`set hold_keys`).
//
// THE WAY OF THE KEYS. No real key is pressed: macOS doesn't let a process
// without Accessibility send one, nor a script grant it. While the door is
// open, a debug build plays handy-keys in memory (src-tauri/src/shortcut/
// door/memory.rs): its registrations are kept there, without an event tap,
// and the door presses a combination only where it is registered now, to
// that binding, through handy-keys' rules (a tap-through hold shortcut's
// Pressed, then Tapped before its hold time or Held after it, paused while
// a recording shows) and its log line into the shortcut handler. A press is
// one command (`press <combination> <ms>`), which the door holds itself, so
// a tap stays a tap however late the door looks at its folder. What that
// leaves unchecked: the keyboard itself and the system's event tap (another
// key during a held-back press, a tapped key handed on to the application),
// and Accessibility's way of inserting into another application's text
// field: macOS doesn't grant it to the run, so the paste's keys
// (Enigo) aren't set up and the paste fails; History's column `delivered`
// says what became of each text. Only forward_typed_keys has the door note
// the paste instead of sending it (`paste memory`), so that its order isn't
// spoilt by a paste macOS refuses.
//
// ONE CASE NEVER SPOILS THE NEXT. Before a case the run asks the app's
// phase (the door's `phase`): a case that doesn't find it at rest fails and
// isn't driven. After a case it waits for rest, and where the app doesn't
// come to rest it cancels what runs (the door's `cancel`, as Escape or the
// tray hand it over) and waits again; where even that fails, the cases
// after it aren't run.
//
// The cases (`CASES`), each with the time from its end to the text in
// History, the entry, and every warning and error of the app's log in it:
//   1 tap_then_end     the start combination tapped, the speech, the end
//                      on the same combination tapped (the factory's end)
//   2 hold             the start combination held past the hold time over
//                      the speech, then released
//   3 short_hold_alone a hold shortcut alone pressed shorter than the hold
//                      time: no text, no entry, no line naming the key
//   4 escape           tapped to start, Escape during the recording: no
//                      text, no entry
//   5 two_in_a_row     two dictations of case 1, the second started right
//                      after the end of the first, before its text is in
//   6 release_while_processing
//                      the end of case 1 pressed and released only once the
//                      app processes the dictation (the phase Processing),
//                      three seconds of rest, then the next tap must start
//                      a dictation, which ends as case 1's. The door
//                      releases the end itself as soon as the coordinator
//                      says Processing (`end_released_in_processing`);
//                      where the release still came later, the case tries
//                      again with a dictation of its own, ATTEMPTS at most
//   7 forward_typed_keys
//                      "Forward Typed Keys" switched on (macOS only; skipped
//                      where it can't work): two keys typed during the
//                      recording, the end on an end key of the run's own
//                      that appends a text (END_KEYS), three keys typed
//                      right after its press; then a second dictation with
//                      two keys typed, cancelled with Escape. No keyboard
//                      reaches the app here: the door plays handy-keys'
//                      sluice in memory (src-tauri/src/shortcut/door/
//                      sluice.rs), types keys into it by their number only,
//                      and notes in its state (door/state.jsonl, `sluice`
//                      and `paste`) how the app closes and opens it and
//                      when it pastes. The rule (the user's, of
//                      2026-12-18): the text, then what the end key
//                      appends, then every key typed in the order typed,
//                      before the end key or after it; a cancel lets
//                      everything out (FORWARD_EXPECTED, `forwardOrder`).
//                      Unchecked: the real sluice in the event tap, which
//                      keys act at once (commands, window switches, clicks),
//                      and the keys' way into a real text field
//
// History is looked at every 100 ms from a case's start on, while its keys
// are still driven, so "end → text" is each end's own, also in a case of
// two dictations.
//
// It writes results.json and summary.md into --out, with the app's logs and
// a copy of History, and ends every process it started, also when a case
// fails. Exit 1 when a case failed, 2 on wrong use.

import { spawn } from "child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "fs";
import { basename, join, resolve } from "path";
import { Database } from "bun:sqlite";
import { doorLines, tailOf, type DoorLine } from "./update-try-run";

/** The test build Dev's bundle identifier (TEST_BUILD_IDENTIFIERS). */
export const IDENTIFIER = "com.pais.handy.dev";

/** The hold shortcut alone this run adds: a combination no factory list
 * has on any system. */
export const ALONE_KEYS = "ctrl+alt+h";
export const ALONE_ID = "dictation_run_alone";

/** forward_typed_keys' end key: a combination no factory list has, which
 * appends a text (the "Append" syntax: a space and a plus). */
export const END_KEYS = "ctrl+alt+e";
export const END_ID = "dictation_run_end";
const END_APPENDS = "\\s+";
/** Keys typed during the recording, after the end key's press, and in the
 * dictation cancelled. */
const TYPED_DURING = 2;
const TYPED_AFTER_END = 3;
const TYPED_CANCELLED = 2;

/** The order of the sluice and the paste the rule wants, per dictation of
 * forward_typed_keys, in the door's words (`doorNotes`) as `forwardOrder`
 * reads them: the text with what the end key appends, then every key
 * typed, before the end key and after it, in the order typed. */
export const FORWARD_EXPECTED = [
  {
    dictation: "ended on the end key with keys typed",
    expected: [
      "close",
      `typed ${TYPED_DURING} held`,
      `typed ${TYPED_AFTER_END} held`,
      "paste text with append",
      `out ${TYPED_DURING + TYPED_AFTER_END} all`,
    ],
  },
  {
    dictation: "cancelled with Escape",
    expected: [
      "close",
      `typed ${TYPED_CANCELLED} held`,
      `out ${TYPED_CANCELLED} all`,
    ],
  },
];

/** release_while_processing: how many dictations try to meet Processing. */
const ATTEMPTS = 3;

export const CASES = [
  "tap_then_end",
  "hold",
  "short_hold_alone",
  "escape",
  "two_in_a_row",
  "release_while_processing",
  "forward_typed_keys",
] as const;
export type Case = (typeof CASES)[number];

/** At most this share of the expected words may be wrong. */
export const MAX_WORD_ERROR = 0.25;

/** Every time the run waits by, in milliseconds. These are the real run's;
 * --times '{"afterAudio":200,…}' sets some of them for a run against a
 * stand-in (scripts/dictation-run.test.ts), which answers at once. */
export const TIMES = {
  /** How long the speech plays past the audio's own length before the
   * end: the file plays at a recording's pace from the recording's start. */
  afterAudio: 1500,
  /** A tap: well under the hold time. */
  tap: 80,
  /** How long a case waits for a text in History after its end
   * (--text-within). */
  textWithin: 120_000,
  /** How long the app may take to come to rest after a case, before what
   * runs is cancelled, and after the cancel. */
  restWithin: 20_000,
  restAfterCancel: 15_000,
  /** How long a case without a text waits for anything to turn up. */
  quietFor: 6_000,
  /** How long a case with texts waits after the last came, for one too
   * many. */
  afterText: 1_500,
  /** How often History is looked at while a case runs: the resolution of
   * "end → text". */
  watchEvery: 100,
  /** How often the door's answers and the app's phase are looked at. */
  doorEvery: 50,
  restEvery: 250,
  registeredEvery: 200,
  /** escape and forward_typed_keys: how long the recording runs before
   * Escape, and how long the last release may take after a cancel. */
  beforeEscape: 3_000,
  beforeEscapeTyped: 1_500,
  lastRelease: 500,
  /** release_while_processing: how long the end's press may wait for the
   * phase Processing, the rest after it, and how long the next press may
   * take to start a recording. */
  processingWithin: 5_000,
  restBeforeNext: 3_000,
  startsWithin: 3_000,
  /** A pause between cases, so that one's end never meets the next's
   * start. */
  betweenCases: 2_000,
};
export type Times = typeof TIMES;

/** TIMES with what `text` (JSON) sets; null where it names a time that
 * isn't one or a value that is no time. */
export function timesOf(text: string | null): Times | null {
  if (!text) return { ...TIMES };
  let given: unknown;
  try {
    given = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof given !== "object" || given === null || Array.isArray(given))
    return null;
  const times = { ...TIMES };
  for (const [name, value] of Object.entries(given)) {
    if (!(name in TIMES) || typeof value !== "number" || !(value >= 0))
      return null;
    times[name as keyof Times] = value;
  }
  return times;
}

/** The times of this run, set once by `main`. */
let T: Times = { ...TIMES };

export class Failed extends Error {}
/** A case not driven, since the app wasn't at rest before it. */
class NotAtRest extends Error {}

// --- what is read ---------------------------------------------------------

export function words(text: string): string[] {
  return text.toLowerCase().match(/[\p{L}\p{N}']+/gu) ?? [];
}

/** The share of `expected`'s words `found` has wrong: the word edit
 * distance over the expected count (1 where nothing was expected but
 * something found). */
export function wordError(expected: string, found: string): number {
  const a = words(expected);
  const b = words(found);
  if (a.length === 0) return b.length === 0 ? 0 : 1;
  let row = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      next[j] = Math.min(
        row[j] + 1,
        next[j - 1] + 1,
        row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1),
      );
    }
    row = next;
  }
  return row[b.length] / a.length;
}

export type LogLine = {
  atMs: number;
  target: string;
  level: string;
  text: string;
};

const LOG_LINE =
  /^\[(\d{4}-\d{2}-\d{2})\]\[(\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?)\]\[([^\]]*)\]\[([A-Z]+)\] ?(.*)$/;

/** The app's log lines (src-tauri/src/logging.rs, `line`: UTC to the
 * millisecond); a line without a head of its own belongs to the line
 * before it. */
export function logLines(text: string): LogLine[] {
  const lines: LogLine[] = [];
  for (const raw of text.split("\n")) {
    const found = LOG_LINE.exec(raw);
    if (found) {
      lines.push({
        atMs: Date.parse(`${found[1]}T${found[2]}Z`),
        target: found[3],
        level: found[4],
        text: found[5],
      });
    } else if (raw.trim() && lines.length) {
      lines[lines.length - 1].text += `\n${raw}`;
    }
  }
  return lines;
}

export function between(lines: LogLine[], from: number, to: number) {
  return lines.filter((line) => line.atMs >= from && line.atMs <= to);
}

/** Warnings and errors, but not the door's own warning that it is open. */
export function problems(lines: LogLine[]): LogLine[] {
  return lines.filter(
    (line) =>
      (line.level === "WARN" || line.level === "ERROR") && !isDoorLine(line),
  );
}

export function isDoorLine(line: LogLine): boolean {
  return line.text.includes("try-out's door");
}

/** Lines that name a key by any of `names`, the door's own left out. */
export function linesNaming(lines: LogLine[], names: string[]): LogLine[] {
  const wanted = names.filter(Boolean).map((name) => name.toLowerCase());
  return lines.filter(
    (line) =>
      !isDoorLine(line) &&
      wanted.some((name) => line.text.toLowerCase().includes(name)),
  );
}

export function show(line: LogLine): string {
  return `${new Date(line.atMs).toISOString().slice(11, 23)} [${line.level}] ${line.text.split("\n")[0]}`;
}

export type EndKey = {
  id: string;
  name: string;
  shortcut: string;
  append_text: string;
  send_context: boolean;
  post_processes: boolean;
  prompt_id: string;
  send_collected_context: boolean;
};

/** `holds` with a hold shortcut alone on `keys` added (inserting at once,
 * appending nothing), or as they are where it is there already. */
export function withHoldAlone(holds: EndKey[], keys: string): EndKey[] {
  if (holds.some((hold) => hold.id === ALONE_ID)) return holds;
  return [
    ...holds,
    {
      id: ALONE_ID,
      name: "",
      shortcut: keys,
      append_text: "",
      send_context: false,
      post_processes: false,
      prompt_id: "",
      send_collected_context: false,
    },
  ];
}

/** `ends` with the run's own end key on END_KEYS added, or as they are. */
export function withRunEnd(ends: EndKey[]): EndKey[] {
  if (ends.some((end) => end.id === END_ID)) return ends;
  return [
    ...ends,
    {
      id: END_ID,
      name: "",
      shortcut: END_KEYS,
      append_text: END_APPENDS,
      send_context: false,
      post_processes: false,
      prompt_id: "",
      send_collected_context: false,
    },
  ];
}

/** The door's notes as the rule reads them: the text followed right away
 * by what the end key appends counted as one paste. */
export function forwardOrder(said: string[]): string[] {
  const out: string[] = [];
  for (const one of said) {
    if (one === "paste append" && out.at(-1) === "paste text") {
      out[out.length - 1] = "paste text with append";
      continue;
    }
    out.push(one);
  }
  return out;
}

/** The door's notes of the sluice and the paste, in its words. */
export function doorNotes(lines: Record<string, unknown>[]): string[] {
  const said: string[] = [];
  for (const line of lines) {
    if (line.kind === "sluice") said.push(String(line.said));
    if (line.kind !== "paste") continue;
    if (line.part === "text")
      said.push(
        Number(line.append_chars) > 0 ? "paste text with append" : "paste text",
      );
    else if (line.part === "append") said.push("paste append");
    else said.push(`paste keys ${line.count}`);
  }
  return said;
}

export type Entry = {
  id: number;
  file_name: string;
  timestamp: number;
  transcription_text: string;
  post_processed_text: string | null;
  delivered: string | null;
};

/** History's entries, read from a copy of its files, so that the app's
 * database is never locked by us. */
export function readHistory(dataDir: string, scratch: string): Entry[] {
  const db = join(dataDir, "history.db");
  if (!existsSync(db)) return [];
  mkdirSync(scratch, { recursive: true });
  const copy = join(scratch, "history-read.db");
  for (const suffix of ["", "-wal", "-shm"]) {
    rmSync(copy + suffix, { force: true });
    if (existsSync(db + suffix)) copyFileSync(db + suffix, copy + suffix);
  }
  const database = new Database(copy, { readonly: true });
  try {
    const rows = database
      .query("SELECT * FROM transcription_history ORDER BY id")
      .all() as Record<string, unknown>[];
    return rows.map((row) => ({
      id: Number(row.id),
      file_name: String(row.file_name ?? ""),
      timestamp: Number(row.timestamp ?? 0),
      transcription_text: String(row.transcription_text ?? ""),
      post_processed_text:
        row.post_processed_text == null
          ? null
          : String(row.post_processed_text),
      delivered: row.delivered == null ? null : String(row.delivered),
    }));
  } catch {
    // Being created; the next read sees it.
    return [];
  } finally {
    database.close();
  }
}

// --- what a case found ----------------------------------------------------

export type Found = {
  case: Case;
  /** How the keys went, in words (always the door here). */
  way: string;
  expected: string | null;
  texts: string[];
  entries: Entry[];
  /** When each end came, in milliseconds of the wall clock: the door's
   * press (or release, for a hold) that ended a dictation. */
  ends: number[];
  /** Milliseconds from each end to its text in History. */
  endToText: (number | null)[];
  /** Milliseconds from each end to History's note of its delivery. */
  endToDelivered: (number | null)[];
  problems: string[];
  keyLines: string[];
  alive: boolean;
  notes: string[];
  /** Why the case couldn't be driven to its end, if it couldn't. */
  driveError: string | null;
  /** The phase the app was in before the case where it wasn't at rest;
   * `null` at rest. */
  restBefore: string | null;
  /** release_while_processing: the phase the end's release came in;
   * `null` for the other cases and where it never came. */
  releasedIn: string | null;
  /** How many dictations should have given a text. */
  dictations: number;
  /** forward_typed_keys: the sluice's and the paste's order per dictation. */
  sluice: { dictation: string; expected: string[]; seen: string[] }[];
  /** Why the case can't run here, where it can't; it then fails nothing. */
  skipped: string | null;
};

export type Verdict = { case: Case; ok: boolean; why: string[] };

/** Whether a case came out as it should. */
export function judge(found: Found): Verdict {
  const why: string[] = [];
  if (found.skipped !== null) return { case: found.case, ok: true, why };
  if (found.restBefore !== null)
    why.push(
      `the app wasn't at rest before the case (${found.restBefore}), so it wasn't driven`,
    );
  const wantsText = found.expected !== null;
  const wanted = wantsText ? found.dictations : 0;
  if (found.driveError)
    why.push(`the case couldn't be driven: ${found.driveError}`);
  if (!found.alive) why.push("the app didn't live to the end of the case");
  if (found.entries.length !== wanted)
    why.push(`${found.entries.length} new History entries, expected ${wanted}`);
  if (wantsText) {
    found.texts.forEach((text, at) => {
      const error = wordError(found.expected ?? "", text);
      if (error > MAX_WORD_ERROR)
        why.push(
          `text ${at + 1}: ${Math.round(error * 100)} % of the words wrong: ${JSON.stringify(text)}`,
        );
    });
    if (found.texts.length < wanted)
      why.push(`${found.texts.length} texts in History, expected ${wanted}`);
  } else if (found.texts.some((text) => text.trim())) {
    why.push(`a text came out: ${JSON.stringify(found.texts)}`);
  }
  if (
    found.case === "release_while_processing" &&
    !found.releasedIn?.startsWith("Processing")
  )
    why.push(
      `the end's release came in ${found.releasedIn ?? "no phase read"}, not during Processing: the order of the case wasn't played`,
    );
  if (found.case === "forward_typed_keys") {
    if (found.sluice.length !== FORWARD_EXPECTED.length)
      why.push(
        `the sluice was read for ${found.sluice.length} dictations, expected ${FORWARD_EXPECTED.length}`,
      );
    for (const one of found.sluice)
      if (
        JSON.stringify(forwardOrder(one.seen)) !== JSON.stringify(one.expected)
      )
        why.push(
          `the sluice's order for the dictation ${one.dictation}: ${JSON.stringify(one.seen)}, expected ${JSON.stringify(one.expected)}`,
        );
  }
  if (found.case === "short_hold_alone" && found.keyLines.length)
    why.push(`${found.keyLines.length} line(s) of the log name the key`);
  return { case: found.case, ok: why.length === 0, why };
}

function seconds(ms: number | null): string {
  return ms === null ? "–" : `${(ms / 1000).toFixed(2)} s`;
}

export function summary(
  found: Found[],
  verdicts: Verdict[],
  head: string[],
): string {
  const out = ["# Dictation run", "", ...head, ""];
  out.push("| case | verdict | way | end → text | end → delivered | entries |");
  out.push("| --- | --- | --- | --- | --- | --- |");
  found.forEach((f, at) => {
    const v = verdicts[at];
    const verdict = f.skipped !== null ? "skipped" : v.ok ? "ok" : "FAILED";
    out.push(
      `| ${f.case} | ${verdict} | ${f.way} | ${f.endToText.map(seconds).join(", ") || "–"} | ${f.endToDelivered.map(seconds).join(", ") || "–"} | ${f.entries.length} |`,
    );
  });
  for (const v of verdicts.slice(found.length))
    out.push(`| ${v.case} | NOT RUN | – | – | – | – |`);
  for (const [at, f] of found.entries()) {
    const v = verdicts[at];
    out.push(
      "",
      `## ${f.case}: ${f.skipped !== null ? "skipped" : v.ok ? "ok" : "FAILED"}`,
      "",
    );
    if (f.skipped !== null) out.push(`- skipped: ${f.skipped}`);
    for (const reason of v.why) out.push(`- FAILED: ${reason}`);
    out.push(`- way: ${f.way}`);
    out.push(
      `- before the case: ${f.restBefore === null ? "at rest" : `not at rest (${f.restBefore})`}`,
    );
    if (f.case === "release_while_processing")
      out.push(`- the end's release came in: ${f.releasedIn ?? "–"}`);
    for (const one of f.sluice)
      out.push(
        `- sluice and paste, ${one.dictation}: ${one.seen.join(" → ") || "nothing"}${JSON.stringify(forwardOrder(one.seen)) === JSON.stringify(one.expected) ? "" : ` (expected: ${one.expected.join(" → ")})`}`,
      );
    out.push(
      `- expected: ${f.expected === null ? "no text, no entry" : JSON.stringify(f.expected)}`,
    );
    f.texts.forEach((text, n) =>
      out.push(`- found ${n + 1}: ${JSON.stringify(text)}`),
    );
    for (const entry of f.entries)
      out.push(
        `- History entry ${entry.id}: ${entry.file_name}, delivered ${entry.delivered ?? "(nothing noted)"}`,
      );
    for (const n of f.notes) out.push(`- ${n}`);
    out.push(`- warnings and errors in the log: ${f.problems.length}`);
    for (const line of f.problems) out.push(`  - \`${line}\``);
    if (f.case === "short_hold_alone") {
      out.push(`- lines naming the key: ${f.keyLines.length}`);
      for (const line of f.keyLines) out.push(`  - \`${line}\``);
    }
  }
  return `${out.join("\n")}\n`;
}

// --- the run --------------------------------------------------------------

type Options = {
  app: string;
  liveHost: string;
  model: string;
  modelId: string;
  audio: string;
  expect: string;
  out: string;
  cases: Case[];
  times: Times;
};

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

export function note(text: string) {
  console.log(`[${new Date().toISOString().slice(11, 19)}] ${text}`);
}

/** The length of a 16-bit PCM WAV in milliseconds, from its header. */
export function wavMs(bytes: Uint8Array): number {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 12;
  let rate = 0;
  let blockAlign = 0;
  while (at + 8 <= bytes.length) {
    const id = String.fromCharCode(...bytes.slice(at, at + 4));
    const size = view.getUint32(at + 4, true);
    if (id === "fmt ") {
      rate = view.getUint32(at + 12, true);
      blockAlign = view.getUint16(at + 20, true);
    } else if (id === "data" && rate && blockAlign) {
      return Math.round((size / blockAlign / rate) * 1000);
    }
    at += 8 + size + (size % 2);
  }
  throw new Failed("the audio is no WAV with a fmt and a data chunk");
}

class Door {
  private sent = 0;
  constructor(readonly dir: string) {
    mkdirSync(join(dir, "in"), { recursive: true });
  }

  lines(): DoorLine[] {
    const file = join(this.dir, "state.jsonl");
    return existsSync(file) ? doorLines(readFileSync(file, "utf8")) : [];
  }

  /** Sends `command` and waits for its answer: the `done` line. */
  async ask(command: string, within = 20_000): Promise<DoorLine> {
    const before = this.lines().length;
    const name = String(++this.sent).padStart(5, "0");
    const part = join(this.dir, "in", `${name}.part`);
    writeFileSync(part, command);
    // Whole before the door sees it (`waiting` takes only *.cmd).
    renameSync(part, join(this.dir, "in", `${name}.cmd`));
    const until = Date.now() + within;
    while (Date.now() < until) {
      const done = this.lines()
        .slice(before)
        .find(
          (line) => line.kind === "done" && line.command === command.trim(),
        );
      if (done) return done;
      await sleep(T.doorEvery);
    }
    throw new Failed(
      `the door didn't answer ${JSON.stringify(command)} within ${within} ms`,
    );
  }

  /** `ask`, failing on a refusal. */
  async must(command: string, within?: number): Promise<DoorLine> {
    const done = await this.ask(command, within);
    if (!done.ok)
      throw new Failed(
        `the door refused ${JSON.stringify(command)}: ${done.answer}`,
      );
    return done;
  }
}

type Keys = { id: string; combination: string }[];

async function keys(door: Door): Promise<Keys> {
  return JSON.parse(String((await door.must("keys")).answer)) as Keys;
}

/** Waits until the backend has something registered on `combination`
 * as the settings store it: which binding takes a combination that is a
 * start and a hold shortcut at once is the app's to say. */
async function registered(door: Door, combination: string, within = 10_000) {
  const until = Date.now() + within;
  let seen: Keys = [];
  while (Date.now() < until) {
    seen = await keys(door);
    const found = seen.find((key) => key.combination === combination);
    if (found) return found;
    await sleep(T.registeredEvery);
  }
  throw new Failed(
    `nothing is registered on ${combination} within ${within} ms; registered: ${JSON.stringify(seen)}`,
  );
}

/** A press of `combination` held `heldMs`, in one command of the door,
 * which holds it itself (`press`): as two commands, key down and key up,
 * the press would be held as long as the door takes to look twice, which
 * on a busy computer passes the hold time and makes a tap a hold. The
 * press must reach a binding; its release may find none where the press
 * let go of it (Escape cancels and its shortcut goes), as a system reports
 * no release then. */
async function press(door: Door, combination: string, heldMs: number) {
  const done = await door.must(
    `press ${combination} ${Math.round(heldMs)}`,
    heldMs + 20_000,
  );
  const said = JSON.parse(String(done.answer)) as {
    pressed: string;
    released: { Ok?: string; Err?: string };
    down_ms: number;
    up_ms: number;
  };
  const released =
    said.released.Err === undefined
      ? ""
      : `; its release reached nothing: ${said.released.Err}`;
  return {
    down: said.down_ms,
    up: said.up_ms,
    answer: `${said.pressed}${released}`,
  };
}

type Phase = { idle: boolean; phase: string };

async function phase(door: Door): Promise<Phase> {
  return JSON.parse(String((await door.must("phase")).answer)) as Phase;
}

/** Waits up to `within` for the app to be at rest; the phase it was in
 * last. */
async function restWithin(door: Door, within: number): Promise<Phase> {
  const until = Date.now() + within;
  let now = await phase(door);
  while (!now.idle && Date.now() < until) {
    await sleep(T.restEvery);
    now = await phase(door);
  }
  return now;
}

/** Brings the app to rest after a case: waits, else cancels what runs and
 * waits again. What it did, in words, and whether the app is at rest. */
async function settle(
  door: Door,
  within = T.restWithin,
  afterCancel = T.restAfterCancel,
): Promise<{ atRest: boolean; said: string[] }> {
  const first = await restWithin(door, within);
  if (first.idle) return { atRest: true, said: [] };
  const said = [
    `not at rest ${within / 1000} s after the case (${first.phase}): cancel sent`,
  ];
  await door.must("cancel");
  const second = await restWithin(door, afterCancel);
  said.push(
    second.idle
      ? "at rest after the cancel"
      : `still not at rest ${afterCancel / 1000} s after the cancel (${second.phase})`,
  );
  return { atRest: second.idle, said };
}

/** Looks at History every T.watchEvery from a case's start on, while
 * the case drives the keys too, and notes when each new entry first had
 * its text and its delivery: an end's time to its text is measured as it
 * comes, never at a look after the case's last end. */
class HistoryWatch {
  readonly textAt = new Map<number, number>();
  readonly deliveredAt = new Map<number, number>();
  entries: Entry[] = [];
  private timer: ReturnType<typeof setInterval>;
  constructor(
    private readonly data: string,
    private readonly scratch: string,
    private readonly lastId: number,
  ) {
    this.look();
    this.timer = setInterval(() => this.look(), T.watchEvery);
  }

  look(): Entry[] {
    this.entries = readHistory(this.data, this.scratch).filter(
      (entry) => entry.id > this.lastId,
    );
    const now = Date.now();
    for (const entry of this.entries) {
      if (entry.transcription_text.trim() && !this.textAt.has(entry.id))
        this.textAt.set(entry.id, now);
      if (entry.delivered && !this.deliveredAt.has(entry.id))
        this.deliveredAt.set(entry.id, now);
    }
    return this.entries;
  }

  stop() {
    clearInterval(this.timer);
  }
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function main(options: Options): Promise<boolean> {
  T = options.times;
  const out = options.out;
  rmSync(out, { recursive: true, force: true });
  const home = join(out, "home");
  const doorDir = join(out, "door");
  const scratch = join(out, "scratch");
  mkdirSync(home, { recursive: true });
  const audioMs = wavMs(new Uint8Array(readFileSync(options.audio)));
  const speechMs = audioMs + T.afterAudio;

  // Where the app keeps its data under that home (Tauri's app_data_dir);
  // the door's `started` line says it for sure.
  const dataDir =
    process.platform === "darwin"
      ? join(home, "Library", "Application Support", IDENTIFIER)
      : join(home, ".local", "share", IDENTIFIER);
  mkdirSync(join(dataDir, "models"), { recursive: true });
  symlinkSync(
    resolve(options.model),
    join(dataDir, "models", basename(options.model)),
  );
  const settings: Record<string, unknown> = {
    onboarding_completed: true,
    selected_model: options.modelId,
    selected_language: "en",
    spoken_languages: ["en"],
    update_checks: "never",
    update_checks_enabled: false,
    autostart_enabled: false,
    start_hidden: true,
  };
  // handy-keys, which the door plays in memory (src-tauri/src/shortcut/door.rs).
  settings.keyboard_implementation = "handy_keys";
  writeFileSync(
    join(dataDir, "settings_store.json"),
    JSON.stringify({ settings }, null, 2),
  );

  const appOut = join(out, "app.out");
  const env: Record<string, string> = {
    ...(process.env as Record<string, string>),
    HOME: home,
    XDG_DATA_HOME: join(home, ".local", "share"),
    XDG_CONFIG_HOME: join(home, ".config"),
    XDG_CACHE_HOME: join(home, ".cache"),
    DANYWHERE_TEST_AUDIO_FILE: resolve(options.audio),
    DANYWHERE_UPDATE_TRY_DRIVE: doorDir,
    DANYWHERE_LIVE_HOST: resolve(options.liveHost),
    DANYWHERE_DISABLE_UPDATER: "all",
  };
  const door = new Door(doorDir);
  note(`starts ${options.app} with its home in ${home}`);
  const outFd = openSync(appOut, "a");
  const child = spawn(options.app, ["--start-hidden"], {
    env,
    stdio: ["ignore", outFd, outFd],
    detached: true,
  });
  const pid = child.pid ?? 0;
  const found: Found[] = [];
  const verdicts: Verdict[] = [];
  const head: string[] = [];
  let logDir: string | null = null;
  let data = dataDir;
  try {
    const until = Date.now() + 120_000;
    let started: DoorLine | undefined;
    while (Date.now() < until && !started) {
      started = door.lines().find((line) => line.kind === "started");
      if (!alive(pid)) break;
      if (!started) await sleep(T.restEvery);
    }
    if (!started)
      throw new Failed(
        `the app didn't open its door within 2 min; its output:\n${tailOf(readFileSync(appOut, "utf8"), 30)}`,
      );
    data = String(started.data_dir ?? dataDir);
    logDir = started.log_dir ? String(started.log_dir) : null;
    head.push(`- app ${started.version}, pid ${pid}, data ${data}`);
    if (data !== dataDir)
      head.push(
        `- NOTE: the data folder isn't the one the settings were written to (${dataDir})`,
      );

    await door.must("shortcuts");
    head.push(
      "- as with Accessibility (onboarding's way without it not taken); shortcuts by handy-keys played in memory by the door, no event tap; inserting into another application through Accessibility unchecked",
    );
    const asked = JSON.parse(String((await door.must("defaults")).answer));
    const defaults = asked.values;
    // On out of the box in newer apps; an app from before doesn't say.
    const forwardAtStart = asked.forward_typed_keys === true;
    const start = String(defaults.start_keys?.[0]?.shortcut ?? "");
    if (!start) throw new Failed("the defaults have no start shortcut");
    const holds = withHoldAlone(defaults.hold_keys ?? [], ALONE_KEYS);
    await door.must(`set hold_keys ${JSON.stringify(holds)}`);
    const startKey = await registered(door, start);
    const alone = await registered(door, ALONE_KEYS);
    const threshold = Number(asked.hold_threshold_ms);
    if (!(threshold > 0))
      throw new Failed(
        `no hold time in ${JSON.stringify(asked.hold_threshold_ms)}`,
      );
    head.push(
      `- start combination ${startKey.combination} (registered as ${startKey.id}), hold shortcut alone ${alone.combination} (${alone.id}), hold time ${threshold} ms`,
      `- registered at rest: ${(await keys(door)).map((k) => `${k.id} (${k.combination})`).join(", ")}`,
      `- audio ${basename(options.audio)}, ${audioMs} ms; model ${options.modelId}`,
      `- the workflows ${forwardAtStart ? "append" : "do not append"} what is typed meanwhile, for every case but forward_typed_keys, where every end does; then as before`,
    );
    const logFile = () =>
      logDir && existsSync(logDir)
        ? readdirSync(logDir)
            .filter((name) => name.endsWith(".log"))
            .sort()
            .map((name) => readFileSync(join(logDir!, name), "utf8"))
            .join("\n")
        : "";

    for (const [index, name] of options.cases.entries()) {
      note(`case ${name}`);
      const atStart = await phase(door);
      const restBefore = atStart.idle ? null : atStart.phase;
      const before = readHistory(data, scratch);
      const lastId = before.reduce(
        (most, entry) => Math.max(most, entry.id),
        0,
      );
      const from = Date.now();
      const watch = new HistoryWatch(data, scratch, lastId);
      const ends: number[] = [];
      let releasedIn: string | null = null;
      const notes: string[] = [];
      let driveError: string | null = null;
      let expected: string | null = options.expect;
      let dictations =
        name === "two_in_a_row"
          ? 2
          : name === "release_while_processing"
            ? 2
            : 1;
      const sluice: Found["sluice"] = [];
      let skipped: string | null = null;
      const way =
        "door: handy-keys in memory, a press of the combination it registered through its rules into the shortcut handler (no real key, no event tap)";
      try {
        // Not at rest: driven, it would say nothing of this case.
        if (restBefore !== null) throw new NotAtRest();
        switch (name) {
          case "tap_then_end": {
            const tap = await press(door, start, T.tap);
            notes.push(`start: ${tap.answer}`);
            await sleep(speechMs);
            const end = await press(door, start, T.tap);
            notes.push(`end: ${end.answer}`);
            ends.push(end.down);
            break;
          }
          case "hold": {
            const held = await press(
              door,
              start,
              Math.max(speechMs, threshold + 200),
            );
            notes.push(`held ${held.up - held.down} ms: ${held.answer}`);
            ends.push(held.up);
            break;
          }
          case "short_hold_alone": {
            expected = null;
            const short = await press(
              door,
              ALONE_KEYS,
              Math.min(150, threshold / 2),
            );
            notes.push(
              `held ${short.up - short.down} ms of ${threshold}: ${short.answer}`,
            );
            ends.push(short.up);
            break;
          }
          case "escape": {
            expected = null;
            const tap = await press(door, start, T.tap);
            notes.push(`start: ${tap.answer}`);
            await sleep(T.beforeEscape);
            const cancel = (await keys(door)).find(
              (key) => key.id === "cancel",
            );
            if (!cancel)
              throw new Failed(
                "no cancel shortcut is registered during the recording",
              );
            const escape = await press(door, cancel.combination, T.tap);
            notes.push(`cancel on ${cancel.combination}: ${escape.answer}`);
            ends.push(escape.down);
            break;
          }
          case "two_in_a_row": {
            for (const n of [1, 2]) {
              const tap = await press(door, start, T.tap);
              notes.push(`start ${n}: ${tap.answer}`);
              await sleep(speechMs);
              const end = await press(door, start, T.tap);
              notes.push(`end ${n}: ${end.answer}`);
              ends.push(end.down);
            }
            break;
          }
          case "release_while_processing": {
            // The swallowed press's order: the end pressed, released only once the
            // dictation is processed, a rest, and the next press must start
            // the next dictation. The door releases the end as soon as the
            // coordinator says Processing; a try whose release still came
            // later is a dictation of its own, and the case tries again.
            for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
              if (attempt > 1) dictations++;
              const tap = await press(door, start, T.tap);
              notes.push(`try ${attempt}, start: ${tap.answer}`);
              await sleep(speechMs);
              const sent = Date.now();
              const end = await door.must(
                `end_released_in_processing ${start}`,
                T.processingWithin + 20_000,
              );
              ends.push(sent);
              const said = JSON.parse(String(end.answer)) as {
                phase: string;
                processing: boolean;
                released: unknown;
              };
              releasedIn = said.phase;
              notes.push(
                `try ${attempt}, end released in ${said.phase}: ${JSON.stringify(said.released)}`,
              );
              const rest = await restWithin(door, T.restWithin);
              if (!rest.idle)
                throw new Failed(
                  `not at rest ${T.restWithin / 1000} s after the end (${rest.phase})`,
                );
              if (said.processing) break;
            }
            // Never in Processing: judged so, without the press after it.
            if (!releasedIn?.startsWith("Processing")) break;
            await sleep(T.restBeforeNext);
            const next = await press(door, start, T.tap);
            const startsBy = Date.now() + T.startsWithin;
            let then = await phase(door);
            while (
              !(
                then.phase.startsWith("Recording") || then.phase === "Starting"
              ) &&
              Date.now() < startsBy
            ) {
              await sleep(T.watchEvery);
              then = await phase(door);
            }
            if (then.idle)
              throw new Failed(
                `the press ${T.restBeforeNext / 1000} s after the rest started nothing (${next.answer}; phase ${then.phase})`,
              );
            notes.push(
              `press after the rest: started (${then.phase}): ${next.answer}`,
            );
            await sleep(speechMs);
            const end = await press(door, start, T.tap);
            notes.push(`end 2: ${end.answer}`);
            ends.push(end.down);
            break;
          }
          case "forward_typed_keys": {
            const switched = JSON.parse(
              String((await door.must("forward_typed_keys on")).answer),
            ) as { availability: string };
            try {
              if (switched.availability !== "available") {
                skipped = `typed keys can't be held here (${switched.availability})`;
                expected = null;
                break;
              }
              notes.push(
                `forward_typed_keys on (${switched.availability}); pastes noted by the door, not sent`,
              );
              await door.must("paste memory");
              await door.must(
                `set end_keys ${JSON.stringify(withRunEnd(defaults.end_keys ?? []))}`,
              );
              // 1: keys during the recording, the end key, keys after it.
              let from = door.lines().length;
              const tap = await press(door, start, T.tap);
              notes.push(`dictation 1, start: ${tap.answer}`);
              await door.must(`type ${TYPED_DURING}`);
              await sleep(speechMs);
              const sent = Date.now();
              const end = await door.must(
                `end_typing ${END_KEYS} ${TYPED_AFTER_END}`,
              );
              ends.push(sent);
              notes.push(`dictation 1, end: ${end.answer}`);
              const textBy = Date.now() + T.textWithin;
              while (watch.textAt.size < 1 && Date.now() < textBy)
                await sleep(T.watchEvery);
              const rest = await restWithin(door, T.restWithin);
              if (!rest.idle)
                throw new Failed(
                  `not at rest ${T.restWithin / 1000} s after dictation 1 (${rest.phase})`,
                );
              sluice.push({
                ...FORWARD_EXPECTED[0],
                seen: doorNotes(door.lines().slice(from)),
              });
              // 2: keys during the recording, then Escape.
              from = door.lines().length;
              const second = await press(door, start, T.tap);
              notes.push(`dictation 2, start: ${second.answer}`);
              await door.must(`type ${TYPED_CANCELLED}`);
              await sleep(T.beforeEscapeTyped);
              const cancel = (await keys(door)).find(
                (key) => key.id === "cancel",
              );
              if (!cancel)
                throw new Failed(
                  "no cancel shortcut is registered during the recording",
                );
              const escape = await press(door, cancel.combination, T.tap);
              notes.push(
                `dictation 2, cancel on ${cancel.combination}: ${escape.answer}`,
              );
              const restAfter = await restWithin(door, T.restWithin);
              // The last release goes out once the cancel is through.
              await sleep(T.lastRelease);
              sluice.push({
                ...FORWARD_EXPECTED[1],
                seen: doorNotes(door.lines().slice(from)),
              });
              if (!restAfter.idle)
                throw new Failed(
                  `not at rest ${T.restWithin / 1000} s after the cancel (${restAfter.phase})`,
                );
            } finally {
              // The cases after it run as before.
              await door.ask("paste system");
              await door.ask(
                `forward_typed_keys ${forwardAtStart ? "on" : "off"}`,
              );
              await door.ask(
                `set end_keys ${JSON.stringify(defaults.end_keys ?? [])}`,
              );
            }
            break;
          }
        }
      } catch (error) {
        if (!(error instanceof NotAtRest))
          driveError = error instanceof Error ? error.message : String(error);
      }

      // Waits for the texts; the watch noted when each came and when its
      // delivery, also those that came while the case still drove keys.
      const wanted = expected === null ? 0 : ends.length;
      const { textAt, deliveredAt } = watch;
      const until = Date.now() + (wanted ? T.textWithin : T.quietFor);
      while (Date.now() < until) {
        if (wanted && deliveredAt.size >= wanted && textAt.size >= wanted)
          break;
        if (!alive(pid)) break;
        await sleep(T.watchEvery);
      }
      if (wanted) await sleep(T.afterText);
      watch.stop();
      const entries = watch.look();
      // Whatever came of it, the next case finds the app at rest.
      const settled = alive(pid)
        ? await settle(door)
        : { atRest: false, said: ["the app ended"] };
      notes.push(...settled.said);
      const to = Date.now();
      const lines = between(logLines(logFile()), from - 500, to);
      const timed = (map: Map<number, number>) =>
        ends.slice(0, Math.max(wanted, 0)).map((end, at) => {
          const entry = entries[at];
          const when = entry ? map.get(entry.id) : undefined;
          return when === undefined ? null : when - end;
        });
      const result: Found = {
        case: name,
        way,
        expected,
        texts: entries.map(
          (entry) => entry.post_processed_text ?? entry.transcription_text,
        ),
        entries,
        ends,
        endToText: timed(textAt),
        endToDelivered: timed(deliveredAt),
        problems: problems(lines).map(show),
        keyLines:
          name === "short_hold_alone"
            ? linesNaming(lines, [
                ALONE_KEYS,
                `hold_key:${ALONE_ID}`,
                ALONE_ID,
              ]).map(show)
            : [],
        alive: alive(pid),
        notes,
        driveError,
        restBefore,
        releasedIn,
        dictations,
        sluice,
        skipped,
      };
      found.push(result);
      verdicts.push(judge(result));
      note(
        `${name}: ${verdicts.at(-1)!.ok ? "ok" : `FAILED: ${verdicts.at(-1)!.why.join("; ")}`}`,
      );
      if (!result.alive) break;
      if (!settled.atRest) {
        for (const left of options.cases.slice(index + 1))
          verdicts.push({
            case: left,
            ok: false,
            why: ["not run: the app didn't come to rest after the case before"],
          });
        head.push(
          `- the app didn't come to rest after ${name}, even after a cancel: the cases after it weren't run`,
        );
        break;
      }
      // A pause between cases, so that one's end never meets the next's start.
      await sleep(T.betweenCases);
    }
  } catch (error) {
    head.push(
      `- FAILED before or between the cases: ${error instanceof Error ? error.message : error}`,
    );
    verdicts.push({
      case: "tap_then_end",
      ok: false,
      why: ["the run broke off"],
    });
  } finally {
    note("ends the app");
    try {
      await door.ask("quit", 5000);
    } catch {
      // Ended below all the same.
    }
    for (const by = Date.now() + 10_000; Date.now() < by && alive(pid); )
      await sleep(T.doorEvery);
    if (pid > 0) {
      try {
        process.kill(-pid, "SIGKILL");
      } catch {
        // Already gone.
      }
    }
    // What the app left: its logs, History, the door's lines.
    const logs = join(out, "logs");
    mkdirSync(logs, { recursive: true });
    if (logDir && existsSync(logDir))
      for (const name of readdirSync(logDir))
        copyFileSync(join(logDir, name), join(logs, name));
    for (const suffix of ["", "-wal", "-shm"]) {
      const db = join(data, `history.db${suffix}`);
      if (existsSync(db)) copyFileSync(db, join(out, `history.db${suffix}`));
    }
    rmSync(scratch, { recursive: true, force: true });
  }
  writeFileSync(
    join(out, "results.json"),
    `${JSON.stringify({ head, found, verdicts }, null, 2)}\n`,
  );
  writeFileSync(join(out, "summary.md"), summary(found, verdicts, head));
  console.log(readFileSync(join(out, "summary.md"), "utf8"));
  return verdicts.length > 0 && verdicts.every((v) => v.ok);
}

function option(name: string): string | null {
  const at = process.argv.indexOf(`--${name}`);
  return at > 0 ? (process.argv[at + 1] ?? null) : null;
}

/** The cases named by number or name, in the order given. */
export function casesOf(text: string | null): Case[] | null {
  if (!text) return [...CASES];
  const chosen: Case[] = [];
  for (const part of text
    .split(",")
    .map((p) => p.trim())
    .filter(Boolean)) {
    const byNumber = /^\d+$/.test(part) ? CASES[Number(part) - 1] : undefined;
    const byName = CASES.find((c) => c === part);
    const one = byNumber ?? byName;
    if (!one) return null;
    chosen.push(one);
  }
  return chosen.length ? chosen : null;
}

if (import.meta.main) {
  const [app, liveHost, model, modelId, audio, expect, out] = [
    "app",
    "live-host",
    "model",
    "model-id",
    "audio",
    "expect",
    "out",
  ].map(option);
  const cases = casesOf(option("cases"));
  const textWithin = option("text-within");
  const times = timesOf(option("times"));
  if (times && textWithin !== null) times.textWithin = Number(textWithin);
  if (
    !app ||
    !liveHost ||
    !model ||
    !modelId ||
    !audio ||
    !expect ||
    !out ||
    !cases ||
    !times ||
    !(times.textWithin > 0)
  ) {
    console.error(
      `Usage: bun scripts/dictation-run.ts --app <program> --live-host <program> --model <file.gguf> --model-id <id> --audio <wav> --expect "<words>" --out <folder> [--cases 1,2,3,4,5,6,7 or ${CASES.join(",")}] [--text-within <ms>] [--times '{"afterAudio":200,…}' (TIMES)]`,
    );
    process.exit(2);
  }
  main({
    app,
    liveHost,
    model,
    modelId,
    audio,
    expect,
    out: resolve(out),
    cases,
    times,
  }).then(
    (ok) => process.exit(ok ? 0 : 1),
    (error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exit(1);
    },
  );
}
