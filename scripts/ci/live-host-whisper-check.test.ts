// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/live-host-whisper-check.test.ts
//
// scripts/ci/live-host-whisper-check.py with a stand-in for the speech helper
// and a small archive in place of the dataset's. Nothing is downloaded,
// loaded or recognized.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const SCRIPT = join(import.meta.dir, "live-host-whisper-check.py");
const CLIPS = join(import.meta.dir, "live-host-whisper-clips.json");

const ENGLISH = "The hot chocolate is up to Belgian standards.";
const JAPANESE = "失礼な人が多いと言われています";

/** The stand-in writes the texts of `FAKE_TEXTS`, one per run, and notes what
 * it was asked. `FAKE_FAULT`: "load" refuses the model, "dies" ends at the
 * first run. */
const FAKE_HELPER = `#!/usr/bin/env python3
import json, os, struct, sys

def say(event, **fields):
    print(json.dumps({"event": event, **fields}), flush=True)

texts = json.loads(os.environ["FAKE_TEXTS"])
fault = os.environ.get("FAKE_FAULT", "")
say("hello", protocol=1)
while True:
    header = sys.stdin.buffer.read(5)
    if len(header) < 5:
        sys.exit(0)
    tag, size = header[:1].decode(), struct.unpack("<i", header[1:])[0]
    payload = sys.stdin.buffer.read(size)
    note = {"tag": tag}
    if tag == "L":
        note["asked"] = json.loads(payload)
    if tag == "R":
        length = struct.unpack("<i", payload[:4])[0]
        note["asked"] = json.loads(payload[4:4 + length])
        samples = payload[4 + length:]
        note["samples"] = list(struct.unpack(f"<{len(samples) // 4}f", samples))
    with open(os.environ["FAKE_CALLS"], "a") as calls:
        calls.write(json.dumps(note) + "\\n")
    if tag == "L" and fault == "load":
        say("error", request="L", message="no provider loads the model")
    elif tag == "L":
        say("loaded", sharplight="1.2.3", provider=os.environ.get("FAKE_PROVIDER", "cpu"), device="the stand-in",
            prepare_ms=float(os.environ.get("FAKE_PREPARE_MS", "1")))
    elif fault == "dies":
        sys.exit(1)
    else:
        say("transcript", run=note["asked"]["run"], text=texts[note["asked"]["run"] - 1], ms=12.5)
`;

/** A 16 kHz mono WAV of 32-bit floats, as the dataset keeps them, and the
 * checksum of the same samples as 16-bit PCM. */
