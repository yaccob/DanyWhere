// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/live-host-whisper-memory.test.ts
//
// scripts/ci/live-host-whisper-memory.py with a stand-in for the speech
// helper, and its readers of vmmap and ioreg with outputs written here.
// Nothing is loaded or measured: away from a Mac every reading is missing,
// and the script says it has nothing to propose.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SCRIPT = join(import.meta.dir, "live-host-whisper-memory.py");

const FAKE_HELPER = `#!/usr/bin/env python3
import json, os, struct, sys

def say(event, **fields):
    print(json.dumps({"event": event, **fields}), flush=True)

if sys.argv[1:] == ["--info"]:
    say("info", protocol=1, sharplight="9.9.9-test", devices=[])
    sys.exit(0)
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
        note["samples"] = (len(payload) - 4 - length) // 4
    with open(os.environ["FAKE_CALLS"], "a") as calls:
        calls.write(json.dumps(note) + "\\n")
    if tag == "L":
        say("loaded", sharplight="9.9.9-test", provider=os.environ.get("FAKE_PROVIDER", "metal"), device="the stand-in")
    elif os.environ.get("FAKE_FAULT") == "dies":
        sys.exit(1)
    else:
        say("transcript", run=note["asked"]["run"], text="the weekly report", ms=3.5)
`;

const scratch = mkdtempSync(join(tmpdir(), "live-host-whisper-memory-"));
let runs = 0;

function measure(env: Record<string, string> = {}, args: string[] = []) {
  const dir = join(scratch, `run-${++runs}`);
  spawnSync("mkdir", ["-p", dir]);
  writeFileSync(join(dir, "helper"), FAKE_HELPER);
  chmodSync(join(dir, "helper"), 0o755);
  writeFileSync(join(dir, "whisper-large-v3-turbo-Q8_0.gguf"), "the model");
  const calls = join(dir, "calls.jsonl");
  const report = join(dir, "report.json");
  const done = spawnSync(
    "python3",
    [
      SCRIPT,
      "--helper",
      join(dir, "helper"),
      "--model",
      join(dir, "whisper-large-v3-turbo-Q8_0.gguf"),
      "--lengths",
      "0.5,1.25",
      "--repeat",
      "2",
      "--synthetic",
      "--report",
      report,
      ...args,
    ],
    { env: { ...process.env, FAKE_CALLS: calls, ...env }, encoding: "utf8" },
  );
  const read = (path: string) => {
    try {
      return readFileSync(path, "utf8");
    } catch {
      return "";
    }
  };
  return {
    code: done.status,
    out: String(done.stdout) + String(done.stderr),
    calls: read(calls)
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line)),
    report: read(report) ? JSON.parse(read(report)) : null,
  };
}

/** Runs Python with the script imported as `m`. */
function python(code: string): string {
  const done = spawnSync(
    "python3",
    [
      "-c",
      `import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("m", ${JSON.stringify(SCRIPT)})
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
${code}`,
    ],
    { encoding: "utf8" },
  );
  assert.equal(done.status, 0, String(done.stderr));
  return String(done.stdout).trim();
}

