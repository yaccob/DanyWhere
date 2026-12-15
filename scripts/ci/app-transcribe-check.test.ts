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

/** The stand-in. `FAKE_FAULT` is `<engine>:<fault>` and applies to that
 * engine's runs alone, a fault that begins with `stream-` to its streams; `FAKE_MODELS_DIR` is the folder it takes for its
 * models folder; every call's arguments go to `FAKE_CALLS`, one JSON line
 * each, with whether `FAKE_WRAPPED` was set. */
const FAKE_APP = `#!/usr/bin/env python3
import json, os, sys, time

args = sys.argv[1:]
models_dir = os.environ["FAKE_MODELS_DIR"]
here = os.path.exists(os.path.join(models_dir, "${MODEL_FILE}"))
with open(os.environ["FAKE_CALLS"], "a") as calls:
    calls.write(json.dumps({"args": args, "wrapped": os.environ.get("FAKE_WRAPPED", ""), "model_here": here}) + "\\n")

# The app's log goes to standard error in a run without a window, a line like this at every start.
print("[2026-12-08][19:26:30][danywhere_app_lib][INFO] DanyWhere 0.9.5 (commit 0123456)", file=sys.stderr)
if "--list-models" in args:
    if os.environ.get("FAKE_FAULT") == "list:garbage":
        print("this is no list")
        sys.exit(0)
    print(json.dumps([
        {"id": "whisper-small", "filename": "whisper-small.gguf", "is_downloaded": False},
        {"id": "${MODEL_ID}", "filename": "${MODEL_FILE}", "is_downloaded": here},
    ], indent=2))
    sys.exit(0)

engine = args[args.index("--engine") + 1]
fault = ""
wanted, _, name = os.environ.get("FAKE_FAULT", "").partition(":")
if wanted == engine:
    fault = name
print("[portable] data dir: somewhere", file=sys.stderr)
print(f"Sharplight: the helper loads the model for the {engine} run", file=sys.stderr)
if not here:
    print("error: load_model failed: Model not available", file=sys.stderr)
    sys.exit(1)
if fault == "hang":
    time.sleep(60)
if fault == "exit-1":
    print("error: transcribe failed: the engine gave up", file=sys.stderr)
    sys.exit(1)
if fault == "no-json":
    print("model=x engine=worker")
    sys.exit(0)
if "--stream-file" in args:
    spoken = "${SPOKEN}"
    print(json.dumps({
        "model": args[args.index("--model") + 1],
        "language": "auto",
        "engine": "worker" if fault == "stream-fallback" else engine,
        "streamed_by": [None if fault == "stream-none" else engine],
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
    "engine": "worker" if fault == "fallback" else engine,
    "audio_secs": 11.0,
    "load_ms": 1200,
    "transcribe_ms": [2500],
    "best_ms": 2500,
    "rtf": 4.4,
    "text": "Thank you for watching." if fault == "wrong-text" else "${SPOKEN}",
    "language": "en",
    "language_source": "settings",
    "cut_short": "repetition" if fault == "cut-short" else None,
}
print(json.dumps(result))
`;

type Run = {
  code: number | null;
  out: string;
  calls: { args: string[]; wrapped: string; model_here: boolean }[];
  report: any;
  modelsDir: string;
  ms: number;
};

type Setup = {
  /** `<engine>:<fault>` for the stand-in. */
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
  const started = Date.now();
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
    ms: Date.now() - started,
  };
}

const flat = (usual: Record<string, string>) =>
  Object.entries(usual).flatMap(([name, value]) => [name, value]);
const transcriptions = (run: Run) =>
  run.calls.filter((call) => call.args.includes("--transcribe-file"));
const streams = (run: Run) =>
  run.calls.filter((call) => call.args.includes("--stream-file"));

