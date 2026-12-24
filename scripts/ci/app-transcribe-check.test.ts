// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/app-transcribe-check.test.ts
//
// scripts/ci/app-transcribe-check.py against a stand-in for the app: a small
// program that answers `--list-models --json`, `--transcribe-file … --json` and
// `--stream-file … --json` the way DanyWhere does (src-tauri/src/headless.rs) and can be told to go
// wrong in the ways a package can. Nothing is installed, loaded or recognized.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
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

const SCRIPT = resolve(import.meta.dir, "app-transcribe-check.py");
const MODEL_ID =
  "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
const MODEL_FILE = "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
const SPOKEN =
  "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

/** Seven words of it missing in a row. */
const WITH_A_GAP =
  "And so my fellow Americans, ask not what your country can do for your country.";

/** The stand-in. `FAKE_FAULT` is what goes wrong in its runs, with `list-` in
 * its list of models and with `stream-` in its streams; `FAKE_MODELS_DIR` is
 * the folder it takes for its models folder; every call's arguments go to
 * `FAKE_CALLS`, one JSON line each, with whether `FAKE_WRAPPED` was set. Like
 * the app it refuses an option it doesn't know. */
const FAKE_APP = `#!/usr/bin/env python3
import json, os, sys, time

args = sys.argv[1:]
models_dir = os.environ["FAKE_MODELS_DIR"]
here = os.path.exists(os.path.join(models_dir, "${MODEL_FILE}"))
fault = os.environ.get("FAKE_FAULT", "")
with open(os.environ["FAKE_CALLS"], "a") as calls:
    calls.write(json.dumps({"args": args, "wrapped": os.environ.get("FAKE_WRAPPED", ""), "model_here": here}) + "\\n")

# The app's log goes to standard error in a run without a window, a line like this at every start.
print("[2026-12-08][19:26:30][danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit 0123456)", file=sys.stderr)
if "--list-models" in args:
    if fault == "list-garbage":
        print("this is no list")
        sys.exit(0)
    print(json.dumps([
        {"id": "whisper-small", "filename": "whisper-small.gguf", "is_downloaded": False},
        {"id": "${MODEL_ID}", "filename": "${MODEL_FILE}", "is_downloaded": here},
    ], indent=2))
    sys.exit(0)

known = ("--transcribe-file", "--stream-file", "--model", "--repeat", "--json", "--language")
for option in args:
    if option.startswith("--") and option not in known:
        print(f"error: unexpected argument '{option}' found", file=sys.stderr)
        sys.exit(2)
print("[portable] data dir: somewhere", file=sys.stderr)
print("Sharplight: the helper loads the model", file=sys.stderr)
if not here:
    print("error: load_model failed: Model not available", file=sys.stderr)
    sys.exit(1)
if fault == "hang":
    time.sleep(60)
    open(os.environ["FAKE_CALLS"] + ".woke", "w").close()
if fault == "exit-1":
    print("error: load_model failed: the speech helper is missing", file=sys.stderr)
    sys.exit(1)
if fault == "no-json":
    print("model=x engine=sharplight")
    sys.exit(0)
if "--stream-file" in args:
    spoken = "${SPOKEN}"
    print(json.dumps({
        "model": args[args.index("--model") + 1],
        "language": "auto",
        "engine": "server" if fault == "stream-server" else "sharplight",
        "streamed_by": [None if fault == "stream-none" else "sharplight"],
        "audio_secs": 11.0,
        "load_ms": 1300,
        "after_last_frame_ms": [60],
        "best_after_last_frame_ms": 60,
        "first_text_after_audio_s": [2.1],
        "text": "Thank you for watching." if fault == "stream-wrong-text" else spoken,
    }))
    sys.exit(0)
result = {
    "model": args[args.index("--model") + 1],
    "requested_device": "settings",
    "bound_backend": "cpu",
    "engine": "server" if fault == "server" else "sharplight",
    "audio_secs": 11.0,
    "load_ms": 1200,
    "transcribe_ms": [2500],
    "best_ms": 2500,
    "rtf": 4.4,
    "text": {"wrong-text": "Thank you for watching.", "gap": "${WITH_A_GAP}"}.get(fault, "${SPOKEN}"),
    "language": "en",
    "language_source": "settings",
}
print(json.dumps(result))
`;

