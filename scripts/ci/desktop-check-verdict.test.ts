// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/desktop-check-verdict.test.ts
//
// scripts/ci/desktop-check-verdict.py against folders made up here, each as
// one dictation under a desktop without a screen leaves it: the app's log,
// the events with their times, the History database and the screen's
// pictures. No app, no container and no desktop runs; the log lines are
// written after the app's own (a log of 2026-12-07 was the pattern), with
// made-up text.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { Database } from "bun:sqlite";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "desktop-check-verdict.py");
const SPOKEN =
  "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";
/** What the model writes for it: other punctuation, other capitals. */
const HEARD =
  "And so my fellow Americans ask not what your country can do for you. Ask what you can do for your country.";
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const MODEL =
  "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";

type Variant = "layer" | "window" | "x11";

/** One dictation as the folder tells it. Every time is in seconds after the
 * app's start. */
type Run = {
  /** The app is from before its log named the milliseconds. */
  logToTheSecond?: boolean;
  variant: Variant;
  /** Which way the log says the overlay took; default: the variant's own. */
  overlayLog?: Variant;
  commit?: string;
  alive?: boolean;
  /** Whether the log has the line that the live stream started. */
  streamStarted?: boolean;
  /** How long after the stream's start its first words came, in seconds, or
   * null for a stream that showed none. */
  firstWords?: number | null;
  /** Whether the log has the line of the stream's end. */
  streamEnded?: boolean;
  /** Whether the stream gave the recording's text; else the app transcribed
   * the recording as a whole. */
  streamGaveText?: boolean;
  /** The text in History, or null for no entry. */
  history?: string | null;
  /** The pictures: milliseconds after the start signal and how wide the
   * overlay's text is then (0: the screen as before the dictation). */
  shots?: Array<[number, number]>;
  /** Leave out a file the check reads. */
  without?: "log" | "events" | "history" | "idle";
  /** The day the app started at 23:59:50, to cross midnight. */
  lateStart?: boolean;
};

const SIGNAL_START = 11;
const AUDIO_START = 14;
const AUDIO_END = 25;
const SIGNAL_STOP = 27;

const WIDTH = 64;
const HEIGHT = 36;

const sandboxes: string[] = [];

/** A picture of the screen: grey, with the overlay's bar as wide as its
 * text. */
function picture(textWidth: number): Buffer {
  const pixels = Buffer.alloc(WIDTH * HEIGHT * 3, 0x30);
  if (textWidth > 0) {
    for (let y = 26; y < 32; y++) {
      for (let x = 8; x < 8 + 6 + textWidth; x++) {
        pixels.fill(0xee, (y * WIDTH + x) * 3, (y * WIDTH + x) * 3 + 3);
      }
    }
  }
  return Buffer.concat([Buffer.from(`P6\n${WIDTH} ${HEIGHT}\n255\n`), pixels]);
}

/** The pictures of a dictation whose words grow while the audio runs. */
function growingShots(): Array<[number, number]> {
  const shots: Array<[number, number]> = [];
  for (let ms = 30; ms < (SIGNAL_STOP - SIGNAL_START + 8) * 1000; ms += 500) {
    const second = SIGNAL_START + ms / 1000;
    let width = 0;
    if (second >= AUDIO_START + 1.5 && second < SIGNAL_STOP + 1) {
      width = Math.min(40, Math.floor((second - AUDIO_START) * 3));
    }
    shots.push([ms, width]);
  }
  return shots;
}

function stamp(run: Run, second: number, millis = false): string {
  const base = run.lateStart
    ? Date.UTC(2026, 11, 8, 23, 59, 50)
    : Date.UTC(2026, 11, 8, 20, 15, 30);
  const iso = new Date(base + second * 1000).toISOString();
  const day = iso.slice(0, 10);
  // The app's log names the milliseconds too, since 36e6ef900 (2026-12-12).
  const time = iso.slice(11, millis || !run.logToTheSecond ? 23 : 19);
  return millis ? `${day} ${time}` : `[${day}][${time}]`;
}