const tests: [string, () => void][] = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("both engines recognize: exit 0, and the report gives each engine's own answer", () => {
  const run = check();
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(Object.keys(run.report.engines), ["worker", "sharplight"]);
  for (const engine of ["worker", "sharplight"]) {
    const result = run.report.engines[engine];
    assert.equal(result.ok, true);
    assert.equal(result.engine, engine);
    assert.equal(result.text, SPOKEN);
    assert.equal(result.word_error, 0);
    assert.equal(result.load_ms, 1200);
    assert.equal(result.best_ms, 2500);
    assert.equal(result.backend, "cpu");
  }
  assert.equal(run.report.label, "the stand-in");
  assert.equal(run.report.model_id, MODEL_ID);
  assert.match(run.out, /worker.*recognized/);
  assert.match(run.out, /sharplight.*recognized/);
});

test("it asks the app as a script would: the models' list first, then one run per engine", () => {
  const run = check();
  assert.equal(run.calls.length, 3, run.out);
  assert.deepEqual(run.calls[0].args, ["--list-models", "--json"]);
  const wav = run.calls[1].args[1];
  assert.match(wav, /jfk\.wav$/);
  assert.deepEqual(run.calls[1].args, [
    "--transcribe-file",
    wav,
    "--model",
    MODEL_ID,
    "--engine",
    "worker",
    "--json",
  ]);
  assert.deepEqual(run.calls[2].args.slice(4), [
    "--engine",
    "sharplight",
    "--json",
  ]);
});

test("the model file is in the app's models folder for the runs and gone afterwards", () => {
  const run = check();
  assert.equal(run.calls.length, 3, run.out);
  assert.deepEqual(
    run.calls.map((call) => call.model_here),
    [true, true, true],
  );
  assert.deepEqual(readdirSync(run.modelsDir), []);
});

test("a model file that was there before stays, with its content", () => {
  const run = check({ modelAlreadyThere: true });
  assert.equal(run.code, 0, run.out);
  assert.equal(run.calls.length, 3);
  assert.equal(
    readFileSync(join(run.modelsDir, MODEL_FILE), "utf8"),
    "the model, from before",
  );
});

test("Sharplight asked and the worker answered: fails, says so, and the worker's own run still counts", () => {
  const run = check({ fault: "sharplight:fallback" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.worker.ok, true);
  assert.equal(run.report.engines.sharplight.ok, false);
  assert.equal(run.report.engines.sharplight.engine, "worker");
  assert.match(run.out, /asked for sharplight.*worker/i);
  // What the app wrote to its log says why; the check shows its end.
  assert.match(run.out, /the helper loads the model for the sharplight run/);
});

test("other words than the spoken ones fail", () => {
  const run = check({ fault: "worker:wrong-text" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.worker.ok, false);
  assert.ok(run.report.engines.worker.word_error > 0.25);
  assert.equal(run.report.engines.sharplight.ok, true);
});

test("a text the model cut short fails", () => {
  const run = check({ fault: "sharplight:cut-short" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.sharplight.ok, false);
  assert.match(run.out, /cut short.*repetition/i);
});

test("a run the app ends with an error fails and shows the end of its log", () => {
  const run = check({ fault: "worker:exit-1" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.worker.ok, false);
  assert.equal(run.report.engines.worker.exit_code, 1);
  assert.match(run.out, /transcribe failed: the engine gave up/);
  assert.equal(transcriptions(run).length, 2);
});

test("a run without a result in JSON fails", () => {
  const run = check({ fault: "sharplight:no-json" });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.sharplight.ok, false);
  assert.match(run.out, /no result/i);
});

test("an app that doesn't see the model fails before any run and names the folder", () => {
  const run = check({ appLooksElsewhere: true });
  assert.equal(run.code, 1, run.out);
  assert.equal(transcriptions(run).length, 0);
  assert.ok(run.out.includes(run.modelsDir), run.out);
  assert.deepEqual(readdirSync(run.modelsDir), []);
});

test("an app that gives no answer is stopped at the time limit", () => {
  const run = check({
    fault: "worker:hang",
    args: (usual) => [...flat(usual), "--timeout", "2"],
  });
  assert.equal(run.code, 1, run.out);
  assert.ok(run.ms < 30_000, `took ${run.ms} ms`);
  assert.match(run.out, /no answer within 2 s/);
  assert.equal(run.report.engines.sharplight.ok, true);
});

test("only the engines named run", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--engines", "worker"],
  });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(Object.keys(run.report.engines), ["worker"]);
  assert.equal(transcriptions(run).length, 1);
});

