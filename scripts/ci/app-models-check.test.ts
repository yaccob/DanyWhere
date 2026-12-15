// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/app-models-check.test.ts
//
// scripts/ci/app-models-check.py with the real app-transcribe-check.py, a
// small catalog, a mirror that is a folder and a stand-in for the app.
// Nothing is installed, downloaded, loaded or recognized.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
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
import { pathToFileURL } from "node:url";

const ROOT = resolve(import.meta.dir, "../..");
const SCRIPT = join(import.meta.dir, "app-models-check.py");
const SPOKEN = "Ask what you can do for your country.";

/** One second of a 16 kHz mono 16 bit WAV. */
function wavOfOneSecond(): Buffer {
  const data = 32_000;
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(16_000, 24);
  head.writeUInt32LE(32_000, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data, 40);
  return Buffer.concat([head, Buffer.alloc(data, 1)]);
}

/** The stand-in hears the sentence once per two seconds of audio: the short
 * recording has one second, the long one a second of silence after each.
 * `FAKE_FAULT` is `<file name>:<engine>` and makes that run hear nothing. */
const FAKE_APP = `#!/usr/bin/env python3
import json, os, sys, wave

args = sys.argv[1:]
files = sorted(os.listdir(os.environ["FAKE_MODELS_DIR"]))
with open(os.environ["FAKE_CALLS"], "a") as calls:
    calls.write(json.dumps({"args": args, "files": files}) + "\\n")
if "--list-models" in args:
    def known(name):
        stem = name[:-5]
        return stem if stem.startswith("own") else f"org/{stem.split('-Q')[0]}-gguf/{name}"
    print(json.dumps([{"id": known(name), "is_downloaded": True} for name in files]))
    sys.exit(0)
model, engine = args[args.index("--model") + 1], args[args.index("--engine") + 1]
with wave.open(args[1]) as wav:
    seconds = wav.getnframes() / wav.getframerate()
text = " ".join(["${SPOKEN}"] * max(1, int(seconds) // 2))
if os.environ.get("FAKE_FAULT") == f"{model.split('/')[-1]}:{engine}":
    text = ""
result = {"model": model, "engine": engine, "audio_secs": seconds, "load_ms": 700, "text": text}
if "--stream-file" in args:
    result.update(streamed_by=[engine], best_after_last_frame_ms=40, first_text_after_audio_s=[0.5])
else:
    result.update(bound_backend="cpu", best_ms=250, rtf=4.0, cut_short=None)
print(json.dumps(result))
`;

type Run = {
  code: number | null;
  out: string;
  calls: { args: string[]; files: string[] }[];
  reports: string[];
  summary: string;
  dir: string;
};

const scratch = mkdtempSync(join(tmpdir(), "app-models-check-"));
let runs = 0;

const REVISION = "0123456789abcdef0123456789abcdef01234567";
const MODELS = [
  { id: "whole", streaming: false },
  { id: "streaming", streaming: true },
  // One the catalog lists and DanyWhere doesn't offer.
  { id: "own", streaming: false },
];