type Run = {
  code: number | null;
  out: string;
  calls: { args: string[]; wrapped: string; model_here: boolean }[];
  report: any;
  modelsDir: string;
  /** Whether a stand-in that hangs was left alone until it went on. */
  woke: boolean;
};

type Setup = {
  /** What goes wrong in the stand-in. */
  fault?: string;
  /** The stand-in looks for its models in another folder than the check fills. */
  appLooksElsewhere?: boolean;
  /** The model file is in the models folder before the check runs. */
  modelAlreadyThere?: boolean;
  /** Arguments that replace or add to the usual ones. */
  args?: (usual: Record<string, string>) => string[];
};

const scratch = mkdtempSync(join(tmpdir(), "app-transcribe-check-"));
let runs = 0;

function check(setup: Setup = {}): Run {
  const dir = join(scratch, `run-${++runs}`);
  const modelsDir = join(dir, "data", "models");
  mkdirSync(join(dir, "download"), { recursive: true });
  const app = join(dir, "fake-app");
  writeFileSync(app, FAKE_APP);
  chmodSync(app, 0o755);
  const wav = join(dir, "download", "jfk.wav");
  writeFileSync(wav, "RIFF");
  const model = join(dir, "download", MODEL_FILE);
  writeFileSync(model, "the model");
  if (setup.modelAlreadyThere) {
    mkdirSync(modelsDir, { recursive: true });
    writeFileSync(join(modelsDir, MODEL_FILE), "the model, from before");
  }
  const usual = {
    "--app": app,
    "--wav": wav,
    "--model-file": model,
    "--models-dir": modelsDir,
    "--expect": SPOKEN,
    "--label": "the stand-in",
    "--report": join(dir, "report.json"),
  };
  const args = setup.args
    ? setup.args(usual)
    : Object.entries(usual).flatMap(([name, value]) => [name, value]);
  const callsFile = join(dir, "calls.jsonl");
  const done = spawnSync("python3", [SCRIPT, ...args], {
    encoding: "utf8",
    env: {
      ...process.env,
      FAKE_FAULT: setup.fault ?? "",
      FAKE_MODELS_DIR: setup.appLooksElsewhere
        ? join(dir, "elsewhere")
        : modelsDir,
      FAKE_CALLS: callsFile,
    },
  });
  const calls = existsSync(callsFile)
    ? readFileSync(callsFile, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line))
    : [];
  const reportFile = join(dir, "report.json");
  return {
    code: done.status,
    out: `${done.stdout}\n${done.stderr}`,
    calls,
    report: existsSync(reportFile)
      ? JSON.parse(readFileSync(reportFile, "utf8"))
      : null,
    modelsDir,
    woke: existsSync(`${callsFile}.woke`),
  };
}

const flat = (usual: Record<string, string>) =>
  Object.entries(usual).flatMap(([name, value]) => [name, value]);
const transcriptions = (run: Run) =>
  run.calls.filter((call) => call.args.includes("--transcribe-file"));
const streams = (run: Run) =>
  run.calls.filter((call) => call.args.includes("--stream-file"));

/** The usual arguments, with another limit for the share of wrong words. */
const withLimit = (limit: string) => (usual: Record<string, string>) => [
  ...flat(usual),
  ...["--max-word-error", limit],
];

const tests: [string, () => void][] = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("the app recognizes the recording: exit 0, and the report gives its answer", () => {
  const run = check();
  assert.equal(run.code, 0, run.out);
  const result = run.report.run;
  assert.equal(result.ok, true);
  assert.equal(result.engine, "sharplight");
  assert.equal(result.text, SPOKEN);
  assert.equal(result.word_error, 0);
  assert.equal(result.load_ms, 1200);
  assert.equal(result.best_ms, 2500);
  assert.equal(result.backend, "cpu");
  assert.equal(run.report.label, "the stand-in");
  assert.equal(run.report.model_id, MODEL_ID);
  assert.match(run.out, /the stand-in: recognized on cpu/);
});