function floatWav(values: number[]): { wav: Buffer; sha256: string } {
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + 4 * values.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(3, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(16_000, 24);
  head.writeUInt32LE(64_000, 28);
  head.writeUInt16LE(4, 32);
  head.writeUInt16LE(32, 34);
  head.write("data", 36);
  head.writeUInt32LE(4 * values.length, 40);
  const floats = Buffer.alloc(4 * values.length);
  const pcm = Buffer.alloc(2 * values.length);
  values.forEach((value, i) => {
    floats.writeFloatLE(value / 32767, 4 * i);
    pcm.writeInt16LE(value, 2 * i);
  });
  return {
    wav: Buffer.concat([head, floats]),
    sha256: createHash("sha256").update(pcm).digest("hex"),
  };
}

const scratch = mkdtempSync(join(tmpdir(), "live-host-whisper-check-"));
let runs = 0;

type Setup = {
  texts?: string[];
  fault?: string;
  /** How long the stand-in says it took to get the model ready, and on what it
   * says it loaded it; its runs take 12.5 ms. */
  prepareMs?: number;
  provider?: string;
  /** Change the list before the check reads it. */
  list?: (list: any) => void;
  args?: string[];
  /** Run in the folder of an earlier run, whose recordings are there. */
  again?: string;
  /** The model's file name; "model.gguf" is none of the catalog's. */
  model?: string;
};

function check(setup: Setup = {}) {
  const dir = setup.again ?? join(scratch, `run-${++runs}`);
  const archive = join(dir, "data", "aa_aa", "audio", "test.tar.gz");
  const first = floatWav([100, -200, 300]);
  const second = floatWav([400, 500]);
  if (!setup.again) {
    mkdirSync(join(dir, "wavs", "test"), { recursive: true });
    mkdirSync(join(dir, "data", "aa_aa", "audio"), { recursive: true });
    writeFileSync(join(dir, "wavs", "test", "1.wav"), first.wav);
    writeFileSync(join(dir, "wavs", "test", "2.wav"), second.wav);
    const packed = spawnSync("tar", [
      "-czf",
      archive,
      "-C",
      join(dir, "wavs"),
      "test/1.wav",
      "test/2.wav",
    ]);
    assert.equal(packed.status, 0, String(packed.stderr));
    writeFileSync(join(dir, "helper"), FAKE_HELPER);
    chmodSync(join(dir, "helper"), 0o755);
    writeFileSync(join(dir, setup.model ?? "model.gguf"), "the model");
  }
  const one = { config: "aa_aa", member: "test/1.wav", sha256: first.sha256 };
  const two = { config: "aa_aa", member: "test/2.wav", sha256: second.sha256 };
  const about = { setting: "A_SWITCH=0", fault: "a passage is missing" };
  const list = {
    source: `${pathToFileURL(dir).href}/data/{config}/audio/test.tar.gz`,
    clips: [
      {
        id: "en",
        language: "en",
        ...about,
        utterances: [one, two],
        pause_s: 2 / 16_000,
        text: ENGLISH,
      },
      { id: "ja", language: "ja", ...about, utterances: [two], text: JAPANESE },
    ],
  };
  setup.list?.(list);
  writeFileSync(join(dir, "list.json"), JSON.stringify(list));
  const callsFile = join(dir, "calls.jsonl");
  rmSync(callsFile, { force: true });
  const done = spawnSync(
    "python3",
    [
      SCRIPT,
      ...["--clips", join(dir, "clips"), "--list", join(dir, "list.json")],
      ...(setup.args ?? [
        ...["--helper", join(dir, "helper")],
        ...["--model", join(dir, setup.model ?? "model.gguf")],
        ...["--provider", "cpu"],
        ...["--work", join(dir, "work"), "--report", join(dir, "report.json")],
      ]),
    ],
    {
      encoding: "utf8",
      env: {
        ...process.env,
        PYTHONUTF8: "1",
        FAKE_TEXTS: JSON.stringify(setup.texts ?? [ENGLISH, JAPANESE]),
        FAKE_FAULT: setup.fault ?? "",
        FAKE_CALLS: callsFile,
        FAKE_PREPARE_MS: String(setup.prepareMs ?? 1),
        FAKE_PROVIDER: setup.provider ?? "cpu",
      },
    },
  );
  return {
    dir,
    archive,
    code: done.status,
    out: `${done.stdout}\n${done.stderr}`,
    calls: existsSync(callsFile)
      ? readFileSync(callsFile, "utf8")
          .split("\n")
          .filter(Boolean)
          .map((line) => JSON.parse(line))
      : [],
    report: existsSync(join(dir, "report.json"))
      ? JSON.parse(readFileSync(join(dir, "report.json"), "utf8"))
      : null,
  };
}

const tests: [string, () => void][] = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

test("every recording whole: exit 0, and the report has the texts", () => {
  const run = check();
  assert.equal(run.code, 0, run.out);
  assert.match(run.out, /RESULT 2 of 2 recordings whole on cpu/);
  assert.deepEqual(
    run.report.clips.map((clip: any) => [clip.id, clip.passed, clip.text]),
    [
      ["en", true, ENGLISH],
      ["ja", true, JAPANESE],
    ],
  );
});

test("the helper is asked as the app asks it, and hears the recordings with the pause between them", () => {
  const run = check();
  const [load, english, japanese] = run.calls;
  assert.deepEqual(load.asked, {
    model: join(run.dir, "model.gguf"),
    provider: "cpu",
    live: false,
  });
  assert.deepEqual(english.asked, { run: 1, language: "en", retry: true });
  assert.deepEqual(
    english.samples.map((value: number) => value * 32768),
    [100, -200, 300, 0, 0, 400, 500],
  );
  assert.deepEqual(japanese.asked, { run: 2, language: "ja", retry: true });
  assert.equal(japanese.samples.length, 2);
});

test("a passage missing fails, and says what is missing and which setting it needs", () => {
  const run = check({ texts: ["The hot chocolate.", JAPANESE] });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /FAILED en/);
  assert.match(run.out, /missing: is up to belgian standards/);
  assert.match(run.out, /A_SWITCH=0/);
  assert.match(run.out, /RESULT 1 of 2/);
});