function check(
  setup: {
    fault?: string;
    /** The mirror's file of this model isn't the one the catalog names. */
    wrongFile?: string;
    args?: Record<string, string>;
  } = {},
): Run {
  const dir = join(scratch, `run-${++runs}`);
  const modelsDir = join(dir, "data", "models");
  mkdirSync(modelsDir, { recursive: true });
  const app = join(dir, "fake-app");
  writeFileSync(app, FAKE_APP);
  chmodSync(app, 0o755);
  const wav = join(dir, "spoken.wav");
  writeFileSync(wav, wavOfOneSecond());
  const catalog = join(dir, "catalog.json");
  const models = MODELS.map(({ id, streaming }) => {
    const content = `the model ${id}`;
    const rounded = `the model ${id}, rounded`;
    const release = join(dir, "mirror", `${id}-${REVISION.slice(0, 12)}`);
    const hub = join(dir, "hub", `org/${id}-gguf`, "resolve", REVISION);
    if (id !== "own") {
      mkdirSync(release, { recursive: true });
      writeFileSync(
        join(release, `${id}.gguf`),
        setup.wrongFile === id ? content.toUpperCase() : content,
      );
    }
    mkdirSync(hub, { recursive: true });
    writeFileSync(join(hub, `${id}-Q4_K_M.gguf`), rounded);
    const sha256 = (text: string) =>
      createHash("sha256").update(text).digest("hex");
    return {
      id,
      repository: `org/${id}-gguf`,
      revision: REVISION,
      capabilities: { streaming },
      quant: "Q8_0",
      files: {
        Q8_0: {
          filename: `${id}.gguf`,
          size: content.length,
          sha256: sha256(content),
        },
        Q4_K_M: {
          filename: `${id}-Q4_K_M.gguf`,
          size: rounded.length,
          sha256: sha256(rounded),
        },
      },
    };
  });
  writeFileSync(catalog, JSON.stringify({ models }));
  const selection = join(dir, "model_selection.toml");
  writeFileSync(
    selection,
    '[[offered]]\nid = "whole"\n\n[[offered]]\nid = "streaming"\n',
  );
  const args = {
    "--app": app,
    "--models-dir": modelsDir,
    "--models": "whole streaming",
    "--wav": wav,
    "--expect": SPOKEN,
    "--work": join(dir, "work"),
    "--reports": join(dir, "reports"),
    "--long-copies": "3",
    "--label": "the stand-in",
    "--summary": join(dir, "summary.md"),
    "--catalog": catalog,
    "--mirror": pathToFileURL(join(dir, "mirror")).href,
    "--hugging-face": pathToFileURL(join(dir, "hub")).href,
    "--selection": selection,
    ...setup.args,
  };
  const callsFile = join(dir, "calls.jsonl");
  const done = spawnSync(
    "python3",
    [SCRIPT, ...Object.entries(args).flatMap(([name, value]) => [name, value])],
    {
      encoding: "utf8",
      env: {
        ...process.env,
        FAKE_FAULT: setup.fault ?? "",
        FAKE_MODELS_DIR: modelsDir,
        FAKE_CALLS: callsFile,
      },
    },
  );
  const read = (file: string) =>
    existsSync(file) ? readFileSync(file, "utf8") : "";
  return {
    code: done.status,
    out: `${done.stdout}\n${done.stderr}`,
    calls: read(callsFile)
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line)),
    reports: existsSync(join(dir, "reports"))
      ? readdirSync(join(dir, "reports")).sort()
      : [],
    summary: read(join(dir, "summary.md")),
    dir,
  };
}

const tests: [string, () => void][] = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("each model runs with both engines, short and long, a streaming one as a stream too", () => {
  const run = check();
  assert.equal(run.code, 0, run.out);
  const ran = run.calls
    .filter((call) => call.args[0] !== "--list-models")
    .map((call) => [
      call.args[3].split("/").pop(),
      call.args[0],
      call.args[1].split("/").pop(),
      call.args[5],
      call.args.includes("--repeat"),
    ]);
  const short = (model: string, engine: string) => [
    `${model}.gguf`,
    "--transcribe-file",
    "spoken.wav",
    engine,
    true,
  ];
  const stream = (engine: string) => [
    "streaming.gguf",
    "--stream-file",
    "spoken.wav",
    engine,
    false,
  ];
  const long = (model: string, engine: string) => [
    `${model}.gguf`,
    "--transcribe-file",
    "long.wav",
    engine,
    false,
  ];
  assert.deepEqual(ran, [
    short("whole", "worker"),
    short("whole", "sharplight"),
    long("whole", "worker"),
    long("whole", "sharplight"),
    short("streaming", "worker"),
    stream("worker"),
    short("streaming", "sharplight"),
    stream("sharplight"),
    long("streaming", "worker"),
    long("streaming", "sharplight"),
  ]);
  assert.deepEqual(run.reports, [
    "streaming-long.json",
    "streaming-short.json",
    "whole-long.json",
    "whole-short.json",
  ]);
});

test("another quantization, and a model that isn't offered, come from Hugging Face under the app's own ids", () => {
  const run = check({
    args: { "--models": "whole@Q4_K_M own@Q4_K_M", "--long-copies": "0" },
  });
  assert.equal(run.code, 0, run.out);
  const ran = run.calls
    .filter((call) => call.args[0] !== "--list-models")
    .map((call) => [call.args[3], call.args[5], call.files]);
  const rounded = "org/whole-gguf/whole-Q4_K_M.gguf";
  assert.deepEqual(ran, [
    [rounded, "worker", ["whole-Q4_K_M.gguf"]],
    [rounded, "sharplight", ["whole-Q4_K_M.gguf"]],
    ["own-Q4_K_M", "worker", ["own-Q4_K_M.gguf"]],
    ["own-Q4_K_M", "sharplight", ["own-Q4_K_M.gguf"]],
  ]);
  assert.deepEqual(run.reports, [
    "own-Q4_K_M-short.json",
    "whole-Q4_K_M-short.json",
  ]);
  assert.match(run.summary, /\| own@Q4_K_M \| short \| sharplight \| ok/);
});