function logOf(run: Run): string {
  const way = run.overlayLog ?? run.variant;
  const at = (second: number) => stamp(run, second);
  const lines = [
    `${at(0)}[danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit ${run.commit ?? COMMIT})`,
    way === "x11"
      ? `${at(0)}[danywhere_app_lib][INFO] GTK backend: GDK_BACKEND=Some("x11"), DANYWHERE_GDK_BACKEND=Some("x11") (set from: DANYWHERE_GDK_BACKEND)`
      : `${at(0)}[danywhere_app_lib][INFO] GTK backend: GDK_BACKEND=None, DANYWHERE_GDK_BACKEND=None (set from: nothing)`,
    `${at(0)}[danywhere_app_lib::signal_handle][DEBUG] Signal handler registered (SIGUSR2; SIGUSR1 is left to WebKitGTK)`,
  ];
  if (way === "window") {
    lines.push(
      `${at(0)}[danywhere_app_lib::overlay][DEBUG] Skipping GTK layer shell init (DANYWHERE_NO_GTK_LAYER_SHELL is enabled)`,
    );
  }
  lines.push(
    way === "layer"
      ? `${at(0)}[danywhere_app_lib::overlay][DEBUG] GTK layer shell initialized for overlay window`
      : `${at(0)}[danywhere_app_lib::overlay][DEBUG] GTK layer shell not available, falling back to regular window`,
    `${at(0)}[danywhere_app_lib::overlay][DEBUG] Recording overlay window created successfully (hidden)`,
    `${at(SIGNAL_START)}[danywhere_app_lib::signal_handle][DEBUG] Received SIGUSR2`,
    // Known noise of the sound server in a container: no fault of the app.
    `${at(SIGNAL_START)}[pulseaudio::client::reactor][ERROR] Reactor error: Client disconnected`,
    `${at(SIGNAL_START + 1)}[danywhere_transcription::speech_host::whole][INFO] Speech host: process 1 loaded model '${MODEL}' on cpu`,
  );
  if (run.streamStarted ?? true) {
    lines.push(
      `${at(SIGNAL_START + 1)}[danywhere_transcription::transcription::live::helper_stream][INFO] Live streaming transcription started in the helper (model '${MODEL}', backend 'cpu', language None)`,
    );
  }
  lines.push(
    `${at(SIGNAL_STOP)}[danywhere_app_lib::signal_handle][DEBUG] Received SIGUSR2`,
  );
  const helper = "danywhere_transcription::transcription::live::helper_stream";
  lines.push(
    (run.streamGaveText ?? true)
      ? `${at(SIGNAL_STOP + 1)}[${helper}][INFO] Live transcription in the helper: 13.70 s of audio, its text 62 ms after the end`
      : `${at(SIGNAL_STOP + 1)}[${helper}][INFO] Live transcription in the helper gave no text; transcribing the recording in batch`,
  );
  if (run.streamEnded ?? true) {
    const first = run.firstWords === undefined ? 4 : run.firstWords;
    const words =
      first === null
        ? "0 updates; first text: none; first confirmed text: none"
        : `12 updates; first text: after ${(first - 0.2).toFixed(2)} s of audio (${first.toFixed(2)} s after its start); first confirmed text: after 13.70 s of audio (13.95 s after its start)`;
    lines.push(
      `${at(SIGNAL_STOP + 1)}[danywhere_transcription::speech_host][INFO] Speech host: stream 1 of process 1 ended after 13.70 s of audio and ${words}`,
    );
  }
  lines.push(
    `${at(SIGNAL_STOP + 1)}[danywhere_transcription::transcription][INFO] Transcription completed in 0.28s for 13.70s of audio (48.60x real-time)`,
    `${at(SIGNAL_STOP + 1)}[danywhere_transcription::transcription][INFO] Transcription result: [REDACTED]`,
    `${at(SIGNAL_STOP + 1)}[danywhere_storage::history][DEBUG] Saved history entry with id 1`,
  );
  return lines.join("\n") + "\n";
}