test("it asks the app as a script would: the models' list first, then the recording", () => {
  const run = check();
  assert.equal(run.calls.length, 2, run.out);
  assert.deepEqual(run.calls[0].args, ["--list-models", "--json"]);
  const wav = run.calls[1].args[1];
  assert.match(wav, /jfk\.wav$/);
  assert.deepEqual(run.calls[1].args, [
    "--transcribe-file",
    wav,
    "--model",
    MODEL_ID,
    "--json",
  ]);
});

test("--language tells the app the recording's language, the stream too", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--stream", "--language", "de"],
  });
  assert.equal(run.code, 0, run.out);
  const told = [...transcriptions(run), ...streams(run)];
  assert.equal(told.length, 2, run.out);
  for (const call of told)
    assert.deepEqual(call.args.slice(-2), ["--language", "de"]);
});

test("the model file is in the app's models folder for the runs and gone afterwards", () => {
  const run = check();
  assert.equal(run.calls.length, 2, run.out);
  assert.deepEqual(
    run.calls.map((call) => call.model_here),
    [true, true],
  );
  assert.deepEqual(readdirSync(run.modelsDir), []);
});

test("a model file that was there before stays, with its content", () => {
  const run = check({ modelAlreadyThere: true });
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls.length, 2);
  assert.equal(
    readFileSync(join(run.modelsDir, MODEL_FILE), "utf8"),
    "the model, from before",
  );
});