test("without --stream no recording is streamed", () => {
  const run = check();
  assert.equal(streams(run).length, 0);
  assert.equal(run.report.streams, undefined);
});

test("with --stream every engine streams the recording too, after its run", () => {
  const run = check({ args: (usual) => [...flat(usual), "--stream"] });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(
    run.calls.slice(1).map((call) => [call.args[0], call.args[5]]),
    [
      ["--transcribe-file", "worker"],
      ["--stream-file", "worker"],
      ["--transcribe-file", "sharplight"],
      ["--stream-file", "sharplight"],
    ],
  );
  for (const engine of ["worker", "sharplight"]) {
    const result = run.report.streams[engine];
    assert.equal(result.ok, true);
    assert.deepEqual(result.streamed_by, [engine]);
    assert.equal(result.after_last_frame_ms, 60);
    assert.deepEqual(result.first_text_after_audio_s, [2.1]);
    assert.equal(result.word_error, 0);
  }
  assert.match(run.out, /sharplight, its stream.*60 ms after the last frame/);
});

test("a stream that wrote no text of its own fails, although the text is right", () => {
  const run = check({
    fault: "sharplight:stream-none",
    args: (usual) => [...flat(usual), "--stream"],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.sharplight.ok, true);
  assert.equal(run.report.streams.sharplight.ok, false);
  assert.equal(run.report.streams.worker.ok, true);
  assert.match(run.out, /no stream of sharplight's wrote the text/);
});

test("a stream with other words or on another engine fails", () => {
  for (const fault of ["stream-wrong-text", "stream-fallback"]) {
    const run = check({
      fault: `sharplight:${fault}`,
      args: (usual) => [...flat(usual), "--stream"],
    });
    assert.equal(run.code, 1, run.out);
    assert.equal(run.report.engines.sharplight.ok, true);
    assert.equal(run.report.streams.sharplight.ok, false);
  }
});

test("--repeat has the app transcribe the recording that often; a stream runs once", () => {
  const run = check({
    args: (usual) => [...flat(usual), "--repeat", "3", "--stream"],
  });
  assert.equal(run.code, 0, run.out);
  for (const call of transcriptions(run)) {
    assert.deepEqual(call.args.slice(-2), ["--repeat", "3"]);
  }
  for (const call of streams(run)) {
    assert.ok(!call.args.includes("--repeat"), call.args.join(" "));
  }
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
  assert.equal(run.report.engines.worker.ok, true);
  assert.equal(run.report.engines.sharplight.ok, true);
});

test("a failed run shows the end of the app's log also where it comes with the standard output", () => {
  const run = check({
    fault: "sharplight:fallback",
    args: (usual) => [...flat(usual), "--run-with", MERGED],
  });
  assert.equal(run.code, 1, run.out);
  assert.equal(run.report.engines.worker.ok, true);
  assert.match(run.out, /the helper loads the model for the sharplight run/);
});

test("an app that lists no models shows what it wrote instead", () => {
  const run = check({ fault: "list:garbage" });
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
    ["yes", "yes", "yes"],
  );
});

test("bad input ends with 2 and never starts the app", () => {
  const missing = (name: string) => (usual: Record<string, string>) =>
    flat({ ...usual, [name]: join(scratch, "no-such-file") });
  for (const args of [
    missing("--wav"),
    missing("--model-file"),
    missing("--app"),
    (usual: Record<string, string>) => [...flat(usual), "--engines", "gpu"],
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