function eventsOf(run: Run): string {
  const at = (second: number) => stamp(run, second, true);
  return (
    [
      `${at(0)} app start`,
      `${at(SIGNAL_START)} signal start`,
      `${at(AUDIO_START)} audio start`,
      `${at(AUDIO_END)} audio end`,
      `${at(SIGNAL_STOP)} signal stop`,
      `${at(SIGNAL_STOP + 8)} shots done`,
      `${at(SIGNAL_STOP + 8)} app alive at the end: ${(run.alive ?? true) ? "yes" : "no"}`,
    ].join("\n") + "\n"
  );
}

/** Writes the folder of one dictation and returns its path. */
function folderOf(run: Run): string {
  const dir = mkdtempSync(join(tmpdir(), "desktop-check-verdict-"));
  sandboxes.push(dir);
  if (run.without !== "log")
    writeFileSync(join(dir, "danywhere.log"), logOf(run));
  if (run.without !== "events")
    writeFileSync(join(dir, "events.log"), eventsOf(run));
  if (run.without !== "history") {
    const db = new Database(join(dir, "history.db"));
    db.run(
      "CREATE TABLE transcription_history (id INTEGER PRIMARY KEY AUTOINCREMENT, file_name TEXT NOT NULL, timestamp INTEGER NOT NULL, saved BOOLEAN NOT NULL DEFAULT 0, title TEXT NOT NULL, transcription_text TEXT NOT NULL, post_processed_text TEXT)",
    );
    const text = run.history === undefined ? HEARD : run.history;
    if (text !== null) {
      db.run(
        "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text) VALUES (?, ?, ?, ?)",
        ["recording-1.ogg", 1796760000, "a title", text],
      );
    }
    db.close();
  }
  mkdirSync(join(dir, "shots"));
  if (run.without !== "idle")
    writeFileSync(join(dir, "shots", "idle.ppm"), picture(0));
  (run.shots ?? growingShots()).forEach(([ms, width], index) => {
    const name = `shot-${String(index + 1).padStart(3, "0")}_${String(ms).padStart(6, "0")}ms.ppm`;
    writeFileSync(join(dir, "shots", name), picture(width));
  });
  return dir;
}

type Outcome = { code: number | null; output: string; lines: string[] };

function verdict(run: Run, extra: string[] = []): Outcome {
  return verdictOf(folderOf(run), run.variant, extra);
}

function verdictOf(
  dir: string,
  variant: string,
  extra: string[] = [],
): Outcome {
  const result = spawnSync(
    "python3",
    [
      SCRIPT,
      dir,
      "--variant",
      variant,
      "--expect",
      SPOKEN,
      "--label",
      "sway, x64",
      ...extra,
    ],
    { encoding: "utf8", timeout: 60_000 },
  );
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
  return {
    code: result.status,
    output,
    lines: output.split("\n").filter(Boolean),
  };
}

/** The line of one check. */
function line(outcome: Outcome, check: string): string {
  const found = outcome.lines.filter((text) => text.includes(`: ${check}: `));
  assert.equal(
    found.length,
    1,
    `one line for "${check}" in:\n${outcome.output}`,
  );
  return found[0];
}

function passes(outcome: Outcome, check: string): string {
  const text = line(outcome, check);
  assert.match(text, new RegExp(`: ${check}: passed`), outcome.output);
  return text;
}

function fails(outcome: Outcome, check: string, why: RegExp): void {
  const text = line(outcome, check);
  assert.match(text, new RegExp(`: ${check}: FAILED`), outcome.output);
  assert.match(text, why, outcome.output);
  assert.equal(outcome.code, 1, outcome.output);
  assert.match(outcome.output, /VERDICT FAILED/);
  // A check that fails says so in its own words, never as a Python traceback.
  assert.doesNotMatch(outcome.output, /Traceback/);
}

const CHECKS = ["app", "overlay", "live preview", "screen", "history"];

const tests: Array<[string, () => void]> = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