test("an empty text fails", () => {
  assert.equal(check({ texts: [".", JAPANESE] }).code, 1);
  assert.equal(check({ texts: [ENGLISH, ""] }).code, 1);
});

test("a sentence added at the end fails, in words and in characters", () => {
  const english = check({ texts: [`${ENGLISH} Thank you.`, JAPANESE] });
  assert.equal(english.code, 1, english.out);
  assert.match(english.out, /added at the end: thank you/);
  const japanese = check({
    texts: [ENGLISH, `${JAPANESE}ご視聴ありがとうございました`],
  });
  assert.equal(japanese.code, 1, japanese.out);
  assert.match(japanese.out, /added at the end: ご視聴ありがとうございました/);
});

test("another spelling of a word passes, the last one too", () => {
  const run = check({
    texts: [
      "the hot chocolate is up to Belgium standard",
      "失礼な人が多いと言われてます。",
    ],
  });
  assert.equal(run.code, 0, run.out);
});

test("a model the helper doesn't load and a helper that ends fail, with the reason", () => {
  const refused = check({ fault: "load" });
  assert.equal(refused.code, 1, refused.out);
  assert.match(refused.out, /no provider loads the model/);
  const ended = check({ fault: "dies" });
  assert.equal(ended.code, 1, ended.out);
  assert.match(ended.report.error, /ended/);
  assert.match(ended.out, /RESULT 0 of 2/);
});

test("a load on the processor that takes as long as a run fails, and on a graphics card it doesn't", () => {
  const slow = check({ prepareMs: 12 });
  assert.equal(slow.code, 1, slow.out);
  assert.match(slow.out, /FAILED the load: 12\.0 ms .* 12\.5 ms/);
  assert.match(slow.out, /RESULT 2 of 2 .*, the load too slow/);
  assert.equal(slow.report.load_passed, false);
  const card = check({ prepareMs: 5000, provider: "metal" });
  assert.equal(card.code, 0, card.out);
  assert.equal(card.report.load_passed, undefined);
});

test("a recording with word lists is sent with them, as often as it says, and judged by a passage of its own length", () => {
  const long = (list: any) =>
    Object.assign(list.clips[0], {
      vocabulary: ["DanyWhere", "Kubernetes"],
      times: 2,
      passage: 6,
      text: `${ENGLISH} ${ENGLISH}`,
    });
  const run = check({ list: long, texts: [`${ENGLISH} ${ENGLISH}`, JAPANESE] });
  assert.equal(run.code, 0, run.out);
  const [, english, japanese] = run.calls;
  assert.deepEqual(english.asked, {
    run: 1,
    language: "en",
    retry: true,
    vocabulary: ["DanyWhere", "Kubernetes"],
  });
  // The whole recording twice, with its pause between the two as well.
  assert.deepEqual(
    english.samples.map((value: number) => value * 32768),
    [100, -200, 300, 0, 0, 400, 500, 0, 0, 100, -200, 300, 0, 0, 400, 500],
  );
  assert.equal(japanese.asked.vocabulary, undefined);
  // Four words of the second sentence are missing: not yet a passage here.
  const short = check({
    list: long,
    texts: [`${ENGLISH} The hot chocolate is standards.`, JAPANESE],
  });
  assert.equal(short.code, 0, short.out);
  const lost = check({ list: long, texts: [ENGLISH, JAPANESE] });
  assert.equal(lost.code, 1, lost.out);
});