try {
  // Two passes in processes of their own, each lengths' runs as often as asked,
  // the word lists in the second alone; the load as the app's for whole
  // recordings.
  {
    const { code, out, calls, report } = measure();
    const loads = calls.filter((call) => call.tag === "L");
    const asked = calls.filter((call) => call.tag === "R");
    assert.equal(loads.length, 2, out);
    for (const load of loads) {
      assert.equal(load.asked.live, false);
      assert.equal(load.asked.provider, "auto");
      assert.match(load.asked.model, /whisper-large-v3-turbo-Q8_0\.gguf$/);
    }
    assert.equal(asked.length, 8, out);
    assert.deepEqual(
      asked.map((call) => call.samples),
      [8000, 8000, 20000, 20000, 8000, 8000, 20000, 20000],
    );
    assert.deepEqual(
      asked.map((call) => call.asked.run),
      [1, 2, 3, 4, 1, 2, 3, 4],
    );
    for (const call of asked) {
      assert.equal(call.asked.language, "en");
      assert.equal(call.asked.retry, true);
    }
    assert.equal(
      asked.slice(0, 4).every((call) => !("vocabulary" in call.asked)),
      true,
    );
    assert.equal(
      asked.slice(4).every((call) => call.asked.vocabulary.length === 20),
      true,
    );

    // Away from a Mac nothing is measured, and nothing is proposed.
    if (process.platform !== "darwin") {
      assert.equal(code, 1, out);
      assert.match(out, /RESULT nothing to propose \(no GPU number measured\)/);
      assert.equal(report.proposal, null);
    }
    assert.equal(report.helper.sharplight, "9.9.9-test");
    assert.equal(report.audio, "synthetic");
    assert.deepEqual(report.lengths_s, [0.5, 1.25]);
    assert.deepEqual(
      report.passes.map((one: any) => [
        one.pass,
        one.runs.length,
        one.snapshots.length,
      ]),
      [
        ["without word lists", 4, 3],
        ["with word lists", 4, 3],
      ],
    );
    assert.deepEqual(
      report.passes[0].snapshots.map((snap: any) => snap.stage),
      ["before the load", "after the load", "after the runs"],
    );
  }

  // A model the helper put on the CPU is no measurement of the GPU.
  {
    const { code, out } = measure({ FAKE_PROVIDER: "cpu" });
    assert.equal(code, 1, out);
    assert.match(out, /not on the GPU/);
  }

  // A helper that ends during a run fails the pass, and says so.
  {
    const { code, out, report } = measure({ FAKE_FAULT: "dies" });
    assert.equal(code, 1, out);
    assert.match(out, /failed: without word lists, with word lists/);
    assert.equal(typeof report.passes[0].error, "string");
  }

  // Bad input.
  {
    const { code } = measure({}, ["--lengths", "600"]);
    assert.equal(code, 2);
  }

  // vmmap's sizes, its table of region types and the regions of a file.
  {
    const summary = `Process:         danywhere-live-host [4242]

                                VIRTUAL RESIDENT    DIRTY  SWAPPED VOLATILE   NONVOL    EMPTY   REGION
REGION TYPE                        SIZE     SIZE     SIZE     SIZE     SIZE     SIZE     SIZE    COUNT (non-coalesced)
===========                     ======= ========    =====  ======= ========   ======    =====  =======
Activity Tracing                   256K      32K      32K       0K       0K      32K       0K        1
IOAccelerator                     1.5G   512.0M   512.0M       0K       0K       0K       0K       30
IOAccelerator (graphics)          64.0M    16.0M    16.0M     1.0M       0K       0K       0K        2
mapped file                      900.0M   845.5M       0K       0K       0K       0K       0K        3
TOTAL                              2.4G     1.3G   528.0M     1.0M       0K      32K       0K       36

                                 VIRTUAL   RESIDENT      DIRTY    SWAPPED ALLOCATION      BYTES DIRTY+SWAP          REGION
MALLOC ZONE                         SIZE       SIZE       SIZE       SIZE      COUNT  ALLOCATED  FRAG SIZE  % FRAG   COUNT
===========                      =======  =========  =========  =========  =========  =========  =========  ======  ======
DefaultMallocZone_0x100           128.0M      20.0M      20.0M         0K       1000      10.0M      10.0M     50%      10
`;
    const full = `mapped file                 10a000000-13f000000    [845.5M 800.0M     0K     0K] r--/r-- SM=COW          /Users/me/models/whisper-large-v3-turbo-Q8_0.gguf
mapped file                 140000000-140100000    [  1.0M   1.0M     0K     0K] r--/r-- SM=COW          /Users/me/models/other.gguf
IOAccelerator               150000000-160000000    [256.0M 256.0M 256.0M     0K] rw-/rw- SM=SHM
`;
    const ioreg = `+-o AGXAcceleratorG14X  <class AGXAcceleratorG14X>
    {
      "PerformanceStatistics" = {"In use system memory (driver)"=999,"Alloc system memory"=7777,"In use system memory"=123456789,"Device Utilization %"=3}
    }
`;
    const got = JSON.parse(
      python(`summary, full, ioreg = json.loads(sys.stdin.read()) if False else (${JSON.stringify(summary)}, ${JSON.stringify(full)}, ${JSON.stringify(ioreg)})
regions = m.vmmap_regions(summary)
print(json.dumps({
  "sizes": [m.size_of(v) for v in ("0K", "256K", "845.5M", "1.5G", "512")],
  "types": sorted(regions),
  "accelerator": m.accelerator_bytes(regions),
  "file": m.file_resident(full, "/Users/me/models/whisper-large-v3-turbo-Q8_0.gguf"),
  "gpu": m.gpu_in_use(ioreg),
  "no_gpu": m.gpu_in_use("nothing"),
}))`),
    );
    const M = 1 << 20;
    assert.deepEqual(got.sizes, [
      0,
      256 << 10,
      Math.round(845.5 * M),
      1.5 * 1024 * M,
      512,
    ]);
    assert.deepEqual(got.types, [
      "Activity Tracing",
      "IOAccelerator",
      "IOAccelerator (graphics)",
      "mapped file",
    ]);
    assert.deepEqual(got.accelerator, {
      virtual: 1.5 * 1024 * M + 64 * M,
      resident: 528 * M,
      dirty: 528 * M,
      swapped: 1 * M,
    });
    assert.equal(got.file, 800 * M);
    assert.equal(got.gpu, 123456789);
    assert.equal(got.no_gpu, null);
  }

  // The three figures of a pass and the proposal: the larger of the regions'
  // and the driver's peak, whole MiB, the footprint's only shown.
  {
    const got = JSON.parse(
      python(`M = 1 << 20
def snap(stage, foot, accel, file_bytes, gpu, lifetime=None):
    return {"stage": stage, "footprint": foot, "footprint_lifetime_max": lifetime,
            "accelerator": None if accel is None else {"resident": accel}, "model_file_resident": file_bytes, "gpu_in_use": gpu}
one = {"pass": "without word lists",
       "snapshots": [snap("before the load", 50 * M, 0, None, 1000 * M), snap("after the load", 700 * M, 400 * M, 845 * M, 2200 * M),
                     snap("after the runs", 650 * M, 400 * M, None, 2210 * M, lifetime=1900 * M)],
       "runs": [{"peak": {"footprint": 1800 * M, "accelerator_resident": 600 * M, "gpu_in_use": 2500 * M}, "after": snap("after run 1", 700 * M, 450 * M, None, 2205 * M)}]}
two = json.loads(json.dumps(one)); two["pass"] = "with word lists"; two["runs"][0]["peak"]["gpu_in_use"] = 2500 * M + 5
print(json.dumps({"figures": m.figures(one), "proposal": m.proposal([one, two]), "missing": m.figures({"pass": "x", "snapshots": [], "runs": []})}))`),
    );
    const M = 1 << 20;
    assert.deepEqual(got.figures, {
      file_counted: true,
      regions: 600 * M + 845 * M,
      driver: 1500 * M,
      footprint: 1900 * M - 50 * M + 845 * M,
    });
    assert.deepEqual(got.proposal, {
      bytes: 1501 * M,
      source: "driver",
      pass: "with word lists",
    });
    assert.deepEqual(got.missing, {
      file_counted: false,
      regions: null,
      driver: null,
      footprint: null,
    });
  }

  // The model file counts only where the driver shows its pages: on the M6
  // (2026-12-18) the driver grew by what the IOAccelerator regions held, not
  // by them and the file, so the helper had copied the weights into Metal's
  // buffers and the file's resident pages were only what reading it left.
  // These are that run's numbers after the load and at the runs' highest.
  {
    const got = JSON.parse(
      python(`def snap(stage, foot, accel, file_bytes, gpu):
    return {"stage": stage, "footprint": foot, "footprint_lifetime_max": foot,
            "accelerator": None if accel is None else {"resident": accel}, "model_file_resident": file_bytes, "gpu_in_use": gpu}
one = {"pass": "without word lists",
       "snapshots": [snap("before the load", 9454168, 0, 0, 17317888), snap("after the load", 2461470056, 1181328998, 886361293, 1215627264),
                     snap("after the runs", 2004438376, 1181328998, 886361293, 1191018496)],
       "runs": [{"peak": {"footprint": 2027244904, "accelerator_resident": 1181328998, "gpu_in_use": 1303232512},
                 "after": snap("after run 7", 1975422288, 1181328998, None, 1303232512)}]}
no_driver = json.loads(json.dumps(one))
for s in no_driver["snapshots"] + [no_driver["runs"][0]["after"]]:
    s["gpu_in_use"] = None
no_driver["runs"][0]["peak"]["gpu_in_use"] = None
print(json.dumps({"figures": m.figures(one), "proposal": m.proposal([one]), "no_driver": m.figures(no_driver)}))`),
    );
    const M = 1 << 20;
    assert.deepEqual(got.figures, {
      file_counted: false,
      regions: 1181328998,
      driver: 1303232512 - 17317888,
      footprint: 2461470056 - 9454168,
    });
    assert.deepEqual(got.proposal, {
      bytes: 1227 * M,
      source: "driver",
      pass: "without word lists",
    });
    // Without the driver's count there is no sign of the file's pages on
    // the GPU, so the file isn't added.
    assert.equal(got.no_driver.file_counted, false);
    assert.equal(got.no_driver.regions, 1181328998);
  }

  console.log("live-host-whisper-memory: all checks passed");
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