for (const variant of ["layer", "window", "x11"] as Variant[]) {
  test(`a dictation that shows its words passes every check (${variant})`, () => {
    const outcome = verdict({ variant });
    for (const check of CHECKS) passes(outcome, check);
    assert.equal(outcome.code, 0, outcome.output);
    assert.match(outcome.output, /sway, x64: VERDICT passed/);
    assert.doesNotMatch(outcome.output, /FAILED/);
  });
}

test("the log of a release from before the milliseconds is read too", () => {
  const outcome = verdict({ variant: "layer", logToTheSecond: true });
  assert.equal(outcome.code, 0, outcome.output);
});

test("the lines say what was found, in numbers", () => {
  const outcome = verdict({ variant: "layer" });
  assert.match(passes(outcome, "app"), /0\.9\.5/);
  assert.match(passes(outcome, "app"), /0123456789ab/);
  assert.match(passes(outcome, "overlay"), /layer shell/);
  const live = passes(outcome, "live preview");
  assert.match(live, /cpu/);
  assert.match(live, /first words after 3\.80 s of audio/);
  assert.match(live, /12 updates/);
  // The first word's picture: 1.5 s after the audio's start, 3 s after the signal.
  assert.match(passes(outcome, "screen"), /4530 ms/);
  assert.match(passes(outcome, "history"), /word error 0%/);
});

test("the overlay took another way than the variant asks for", () => {
  fails(
    verdict({ variant: "layer", overlayLog: "window" }),
    "overlay",
    /layer shell is asked for, and the overlay is a regular Wayland window/,
  );
  fails(
    verdict({ variant: "window", overlayLog: "layer" }),
    "overlay",
    /layer shell/,
  );
  fails(verdict({ variant: "x11", overlayLog: "window" }), "overlay", /x11/i);
  fails(verdict({ variant: "window", overlayLog: "x11" }), "overlay", /x11/i);
});

test("a failed check leaves the others as they are", () => {
  const outcome = verdict({ variant: "layer", overlayLog: "window" });
  for (const check of CHECKS.filter((name) => name !== "overlay"))
    passes(outcome, check);
  assert.match(outcome.output, /VERDICT FAILED: 1 of 5/);
});

test("the package was built from another commit", () => {
  const outcome = verdict({ variant: "layer" }, ["--commit", "f".repeat(40)]);
  fails(outcome, "app", /commit/);
  assert.equal(verdict({ variant: "layer" }, ["--commit", COMMIT]).code, 0);
});

test("the app did not live to the end", () => {
  fails(verdict({ variant: "layer", alive: false }), "app", /alive|ended/);
});

test("the live stream never started", () => {
  fails(
    verdict({ variant: "layer", streamStarted: false }),
    "live preview",
    /started/,
  );
});

test("the words came only after the speaker had ended", () => {
  const firstWords = AUDIO_END - SIGNAL_START;
  fails(
    verdict({ variant: "layer", firstWords }),
    "live preview",
    /first words .*audio ended/,
  );
});

test("the stream showed no word at all", () => {
  fails(
    verdict({ variant: "layer", firstWords: null }),
    "live preview",
    /without a word/,
  );
});

test("the preview never came to an end", () => {
  fails(
    verdict({ variant: "layer", streamEnded: false }),
    "live preview",
    /no line that the stream ended/,
  );
});

test("the recording's text didn't come from the stream", () => {
  fails(
    verdict({ variant: "layer", streamGaveText: false }),
    "live preview",
    /stream gave no text/,
  );
});

test("the screen never showed the overlay", () => {
  const blank = growingShots().map(([ms]) => [ms, 0] as [number, number]);
  fails(
    verdict({ variant: "layer", shots: blank }),
    "screen",
    /never|no picture/,
  );
});

test("the overlay was there, but its picture stood still", () => {
  const still = growingShots().map(
    ([ms, width]) => [ms, width > 0 ? 20 : 0] as [number, number],
  );
  fails(verdict({ variant: "layer", shots: still }), "screen", /1 /);
});