test("word lists written in the place of speech fail", () => {
  const run = check({
    list: (list) =>
      Object.assign(list.clips[0], {
        vocabulary: ["DanyWhere", "Kubernetes"],
        text: `${ENGLISH} Fruit juices are pricey but excellent.`,
      }),
    texts: [`${ENGLISH} DanyWhere, Kubernetes excellent.`, JAPANESE],
  });
  assert.equal(run.code, 1, run.out);
  assert.match(run.out, /the word lists stand in the text: danywhere/);
});

test("a recording that names models is heard by them alone", () => {
  const named = (list: any) =>
    Object.assign(list.clips[0], { models: ["whisper-small"] });
  const small = check({
    list: named,
    model: "whisper-small-Q8_0.gguf",
  });
  assert.equal(small.code, 0, small.out);
  assert.match(small.out, /RESULT 2 of 2 recordings whole/);
  const other = check({
    list: named,
    model: "whisper-large-v3-turbo-Q8_0.gguf",
    texts: [JAPANESE],
  });
  assert.equal(other.code, 0, other.out);
  assert.match(other.out, /RESULT 1 of 1 recordings whole/);
  // Nothing to hear says nothing: that is no pass.
  const none = check({
    list: (list) =>
      list.clips.forEach((clip: any) => (clip.models = ["whisper-small"])),
    model: "whisper-large-v3-turbo-Q8_0.gguf",
  });
  assert.equal(none.code, 2, none.out);
});

test("recordings that are there are not fetched again", () => {
  const run = check();
  rmSync(run.archive);
  const again = check({ again: run.dir });
  assert.equal(again.code, 0, again.out);
});

test("a recording with another checksum, and one that isn't in the archive, stop the check", () => {
  const other = check({
    list: (list) => (list.clips[1].utterances[0].sha256 = "0".repeat(64)),
  });
  assert.equal(other.code, 1, other.out);
  assert.match(other.out, /checksum/);
  assert.deepEqual(other.calls, []);
  const gone = check({
    list: (list) => (list.clips[1].utterances[0].member = "test/3.wav"),
  });
  assert.equal(gone.code, 1, gone.out);
  assert.match(gone.out, /not in the archive: test\/3\.wav/);
});

test("--fetch-only brings the recordings and starts no helper", () => {
  const run = check({ args: ["--fetch-only"] });
  assert.equal(run.code, 0, run.out);
  assert.ok(existsSync(join(run.dir, "clips", "aa_aa-1.wav")));
  assert.ok(existsSync(join(run.dir, "clips", "aa_aa-2.wav")));
  assert.deepEqual(run.calls, []);
});

test("no helper or no model is bad input", () => {
  assert.equal(check({ args: [] }).code, 2);
  assert.equal(check({ args: ["--helper", SCRIPT] }).code, 2);
});

test("the pinned list: each of the two switches and the timestamps are guarded, and no recording is in the repository", () => {
  const list = JSON.parse(readFileSync(CLIPS, "utf8"));
  for (const setting of [
    /timestamp tokens/,
    /^SPEECH_COMPACT_SILENCE=0$/,
    /^SPEECH_CONTINUE_END=0$/,
  ])
    assert.ok(list.clips.some((clip: any) => setting.test(clip.setting)));
  // Both Whisper models DanyWhere offers hear a long recording with word
  // lists, and one in which a sentence comes again and again.
  for (const model of ["whisper-small", "whisper-large-v3-turbo"]) {
    const heard = list.clips.filter((clip: any) =>
      clip.models?.includes(model),
    );
    assert.ok(
      heard.some((clip: any) => clip.vocabulary?.length > 0),
      model,
    );
    assert.ok(
      heard.some((clip: any) => clip.times > 1),
      model,
    );
  }
  assert.match(list.source, /\/resolve\/[0-9a-f]{40}\//);
  for (const clip of list.clips)
    for (const utterance of clip.utterances)
      assert.match(utterance.sha256, /^[0-9a-f]{64}$/);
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
    `live-host-whisper-check: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`live-host-whisper-check: all ${tests.length} checks passed`);
