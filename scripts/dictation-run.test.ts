// Standalone check of scripts/dictation-run.ts: what it reads and decides
// without an app (words, the log, History, the cases' verdicts) and a whole
// run against a stand-in that answers through the door as the app's door
// does and writes History and a log as the app does. Run with:
//   bun scripts/dictation-run.test.ts
import assert from "node:assert";
import { spawn, spawnSync } from "child_process";
import {
  chmodSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "fs";
import { tmpdir } from "os";
import { join } from "path";
import { Database } from "bun:sqlite";
import {
  ALONE_ID,
  ALONE_KEYS,
  CASES,
  END_ID,
  END_KEYS,
  FORWARD_EXPECTED,
  casesOf,
  doorNotes,
  forwardOrder,
  judge,
  withRunEnd,
  linesNaming,
  logLines,
  problems,
  readHistory,
  summary,
  wavMs,
  withHoldAlone,
  wordError,
  type Found,
  type Times,
  TIMES,
  timesOf,
} from "./dictation-run";

const SAID =
  "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

// --- words -----------------------------------------------------------------

assert.equal(wordError(SAID, SAID.toUpperCase()), 0);
assert.equal(
  wordError(
    SAID,
    "and so my fellow americans ask not what your country can do for you ask what you can do for your country",
  ),
  0,
);
assert.ok(wordError(SAID, "and so my fellow americans") > 0.6);
assert.equal(wordError(SAID, ""), 1);
assert.equal(wordError("", ""), 0);
assert.equal(wordError("", "anything"), 1);
// One word of 22 wrong.
assert.ok(
  Math.abs(wordError(SAID, SAID.replace("fellow", "yellow")) - 1 / 22) < 1e-9,
);

// --- the log ---------------------------------------------------------------

const LOG = [
  "[2026-12-18][10:00:00.100][danywhere_lib][INFO] DanyWhere 0.11.0 starts",
  "[2026-12-18][10:00:01.000][danywhere_lib::shortcut][WARN] Updates: the try-out's door is open (from the variables); a debug build only",
  "[2026-12-18][10:00:02.250][danywhere_core::coordinator][DEBUG] start under hold_key:dictation_run_alone",
  '[2026-12-18][10:00:02.300][danywhere_lib][INFO] Updates: the try-out\'s door ran "key down ctrl+alt+h": Ok("pressed")',
  "[2026-12-18][10:00:03.000][danywhere_transcription][ERROR] the helper failed",
  "  a second line of the same error",
  "[2026-12-18][10:00:04.000][danywhere_lib][WARN] Post-processing isn't set up",
].join("\n");
const lines = logLines(LOG);
assert.equal(lines.length, 6);
assert.equal(lines[0].atMs, Date.parse("2026-12-18T10:00:00.100Z"));
assert.equal(lines[2].level, "DEBUG");
assert.ok(lines[4].text.endsWith("a second line of the same error"));
// The door's own warning isn't the app's.
assert.deepEqual(
  problems(lines).map((l) => l.level),
  ["ERROR", "WARN"],
);
// A line naming the key counts, the door's own doesn't.
assert.deepEqual(
  linesNaming(lines, [ALONE_KEYS, `hold_key:${ALONE_ID}`]).map((l) => l.atMs),
  [Date.parse("2026-12-18T10:00:02.250Z")],
);
assert.deepEqual(linesNaming(lines, ["", "ctrl+space"]), []);

// --- the settings ----------------------------------------------------------

const factory = {
  id: "hold_space",
  name: "",
  shortcut: "ctrl+space",
  append_text: " ",
  send_context: true,
  post_processes: false,
  prompt_id: "",
  send_collected_context: true,
};
const holds = withHoldAlone([factory], ALONE_KEYS);
assert.equal(holds.length, 2);
assert.deepEqual(holds[0], factory);
assert.equal(holds[1].id, ALONE_ID);
assert.equal(holds[1].shortcut, ALONE_KEYS);
assert.equal(holds[1].post_processes, false);
assert.deepEqual(withHoldAlone(holds, ALONE_KEYS), holds);
// The run's own end, which appends a text, beside the factory's.
const ends = withRunEnd([factory]);
assert.equal(ends.length, 2);
assert.equal(ends[1].id, END_ID);
assert.equal(ends[1].shortcut, END_KEYS);
assert.ok(ends[1].append_text.length > 0);
assert.deepEqual(withRunEnd(ends), ends);

// --- the door's notes of the sluice and the paste --------------------------

assert.deepEqual(
  doorNotes([
    { kind: "done", command: "type 2", ok: true },
    { kind: "sluice", said: "close" },
    { kind: "sluice", said: "typed 2 held" },
    { kind: "paste", part: "text", chars: 40, append_chars: 0 },
    { kind: "paste", part: "text", chars: 40, append_chars: 3 },
    { kind: "paste", part: "append", chars: 3 },
    { kind: "paste", part: "keys", count: 1 },
    { kind: "load", load: {} },
  ]),
  [
    "close",
    "typed 2 held",
    "paste text",
    "paste text with append",
    "paste append",
    "paste keys 1",
  ],
);

// --- the cases -------------------------------------------------------------

assert.deepEqual(casesOf(null), [...CASES]);
assert.deepEqual(casesOf("3,1"), ["short_hold_alone", "tap_then_end"]);
assert.deepEqual(casesOf("escape, 5"), ["escape", "two_in_a_row"]);
assert.deepEqual(casesOf("6"), ["release_while_processing"]);
assert.deepEqual(casesOf("7"), ["forward_typed_keys"]);
assert.equal(casesOf("8"), null);
assert.equal(casesOf("0"), null);
assert.equal(casesOf("tap"), null);
assert.equal(casesOf(","), null);
// The times: the real run's without --times, some set by it, nothing else.
assert.deepEqual(timesOf(null), TIMES);
assert.equal(TIMES.afterAudio, 1500);
assert.equal(TIMES.textWithin, 120_000);
const someTimes = timesOf('{"afterAudio":200,"betweenCases":0}');
assert.equal(someTimes?.afterAudio, 200);
assert.equal(someTimes?.betweenCases, 0);
assert.equal(someTimes?.restWithin, TIMES.restWithin);
assert.equal(timesOf('{"afterAudo":200}'), null);
assert.equal(timesOf('{"afterAudio":-1}'), null);
assert.equal(timesOf('{"afterAudio":"200"}'), null);
assert.equal(timesOf("[200]"), null);
assert.equal(timesOf("{"), null);

const entry = (id: number, text: string) => ({
  id,
  file_name: `handy-${id}.opus`,
  timestamp: 0,
  transcription_text: text,
  post_processed_text: null,
  delivered: '{"way":"none"}',
});
const base = (over: Partial<Found>): Found => ({
  case: "tap_then_end",
  way: "door",
  expected: SAID,
  texts: [SAID],
  entries: [entry(1, SAID)],
  ends: [1797600000000],
  endToText: [900],
  endToDelivered: [950],
  problems: [],
  keyLines: [],
  alive: true,
  notes: [],
  driveError: null,
  restBefore: null,
  releasedIn: null,
  dictations: 1,
  sluice: [],
  skipped: null,
  ...over,
});
assert.equal(judge(base({})).ok, true);
// A case that didn't find the app at rest fails, whatever came out: a
// recording of the case before may have made it look right.
const notAtRest = judge(
  base({
    case: "short_hold_alone",
    expected: null,
    entries: [],
    texts: [],
    restBefore: "Recording { locked: true, shown: true }",
  }),
);
assert.equal(notAtRest.ok, false);
assert.ok(notAtRest.why.join(" ").includes("Recording { locked: true"));
assert.equal(judge(base({ texts: ["something else entirely"] })).ok, false);
assert.equal(judge(base({ entries: [], texts: [] })).ok, false);
assert.equal(judge(base({ alive: false })).ok, false);
// A case that couldn't be driven fails, even where nothing came out.
assert.equal(
  judge(
    base({
      case: "escape",
      expected: null,
      entries: [],
      texts: [],
      driveError: "nothing is registered on escape now",
    }),
  ).ok,
  false,
);
// Warnings alone fail nothing: they are listed.
assert.equal(judge(base({ problems: ["10:00 [WARN] x"] })).ok, true);
// A short hold alone: nothing out, and no line naming the key.
const short = base({
  case: "short_hold_alone",
  expected: null,
  entries: [],
  texts: [],
});
assert.equal(judge(short).ok, true);
assert.equal(
  judge({ ...short, keyLines: ["10:00 [DEBUG] hold_key:x"] }).ok,
  false,
);
assert.equal(
  judge({ ...short, entries: [entry(2, "")], texts: [""] }).ok,
  false,
);
// Two in a row needs both.
const two = base({
  case: "two_in_a_row",
  dictations: 2,
  texts: [SAID],
  entries: [entry(1, SAID)],
});
assert.equal(judge(two).ok, false);
assert.equal(
  judge({
    ...two,
    texts: [SAID, SAID],
    entries: [entry(1, SAID), entry(2, SAID)],
  }).ok,
  true,
);
// The swallowed press's order: two dictations, and the end's release
// during Processing;
// a release that came later didn't play the order.
const order = base({
  case: "release_while_processing",
  dictations: 2,
  texts: [SAID, SAID],
  entries: [entry(1, SAID), entry(2, SAID)],
  releasedIn: "Processing { step: Transcribing, cancelled: false }",
});
assert.equal(judge(order).ok, true);
assert.equal(
  judge({ ...order, texts: [SAID], entries: [entry(1, SAID)] }).ok,
  false,
);
const late = judge({ ...order, releasedIn: "Inserting" });
assert.equal(late.ok, false);
assert.ok(late.why.join(" ").includes("Inserting"));
assert.equal(judge({ ...order, releasedIn: null }).ok, false);
// A try that missed Processing made a dictation of its own: three.
assert.equal(
  judge({
    ...order,
    dictations: 3,
    texts: [SAID, SAID, SAID],
    entries: [entry(1, SAID), entry(2, SAID), entry(3, SAID)],
  }).ok,
  true,
);
assert.equal(judge({ ...order, dictations: 3 }).ok, false);
// Forward Typed Keys: the sluice's order as the rule wants it, else the
// case fails and says which dictation.
const forward = base({
  case: "forward_typed_keys",
  sluice: FORWARD_EXPECTED.map((one) => ({ ...one, seen: one.expected })),
});
assert.equal(judge(forward).ok, true);
// The rule since 2026-12-18: the text, the end key's appended text, then every key
// in the order typed. The text with its appended text in one paste is the
// same as in two right after each other.
assert.deepEqual(
  forwardOrder([
    "close",
    "typed 2 held",
    "typed 3 held",
    "paste text",
    "paste append",
    "out 5 all",
  ]),
  FORWARD_EXPECTED[0].expected,
);
assert.deepEqual(
  forwardOrder([
    "close",
    "typed 2 held",
    "typed 3 held",
    "paste text with append",
    "out 5 all",
  ]),
  FORWARD_EXPECTED[0].expected,
);
// The order before that rule: keys between the text and its appended text.
// That fails the case.
const beforeAppend = [
  "close",
  "typed 2 held",
  "typed 3 held",
  "paste text",
  "out 5 all",
  "paste append",
];
assert.notDeepEqual(forwardOrder(beforeAppend), FORWARD_EXPECTED[0].expected);
const beforeAppendJudged = judge({
  ...forward,
  sluice: [
    { ...FORWARD_EXPECTED[0], seen: beforeAppend },
    { ...FORWARD_EXPECTED[1], seen: FORWARD_EXPECTED[1].expected },
  ],
});
assert.equal(beforeAppendJudged.ok, false);
assert.ok(
  beforeAppendJudged.why.join(" ").includes(`"out 5 all","paste append"`),
  beforeAppendJudged.why.join(" "),
);
const outBeforeText = judge({
  ...forward,
  sluice: [
    {
      ...FORWARD_EXPECTED[0],
      seen: [
        "close",
        "typed 2 held",
        "typed 3 held",
        "out 5 all",
        "paste text with append",
      ],
    },
    { ...FORWARD_EXPECTED[1], seen: FORWARD_EXPECTED[1].expected },
  ],
});
assert.equal(outBeforeText.ok, false);
assert.ok(
  outBeforeText.why.join(" ").includes(FORWARD_EXPECTED[0].dictation),
  outBeforeText.why.join(" "),
);
assert.equal(judge({ ...forward, sluice: [] }).ok, false);
// Where it can't work (Linux, Windows) the case is skipped, not failed.
const skipped = judge(
  base({
    case: "forward_typed_keys",
    entries: [],
    texts: [],
    skipped: "not_yet_on_this_system",
  }),
);
assert.equal(skipped.ok, true);
assert.ok(
  summary(
    [base({ case: "forward_typed_keys", skipped: "x" })],
    [skipped],
    [],
  ).includes("| forward_typed_keys | skipped |"),
);
const written = summary(
  [base({}), short],
  [judge(base({})), judge(short)],
  ["- head"],
);
assert.ok(written.includes("| tap_then_end | ok | door |"));
assert.ok(written.includes("lines naming the key: 0"));

// --- files -----------------------------------------------------------------

const dir = mkdtempSync(join(tmpdir(), "dictation-run-test-"));

/** The stand-in answers at once, so its runs wait by small times (the
 * run's TIMES stay the real run's): the audio's length, how long a
 * dictation is processed, and the rest. Taps and the hold time stay as in
 * the app, 80 and 300 ms. */
const AUDIO_MS = 200;
const PROCESSING_MS = 100;
const FAST: Partial<Times> = {
  afterAudio: 300,
  textWithin: 2_000,
  restWithin: 1_500,
  restAfterCancel: 1_500,
  quietFor: 400,
  afterText: 150,
  watchEvery: 20,
  doorEvery: 5,
  restEvery: 20,
  registeredEvery: 20,
  beforeEscape: 300,
  beforeEscapeTyped: 200,
  lastRelease: 150,
  restBeforeNext: 300,
  betweenCases: 50,
};
/** How seldom the slow door looks: a tap of 80 ms whose press and release
 * the door took at two looks would be held past the hold time (300 ms). */
const SLOW_DOOR_MS = 350;
/** two_in_a_row measured each end to its own text, as the text came: the
 * first text was noted before the second end, which a run that looks at
 * History only after both had added to it would note after it. An order,
 * not a time: the stand-in writes the first entry PROCESSING_MS after the
 * first end, before it lets go of the second start's press (held 80 ms
 * after that end's own 80 ms), so the run's watch has looked at it before
 * the run sends the second end, however slow a busy computer makes both. */
function eachTextAsItCame(found: Found) {
  const said = JSON.stringify(found);
  assert.equal(found.ends.length, 2, said);
  assert.equal(found.endToText.length, 2, said);
  for (const ms of found.endToText) assert.ok(ms !== null && ms >= 0, said);
  assert.ok(found.ends[0] + found.endToText[0]! < found.ends[1], said);
}

/** A 16 kHz mono 16-bit WAV of `ms` silence. */
function wav(ms: number): Buffer {
  const samples = Math.round((16000 * ms) / 1000);
  const data = Buffer.alloc(samples * 2);
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(16000, 24);
  head.writeUInt32LE(32000, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}
writeFileSync(join(dir, "a.wav"), wav(AUDIO_MS));
assert.equal(wavMs(new Uint8Array(readFileSync(join(dir, "a.wav")))), AUDIO_MS);
assert.throws(() => wavMs(new Uint8Array(Buffer.from("RIFF0000WAVEjunk"))));

assert.deepEqual(readHistory(join(dir, "none"), join(dir, "scratch")), []);

// The screen run's entry wants SRC and RESULT, and says how.
const usage = spawnSync("bash", [join(import.meta.dir, "dictation-run.sh")], {
  encoding: "utf8",
  env: { PATH: process.env.PATH ?? "", HOME: dir },
});
assert.equal(usage.status, 2);
assert.ok(usage.stderr.includes("SRC="));

// --- a whole run against a stand-in of the app ------------------------------

// The stand-in: opens the door as the app does, answers the commands the
// run sends, keeps a recording on a tap of the start combination, writes an
// entry when it ends, drops a short hold alone and a cancel, quits on
// "quit". It writes History's table as the app does and a log line in the
// app's form.
const STAND_IN = `
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "fs";
import { join } from "path";
import { Database } from "bun:sqlite";
const door = process.env.DANYWHERE_UPDATE_TRY_DRIVE;
const home = process.env.HOME;
const data = process.platform === "darwin"
  ? join(home, "Library", "Application Support", "com.pais.handy.dev")
  : join(home, ".local", "share", "com.pais.handy.dev");
const logs = join(home, "logs");
mkdirSync(logs, { recursive: true });
const log = (level, text) => {
  const now = new Date().toISOString();
  appendFileSync(join(logs, "danywhere.log"), "[" + now.slice(0, 10) + "][" + now.slice(11, 23) + "][stand_in][" + level + "] " + text + "\\n");
};
const settings = JSON.parse(readFileSync(join(data, "settings_store.json"), "utf8")).settings;
const db = new Database(join(data, "history.db"));
db.run("CREATE TABLE transcription_history (id INTEGER PRIMARY KEY AUTOINCREMENT, file_name TEXT NOT NULL, timestamp INTEGER NOT NULL, saved BOOLEAN NOT NULL DEFAULT 0, title TEXT NOT NULL, transcription_text TEXT NOT NULL, post_processed_text TEXT, delivered TEXT)");
const line = (kind, fields) => appendFileSync(join(door, "state.jsonl"), JSON.stringify({ ...fields, kind, pid: process.pid, at_ms: Date.now() }) + "\\n");
mkdirSync(join(door, "in"), { recursive: true });
line("started", { version: "0.0.0-stand-in", data_dir: data, log_dir: logs, door: "variables" });
// The factory combination is a start and a hold shortcut at once; the
// backend has it under the hold binding, as an app may.
let holds = [{ id: "hold_space", shortcut: "ctrl+space" }];
let shortcuts = false;
let recording = false;
// The run's first end of a recording gets lost, as an end key that reached
// nothing would, when the test asks for it.
let losesEnd = process.env.STAND_IN_LOSES_FIRST_END === "1";
// The end's release of the first try comes after Processing, as on a fast
// computer, when the test asks for it.
let missesProcessing = process.env.STAND_IN_MISSES_PROCESSING === "1";
// "Forward Typed Keys": its sluice as the app works it, and when the test
// asks for it, as an app that lets everything out before the text.
// On out of the box, as the app's factory settings have it now.
let forward = settings.forward_typed_keys ?? true, pasteInMemory = false, heldKeys = 0;
let ends = [];
const outBeforeText = process.env.STAND_IN_OUT_BEFORE_TEXT === "1";
// The order before the rule of 2026-12-18, when the test asks for it: every key let out
// between the text and the end key's appended text.
const keysBeforeAppend = process.env.STAND_IN_KEYS_BEFORE_APPEND === "1";
const said = (text) => line("sluice", { said: text });
const startRecording = () => { recording = true; if (forward) { said("close"); heldKeys = 0; } };
const stopRecording = () => { recording = false; };
const cancelRecording = () => { recording = false; if (forward) { said("out " + heldKeys + " all"); heldKeys = 0; } };
let pressedAt = 0;
const registered = () => {
  if (!shortcuts) return [];
  const keys = [{ id: "hold_key:hold_space", combination: "ctrl+space" }];
  for (const hold of holds) if (hold.shortcut !== "ctrl+space") keys.push({ id: "hold_key:" + hold.id, combination: hold.shortcut });
  if (recording) keys.push({ id: "cancel", combination: "escape" });
  if (recording) for (const end of ends) keys.push({ id: "end_key:" + end.id, combination: end.shortcut });
  return keys;
};
// A dictation is processed for PROCESSING_MS (the phase Processing), then
// its entry is written.
let processing = 0;
// A press made the end, whose release is still to come.
let endedByPress = false;
// The swallowed press as the app had it, when the test asks for it: a release that came
// during Processing leaves the next press of the key starting nothing.
const staleAfterProcessing = process.env.STAND_IN_STALE_RELEASE === "1";
let stale = false;
const PROCESSING_MS = ${PROCESSING_MS};
const dictate = (append) => { processing++; setTimeout(() => {
  if (forward) {
    if (outBeforeText) { said("out " + heldKeys + " all"); heldKeys = 0; }
    if (pasteInMemory && !keysBeforeAppend) line("paste", { part: "text", chars: 40, append_chars: append ? 3 : 0 });
    if (pasteInMemory && keysBeforeAppend) {
      line("paste", { part: "text", chars: 40, append_chars: 0 });
      said("out " + heldKeys + " all"); heldKeys = 0;
      if (append) line("paste", { part: "append", chars: 3 });
    }
    if (heldKeys > 0 || !keysBeforeAppend) { said("out " + heldKeys + " all"); heldKeys = 0; }
  }
  const id = db.query("SELECT count(*) AS n FROM transcription_history").get().n + 1;
  db.run("INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, delivered) VALUES (?, ?, '', ?, ?)",
    ["handy-" + id + ".opus", Date.now(), ${JSON.stringify(SAID)}, '{"way":"none"}']);
  log("WARN", "Post-processing isn't set up");
  processing--;
}, PROCESSING_MS); };
const phase = () => recording ? "Recording { locked: true, shown: true }" : processing ? "Processing { step: Transcribing, cancelled: false }" : "Idle";
// A press or a release of the combination registered on it now; a press
// held \`heldMs\` is judged by that length, as the app judges a key by when
// the system says it moved, else by when the release is taken.
const keyEdge = (combination, down, heldMs) => {
  const found = registered().find((k) => k.combination === combination);
  if (!found) return { ok: false, answer: "nothing is registered on " + combination + " now" };
  log("INFO", "Updates: the try-out's door ran " + JSON.stringify("key " + (down ? "down " : "up ") + combination));
  // A locked recording ends at the press, as the end on the start
  // combination does; from rest a press starts and its release tells
  // a tap from a hold.
  if (found.id === "hold_key:hold_space" && down) {
    pressedAt = Date.now();
    if (recording && losesEnd) { losesEnd = false; endedByPress = true; }
    else if (recording) { stopRecording(); endedByPress = true; dictate(); }
    else if (stale) { stale = false; endedByPress = true; log("DEBUG", "Ignoring press for 'hold_key:hold_space': it starts nothing"); }
  }
  if (found.id === "hold_key:hold_space" && !down) {
    const held = heldMs ?? Date.now() - pressedAt;
    if (endedByPress) { endedByPress = false; if (processing && staleAfterProcessing) stale = true; }
    else if (held >= 300) dictate();
    else startRecording();
  }
  if (found.id === "cancel" && down) cancelRecording();
  return { ok: true, answer: (down ? "pressed " : "released ") + found.id };
};
// How often the stand-in's door looks at its folder: at once, unless the
// test has it look as seldom as the app's door does on a busy computer.
const DOOR_EVERY = Number(process.env.STAND_IN_DOOR_EVERY ?? "5");
const look = async () => {
  const inbox = join(door, "in");
  for (const name of readdirSync(inbox).filter((n) => n.endsWith(".cmd")).sort()) {
    const text = readFileSync(join(inbox, name), "utf8").trim();
    rmSync(join(inbox, name));
    let ok = true, answer = "";
    const words = text.split(/\\s+/);
    if (text === "shortcuts") { shortcuts = true; answer = "ok"; }
    else if (text === "phase") answer = JSON.stringify({ idle: phase() === "Idle", phase: phase() });
    else if (text === "cancel") { cancelRecording(); log("INFO", "cancelled"); answer = "cancel sent"; }
    else if (text === "forward_typed_keys on" || text === "forward_typed_keys off") { forward = words[1] === "on"; line("setting", { forward_typed_keys: forward }); answer = JSON.stringify({ on: forward, availability: "available" }); }
    else if (words[0] === "paste") { pasteInMemory = words[1] === "memory"; answer = "pastes"; }
    else if (words[0] === "type") { const n = Number(words[1]); if (forward && (recording || processing)) heldKeys += n; said("typed " + n + (forward && (recording || processing) ? " held" : " passed")); answer = "typed"; }
    else if (words[0] === "set" && words[1] === "end_keys") { ends = JSON.parse(text.slice("set end_keys".length)); answer = "set"; }
    else if (words[0] === "end_typing") {
      const end = ends.find((e) => e.shortcut === words[1]);
      if (!recording || !end) { ok = false; answer = "nothing is registered on " + words[1] + " now"; }
      else { stopRecording(); const n = Number(words[2]); heldKeys += n; said("typed " + n + " held"); dictate(end.append_text !== ""); answer = JSON.stringify({ pressed: "ok" }); }
    }
    else if (words[0] === "end_released_in_processing") {
      if (!recording) { ok = false; answer = "nothing is registered on " + words[1] + " now"; }
      else {
        stopRecording(); dictate();
        // A release in Processing, as the swallowed press's order wants it, unless the
        // test has the first one miss it.
        const late = missesProcessing; missesProcessing = false;
        const phaseNow = late ? "Inserting" : phase();
        if (!late && staleAfterProcessing) stale = true;
        answer = JSON.stringify({ pressed: "ok", released: "ok", phase: phaseNow, processing: phaseNow.startsWith("Processing") });
      }
    }
    else if (text === "defaults") answer = JSON.stringify({ hold_threshold_ms: 300, forward_typed_keys: forward, values: { start_keys: [{ id: "start", shortcut: "ctrl+space" }], hold_keys: holds } });
    else if (words[0] === "set" && words[1] === "hold_keys") { holds = JSON.parse(text.slice("set hold_keys".length)); answer = "set"; }
    else if (text === "keys") answer = JSON.stringify(registered());
    else if (words[0] === "key") { ({ ok, answer } = keyEdge(words[2], words[1] === "down")); }
    else if (words[0] === "press") {
      // The press held as long as asked, in the door, as the app's door
      // holds it: nothing else is taken meanwhile.
      const downMs = Date.now();
      const down = keyEdge(words[1], true);
      if (!down.ok) ({ ok, answer } = down);
      else {
        const heldMs = Number(words[2]);
        await new Promise((r) => setTimeout(r, heldMs));
        const upMs = Date.now();
        const up = keyEdge(words[1], false, heldMs);
        answer = JSON.stringify({ pressed: down.answer, released: up.ok ? { Ok: up.answer } : { Err: up.answer }, down_ms: downMs, up_ms: upMs });
      }
    }
    else if (text === "quit") { line("done", { command: text, ok: true, answer: "quitting" }); process.exit(0); }
    else { ok = false; answer = "unknown command"; }
    line("done", { command: text, ok, answer });
  }
  setTimeout(look, DOOR_EVERY);
};
look();
`;
const standIn = join(dir, "stand-in.ts");
writeFileSync(standIn, STAND_IN);
const app = join(dir, "app");
writeFileSync(app, `#!/bin/sh\nexec bun ${JSON.stringify(standIn)} "$@"\n`);
chmodSync(app, 0o755);
writeFileSync(join(dir, "model.gguf"), "not a model");
writeFileSync(join(dir, "helper"), "");
const out = join(dir, "out");
const spoiltOut = join(dir, "spoilt");
const staleOut = join(dir, "stale");
const missOut = join(dir, "miss");
const earlyOut = join(dir, "early");
const beforeAppendOut = join(dir, "today");
const slowDoorOut = join(dir, "slow-door");
/** A whole run against the stand-in, with FAST's times: its exit status
 * and output. Each has a folder and a stand-in of its own, so they run
 * side by side. */
function runAgainstStandIn(
  into: string,
  cases: string | null,
  env: Record<string, string> = {},
): Promise<{ status: number | null; stdout: string; stderr: string }> {
  const args = [
    join(import.meta.dir, "dictation-run.ts"),
    "--app",
    app,
    "--live-host",
    join(dir, "helper"),
    "--model",
    join(dir, "model.gguf"),
    "--model-id",
    "test/model.gguf",
    "--audio",
    join(dir, "a.wav"),
    "--expect",
    SAID,
    "--out",
    into,
    "--times",
    JSON.stringify(FAST),
    ...(cases === null ? [] : ["--cases", cases]),
  ];
  return new Promise((done) => {
    const child = spawn("bun", args, { env: { ...process.env, ...env } });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (part) => (stdout += part));
    child.stderr.on("data", (part) => (stderr += part));
    const limit = setTimeout(() => child.kill("SIGKILL"), 60_000);
    child.on("close", (status) => {
      clearTimeout(limit);
      done({ status, stdout, stderr });
    });
  });
}
const startedAt = Date.now();
const [run, spoilt, staleRun, miss, early, beforeAppendRun, slowDoor] =
  await Promise.all([
    runAgainstStandIn(out, null),
    // The first end of a recording gets lost: case 1 leaves a recording.
    runAgainstStandIn(spoiltOut, "1,3,1", { STAND_IN_LOSES_FIRST_END: "1" }),
    // The swallowed press: a release during Processing leaves the next
    // press starting nothing.
    runAgainstStandIn(staleOut, "release_while_processing,1", {
      STAND_IN_STALE_RELEASE: "1",
    }),
    // The end's release misses Processing on its first try.
    runAgainstStandIn(missOut, "6", { STAND_IN_MISSES_PROCESSING: "1" }),
    // The typed keys let out before the text.
    runAgainstStandIn(earlyOut, "7,1", { STAND_IN_OUT_BEFORE_TEXT: "1" }),
    // The order before the rule of 2026-12-18: keys between the text and
    // what the end key appends.
    runAgainstStandIn(beforeAppendOut, "7", {
      STAND_IN_KEYS_BEFORE_APPEND: "1",
    }),
    // A door that looks at its folder as seldom as a busy computer has the
    // app's look (every 200 ms, later under load): a tap still is one,
    // since its length is the run's, not the door's.
    runAgainstStandIn(slowDoorOut, "1,4,5,3", {
      STAND_IN_DOOR_EVERY: String(SLOW_DOOR_MS),
    }),
  ]);
console.log(
  `dictation-run: seven whole runs against the stand-in took ${Date.now() - startedAt} ms`,
);
const report = JSON.parse(readFileSync(join(out, "results.json"), "utf8"));
try {
  assert.equal(run.status, 0, `${run.stdout}\n${run.stderr}`);
  assert.deepEqual(
    report.verdicts.map((v: { case: string; ok: boolean }) => [v.case, v.ok]),
    CASES.map((c) => [c, true]),
  );
  const byCase = Object.fromEntries(
    report.found.map((f: Found) => [f.case, f]),
  );
  assert.equal(byCase.tap_then_end.entries.length, 1);
  assert.ok(
    byCase.tap_then_end.endToText[0] >= 0 &&
      byCase.tap_then_end.endToText[0] < 5000,
  );
  assert.deepEqual(
    byCase.tap_then_end.problems.map((p: string) => p.slice(13)),
    ["[WARN] Post-processing isn't set up"],
  );
  assert.equal(byCase.hold.entries.length, 1);
  assert.equal(byCase.short_hold_alone.entries.length, 0);
  assert.deepEqual(byCase.short_hold_alone.keyLines, []);
  assert.equal(byCase.escape.entries.length, 0);
  assert.equal(byCase.two_in_a_row.entries.length, 2);
  assert.equal(byCase.two_in_a_row.endToText.length, 2);
  eachTextAsItCame(byCase.two_in_a_row);
  // The swallowed press's order: the end's release during Processing, a
  // rest, a press
  // that starts the next dictation.
  const after = byCase.release_while_processing as Found;
  assert.equal(after.entries.length, 2);
  assert.equal(after.endToText.length, 2);
  assert.ok(after.releasedIn?.startsWith("Processing"), after.releasedIn ?? "");
  assert.ok(
    after.notes.some((n) => n.startsWith("press after the rest: started")),
    JSON.stringify(after.notes),
  );
  // Forward Typed Keys: one dictation with its text, one cancelled, and
  // the sluice's order of both as the rule wants it.
  const typed = byCase.forward_typed_keys as Found;
  assert.equal(typed.entries.length, 1);
  assert.equal(typed.skipped, null);
  assert.deepEqual(
    typed.sluice.map((one) => forwardOrder(one.seen)),
    FORWARD_EXPECTED.map((one) => one.expected),
  );
  // The cases ran with "Forward Typed Keys" on, as it comes now,
  // and the case of its own put it back as it found it, not off.
  assert.ok(
    report.head.some((h: string) => h.includes("Forward Typed Keys on")),
    JSON.stringify(report.head),
  );
  const settingLines = readFileSync(join(out, "door", "state.jsonl"), "utf8")
    .split("\n")
    .filter(Boolean)
    .map((l) => JSON.parse(l))
    .filter((l) => l.kind === "setting");
  assert.equal(settingLines.at(-1)?.forward_typed_keys, true);
  // The settings file the run wrote: the onboarding done, the model chosen,
  // nothing that looks for updates.
  const settings = JSON.parse(
    readFileSync(
      join(
        out,
        "home",
        process.platform === "darwin"
          ? "Library/Application Support"
          : ".local/share",
        "com.pais.handy.dev",
        "settings_store.json",
      ),
      "utf8",
    ),
  ).settings;
  assert.equal(settings.onboarding_completed, true);
  assert.equal(settings.selected_model, "test/model.gguf");
  assert.equal(settings.update_checks, "never");
  // What came back, and no stand-in left running.
  assert.ok(
    readFileSync(join(out, "summary.md"), "utf8").includes(
      "| two_in_a_row | ok |",
    ),
  );
  const copy = new Database(join(out, "history.db"), { readonly: true });
  assert.equal(
    (
      copy.query("SELECT count(*) AS n FROM transcription_history").get() as {
        n: number;
      }
    ).n,
    7,
  );
  copy.close();
  const still = spawnSync("pgrep", ["-f", standIn], { encoding: "utf8" });
  assert.equal(still.stdout.trim(), "", "the stand-in still runs");

  // A case that leaves a recording running spoils nothing after it: the
  // run cancels it and waits for rest, and the next case checks for rest.
  assert.equal(spoilt.status, 1, `${spoilt.stdout}\n${spoilt.stderr}`);
  const spoiltReport = JSON.parse(
    readFileSync(join(spoiltOut, "results.json"), "utf8"),
  );
  assert.deepEqual(
    spoiltReport.verdicts.map((v: { case: string; ok: boolean }) => [
      v.case,
      v.ok,
    ]),
    [
      ["tap_then_end", false],
      ["short_hold_alone", true],
      ["tap_then_end", true],
    ],
  );
  const first = spoiltReport.found[0] as Found;
  assert.ok(
    first.notes.some((n) => n.includes("cancel")),
    JSON.stringify(first.notes),
  );
  assert.equal((spoiltReport.found[1] as Found).restBefore, null);

  // The app with the swallowed press: the press after a release during Processing starts
  // nothing, and the case says so.
  assert.equal(staleRun.status, 1, `${staleRun.stdout}\n${staleRun.stderr}`);
  const staleReport = JSON.parse(
    readFileSync(join(staleOut, "results.json"), "utf8"),
  );
  assert.deepEqual(
    staleReport.verdicts.map((v: { case: string; ok: boolean }) => [
      v.case,
      v.ok,
    ]),
    [
      ["release_while_processing", false],
      ["tap_then_end", true],
    ],
  );
  const staleWhy = staleReport.verdicts[0].why.join(" ");
  assert.ok(staleWhy.includes("started nothing"), staleWhy);

  // A computer fast enough that the end's release misses Processing: the
  // case tries again with a dictation of its own, and passes.
  assert.equal(miss.status, 0, `${miss.stdout}\n${miss.stderr}`);
  const missed = JSON.parse(readFileSync(join(missOut, "results.json"), "utf8"))
    .found[0] as Found;
  assert.equal(missed.dictations, 3);
  assert.equal(missed.entries.length, 3);
  assert.ok(
    missed.releasedIn?.startsWith("Processing"),
    missed.releasedIn ?? "",
  );
  assert.ok(
    missed.notes.some((n) => n.includes("Inserting")),
    JSON.stringify(missed.notes),
  );

  // An app that lets the typed keys out before the text: the case fails.
  assert.equal(early.status, 1, `${early.stdout}\n${early.stderr}`);
  const earlyReport = JSON.parse(
    readFileSync(join(earlyOut, "results.json"), "utf8"),
  );
  assert.deepEqual(
    earlyReport.verdicts.map((v: { case: string; ok: boolean }) => [
      v.case,
      v.ok,
    ]),
    [
      ["forward_typed_keys", false],
      ["tap_then_end", true],
    ],
  );

  // A slow door: every tap stays a tap, a short hold alone stays short.
  assert.equal(slowDoor.status, 0, `${slowDoor.stdout}\n${slowDoor.stderr}`);
  const slowReport = JSON.parse(
    readFileSync(join(slowDoorOut, "results.json"), "utf8"),
  );
  assert.deepEqual(
    slowReport.verdicts.map((v: { case: string; ok: boolean }) => [
      v.case,
      v.ok,
    ]),
    [
      ["tap_then_end", true],
      ["escape", true],
      ["two_in_a_row", true],
      ["short_hold_alone", true],
    ],
    JSON.stringify(slowReport.verdicts),
  );
  const slowByCase = Object.fromEntries(
    slowReport.found.map((f: Found) => [f.case, f]),
  );
  eachTextAsItCame(slowByCase.two_in_a_row);

  // The app before the rule of 2026-12-18: the case is red, and says why.
  assert.equal(
    beforeAppendRun.status,
    1,
    `${beforeAppendRun.stdout}\n${beforeAppendRun.stderr}`,
  );
  const beforeAppendWhy = JSON.parse(
    readFileSync(join(beforeAppendOut, "results.json"), "utf8"),
  ).verdicts[0].why.join(" ");
  assert.ok(
    beforeAppendWhy.includes(`"out 5 all","paste append"`),
    beforeAppendWhy,
  );
} finally {
  spawnSync("pkill", ["-f", standIn]);
  rmSync(dir, { recursive: true, force: true });
}
console.log("dictation-run: all checks passed");