test("one model at a time is on the disk, and none when the check is through", () => {
  const run = check();
  assert.equal(run.code, 0, run.out);
  for (const call of run.calls) assert.equal(call.files.length, 1, run.out);
  assert.deepEqual(readdirSync(join(run.dir, "data", "models")), []);
  assert.deepEqual(readdirSync(join(run.dir, "work")), ["long.wav"]);
});

test("the long recording holds the short one that often, and its words are expected that often", () => {
  const run = check();
  const report = JSON.parse(
    readFileSync(join(run.dir, "reports", "whole-long.json"), "utf8"),
  );
  assert.equal(report.engines.sharplight.audio_secs, 6);
  assert.equal(report.engines.sharplight.word_error, 0);
  assert.equal(report.expected, [SPOKEN, SPOKEN, SPOKEN].join(" "));
});

test("the table has a row per run, on standard output and in the summary", () => {
  const run = check();
  const row =
    /\| streaming \| short, stream \| sharplight \| ok \| .*40 after the last frame/;
  assert.match(run.out, row);
  assert.match(run.summary, row);
  assert.match(
    run.summary,
    /\| whole \| long \| worker \| ok \| cpu \| 700 \| 250 \| 4\.0 \| 0\.0% \|/,
  );
  assert.equal(
    run.summary.split("\n").filter((l) => /\| ok \|/.test(l)).length,
    10,
  );
});

test("without copies there is no long recording", () => {
  const run = check({ args: { "--long-copies": "0" } });
  assert.equal(run.code, 0, run.out);
  assert.deepEqual(run.reports, ["streaming-short.json", "whole-short.json"]);
});

test("a model that fails with one engine fails the check, and the next model still runs", () => {
  const run = check({ fault: "whole.gguf:sharplight" });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /FAILED: whole$/m);
  assert.match(run.out, /1 of 2 models recognized/);
  assert.match(
    run.summary,
    /\| whole \| short \| sharplight \| FAILED: no text/,
  );
  assert.match(run.summary, /\| streaming \| long \| sharplight \| ok/);
});

test("a file that isn't the catalog's never reaches the app", () => {
  const run = check({ wrongFile: "whole" });
  assert.equal(run.code, 1, run.out);
  assert.ok(run.calls.length > 0);
  for (const call of run.calls)
    assert.deepEqual(call.files, ["streaming.gguf"]);
  assert.match(run.out, /the catalog says/);
});

test("bad input ends with 2 and never starts the app", () => {
  for (const args of [
    { "--models": "whole no-such-model" },
    { "--models": "whole@Q2_K" },
    { "--models": " " },
    { "--app": join(scratch, "no-such-app") },
    { "--wav": join(scratch, "no-such.wav") },
    { "--long-copies": "-1" },
  ]) {
    const run = check({ args });
    assert.equal(run.code, 2, run.out);
    assert.equal(run.calls.length, 0);
  }
});

// The workflow hands over catalog ids; the real catalog and the real
// selection have to keep the shape the script reads.
test("the models the workflow checks are offered, and the mirror is named", () => {
  const core = join(ROOT, "src-tauri/crates/danywhere-core/src");
  const catalog = JSON.parse(
    readFileSync(join(core, "catalog/catalog.json"), "utf8"),
  ).models as any[];
  const selection = readFileSync(join(core, "model_selection.toml"), "utf8");
  const workflow = readFileSync(
    join(ROOT, ".github/workflows/live-host-speech-check.yml"),
    "utf8",
  );
  const ids = /app-models:[\s\S]*?default: "([^"]+)"/
    .exec(workflow)?.[1]
    .split(" ");
  assert.ok(ids && ids.length > 0, "the workflow's default models");
  for (const id of ids) {
    const model = catalog.find((one) => one.id === id);
    assert.ok(model, `${id} is in the catalog`);
    assert.ok(selection.includes(`id = "${id}"`), `${id} is offered`);
    assert.equal(typeof model.capabilities.streaming, "boolean");
    assert.match(model.files[model.quant].sha256, /^[0-9a-f]{64}$/);
  }
  assert.match(selection, /^mirror = "https:\/\/[^"]+"$/m);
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
  console.error(`app-models-check: ${failed} of ${tests.length} checks failed`);
  process.exit(1);
}
console.log(`app-models-check: all ${tests.length} checks passed`);