test("a text from anywhere but the package's helper fails and says where it came from", () => {
  const run = check({ fault: "server" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.equal(run.report.run.engine, "server");
  assert.match(run.out, /server held the model, not the package's helper/);
  // What the app wrote to its log says why; the check shows its end.
  assert.match(run.out, /the helper loads the model/);
});

test("other words than the spoken ones fail", () => {
  const run = check({ fault: "wrong-text" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.ok(run.report.run.word_error > 0.25);
});

test("with --passage that many words missing in a row fail, however few of all they are", () => {
  const without = check({ fault: "gap", args: withLimit("0.5") });
  assert.equal(without.code, 0, without.out);
  const run = check({
    fault: "gap",
    args: (usual) => [...withLimit("0.5")(usual), "--passage", "6"],
  });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /missing: you ask what you can do for/);
  assert.deepEqual(run.report.run.missing, ["you ask what you can do for"]);
  const whole = check({
    args: (usual) => [...withLimit("0.5")(usual), "--passage", "6"],
  });
  assert.equal(whole.code, 0, whole.out);
  assert.deepEqual(whole.report.run.missing, []);
});

test("a run the app ends with an error fails and shows the end of its log", () => {
  const run = check({ fault: "exit-1" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.equal(run.report.run.exit_code, 1);
  assert.match(run.out, /load_model failed: the speech helper is missing/);
});

test("a run without a result in JSON fails", () => {
  const run = check({ fault: "no-json" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.match(run.out, /no result/i);
});

test("an app that doesn't see the model fails before any run and names the folder", () => {
  const run = check({ appLooksElsewhere: true });
  assert.equal(run.code, 1, run.out);
  assert.equal(transcriptions(run).length, 0);
  assert.equal(run.report.run, undefined);
  assert.ok(run.out.includes(run.modelsDir), run.out);
  assert.deepEqual(readdirSync(run.modelsDir), []);
});

test("an app that gives no answer is stopped at the time limit", () => {
  const run = check({
    fault: "hang",
    args: (usual) => [...flat(usual), "--timeout", "2"],
  });
  assert.equal(run.code, 1, run.out);
  assert.ok(!run.woke, "stopped, not waited for");
  assert.match(run.out, /no answer within 2 s/);
});

test("without --stream no recording is streamed", () => {
  const run = check();
  assert.equal(streams(run).length, 0);
  assert.equal(run.report.stream, undefined);
});

test("with --stream the recording is streamed too, after the run", () => {
  const run = check({ args: (usual) => [...flat(usual), "--stream"] });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(
    run.calls.slice(1).map((call) => call.args[0]),
    ["--transcribe-file", "--stream-file"],
  );
  const result = run.report.stream;
  assert.equal(result.ok, true);
  assert.deepEqual(result.streamed_by, ["sharplight"]);
  assert.equal(result.after_last_frame_ms, 60);
  assert.deepEqual(result.first_text_after_audio_s, [2.1]);
  assert.equal(result.word_error, 0);
  assert.match(run.out, /the model's stream: .*60 ms after the last frame/);
});

test("the recording is streamed although its run as a whole failed", () => {
  const run = check({
    fault: "wrong-text",
    args: (usual) => [...flat(usual), "--stream"],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.equal(run.report.stream.ok, true);
});

test("a stream that wrote no text of its own fails, although the text is right", () => {
  const run = check({
    fault: "stream-none",
    args: (usual) => [...flat(usual), "--stream"],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, true);
  assert.equal(run.report.stream.ok, false);
  assert.match(run.out, /the model's own stream didn't write the text/);
});

test("a stream with other words or from somewhere else fails", () => {
  for (const fault of ["stream-wrong-text", "stream-server"]) {
    const run = check({
      fault,
      args: (usual) => [...flat(usual), "--stream"],
    });
    assert.equal(run.code, 1, run.out);
    assert.equal(run.report.run.ok, true);
    assert.equal(run.report.stream.ok, false);
  }
});

test("--repeat has the app transcribe the recording that often; a stream runs once", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--repeat", "3", "--stream"],
  });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(transcriptions(run)[0].args.slice(-2), ["--repeat", "3"]);
  assert.ok(!streams(run)[0].args.includes("--repeat"));
});

// xvfb-run, which the Linux audit starts the app with, writes what the app
// sends to standard error into its standard output: the log's lines, which
// begin with a bracket, then stand before the answer.
const MERGED = `sh -c 'exec "$0" "$@" 2>&1'`;

test("the app's log in its standard output, as under xvfb-run, doesn't hide its answers", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--run-with", MERGED],
  });
  assert.equal(run.code, 0, run.out);
  assert.equal(run.report.run.ok, true);
});

test("a failed run shows the end of the app's log also where it comes with the standard output", () => {
  const run = check({
    fault: "server",
    args: (usual) => [...flat(usual), "--run-with", MERGED],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.run.ok, false);
  assert.match(run.out, /the helper loads the model/);
});

test("an app that lists no models shows what it wrote instead", () => {
  const run = check({ fault: "list-garbage" });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /gave no list of models/);
  assert.match(run.out, /this is no list/);
});

test("the words of --run-with come before the program", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--run-with", "env FAKE_WRAPPED=yes"],
  });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(
    run.calls.map((call) => call.wrapped),
    ["yes", "yes"],
  );
});

test("bad input ends with 2 and never starts the app", () => {
  const missing = (name: string) => (usual: Record<string, string>) =>
    flat({ ...usual, [name]: join(scratch, "no-such-file") });
  for (const args of [
    missing("--wav"),
    missing("--model-file"),
    missing("--app"),
    (usual: Record<string, string>) => [...flat(usual), "--repeat", "0"],
    (usual: Record<string, string>) => flat(usual).slice(2),
  ]) {
    const run = check({ args });
    assert.equal(run.code, 2, run.out);
    assert.equal(run.calls.length, 0);
  }
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 12).join("\n")}\n`,
    );
  }
}
rmSync(scratch, { recursive: true, force: true });
if (failed > 0) {
  console.error(
    `app-transcribe-check: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`app-transcribe-check: all ${tests.length} checks passed`);