test("the overlay's picture changed only after the audio had ended", () => {
  const audioEndMs = (AUDIO_END - SIGNAL_START) * 1000;
  const late = growingShots().map(
    ([ms, width]) =>
      [ms, ms > audioEndMs ? Math.max(width, 5) : 0] as [number, number],
  );
  fails(
    verdict({ variant: "layer", shots: late }),
    "screen",
    /while the audio ran/,
  );
});

test("no pictures at all", () => {
  fails(verdict({ variant: "layer", shots: [] }), "screen", /no picture/);
  fails(verdict({ variant: "layer", without: "idle" }), "screen", /idle/);
});

test("History has no entry, or another text", () => {
  fails(verdict({ variant: "layer", history: null }), "history", /no entry/);
  fails(
    verdict({
      variant: "layer",
      history: "Something else entirely was heard here.",
    }),
    "history",
    /word error/,
  );
  fails(
    verdict({ variant: "layer", without: "history" }),
    "history",
    /history\.db/,
  );
});

test("History may differ in a few words", () => {
  // Two of 22 words: 9 %, below the quarter that is the limit.
  const close = HEARD.replace("fellow", "yellow").replace(
    "country.",
    "county.",
  );
  assert.match(
    passes(verdict({ variant: "layer", history: close }), "history"),
    /9%/,
  );
});

test("a folder without the app's log or without the events", () => {
  const noLog = verdict({ variant: "layer", without: "log" });
  fails(noLog, "app", /danywhere\.log/);
  fails(noLog, "overlay", /danywhere\.log/);
  fails(noLog, "live preview", /danywhere\.log/);
  const noEvents = verdict({ variant: "layer", without: "events" });
  fails(noEvents, "live preview", /events\.log/);
  fails(noEvents, "screen", /events\.log/);
});

test("a dictation across midnight", () => {
  const outcome = verdict({ variant: "layer", lateStart: true });
  assert.equal(outcome.code, 0, outcome.output);
  const firstWords = AUDIO_END - SIGNAL_START;
  fails(
    verdict({ variant: "layer", lateStart: true, firstWords }),
    "live preview",
    /audio/,
  );
});

test("the pictures that differ are kept as PNG, the others are not", () => {
  const dir = folderOf({ variant: "layer" });
  const frames = join(dir, "frames");
  const outcome = verdictOf(dir, "layer", ["--frames", frames]);
  assert.equal(outcome.code, 0, outcome.output);
  const kept = readdirSync(frames).sort();
  // The idle screen and one per width the overlay's text had.
  const widths = new Set(
    growingShots()
      .map(([, width]) => width)
      .filter((width) => width > 0),
  );
  assert.equal(kept.length, widths.size + 1, kept.join(" "));
  assert.equal(kept[0], "idle.png");
  for (const name of kept) {
    assert.match(name, /^(idle|shot-\d{3}_\d{6}ms)\.png$/);
    const bytes = readFileSync(join(frames, name));
    assert.deepEqual(
      [...bytes.subarray(0, 8)],
      [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
    );
    // IHDR: the picture's size, eight bits a channel, colour type 2 (RGB).
    assert.equal(bytes.readUInt32BE(16), WIDTH);
    assert.equal(bytes.readUInt32BE(20), HEIGHT);
    assert.deepEqual([...bytes.subarray(24, 26)], [8, 2]);
  }
  // The folder's own pictures stay as they are.
  assert.ok(existsSync(join(dir, "shots", "idle.ppm")));
});

test("wrong use", () => {
  const dir = folderOf({ variant: "layer" });
  assert.equal(verdictOf(dir, "kde").code, 2);
  const missing = spawnSync("python3", [SCRIPT], { encoding: "utf8" });
  assert.equal(missing.status, 2);
  assert.equal(verdictOf(join(dir, "nowhere"), "layer").code, 2);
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
    `desktop-check-verdict: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`desktop-check-verdict: all ${tests.length} checks passed`);
