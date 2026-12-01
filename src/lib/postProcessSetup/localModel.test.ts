// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/localModel.test.ts
//
// DanyWhere: the numbers the card of the model on this computer shows (its
// size, the free space, the download's progress and speed), whether there
// is room for the download, and the download's error in plain words (the
// backend sends it as raw text, `managers/model/download.rs`).
import assert from "node:assert/strict";
import type { LocalModelStatus } from "@/bindings";
import {
  bytesLabel,
  downloadProblem,
  hasRoom,
  percentLabel,
  spaceNeeded,
  speedLabel,
} from "./localModel";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

const GiB = 1024 ** 3;
const MiB = 1024 ** 2;
const status = (fields: Partial<LocalModelStatus> = {}): LocalModelStatus => ({
  model_id: "gemma-4-12b",
  name: "Gemma 4 12B",
  size_bytes: 6_975_879_296,
  downloaded: false,
  partial_bytes: 0,
  downloading: false,
  download_id: "local-llm:gemma-4-12b",
  unavailable: null,
  free_disk_bytes: 61 * GiB,
  engine: "llama_server",
  engines: ["llama_server"],
  ...fields,
});

/** The text with the language's non-breaking spaces as plain ones. */
const plain = (text: string) => text.replace(/\s/g, " ");

// ---- sizes, as the Models page names them (GB of 1024³ bytes) -------------
check("the model's size in GB with one decimal", () => {
  assert.equal(bytesLabel(6_975_879_296, "en"), "6.5 GB");
  assert.equal(plain(bytesLabel(6_975_879_296, "de")), "6,5 GB");
});
check("from 10 GB whole gigabytes", () =>
  assert.equal(bytesLabel(61 * GiB, "en"), "61 GB"),
);
check("below 1 GB megabytes", () =>
  assert.equal(bytesLabel(300 * MiB, "en"), "300 MB"),
);
check("the speed in MB/s", () =>
  assert.equal(speedLabel(12.34 * MiB, "en"), "12.3 MB/s"),
);
check("the percentage, whole, as the language writes it", () => {
  assert.equal(percentLabel(42.4, "en"), "42%");
  assert.equal(plain(percentLabel(42.4, "de")), "42 %");
  assert.equal(percentLabel(140, "en"), "100%");
});

// ---- room for the download: what is still missing plus 1 GB ----------------
check("a new download needs its size plus 1 GB", () =>
  assert.equal(spaceNeeded(status()), 6_975_879_296 + GiB),
);
check("a partial download needs only the rest plus 1 GB", () =>
  assert.equal(
    spaceNeeded(status({ partial_bytes: 2 * GiB })),
    6_975_879_296 - 2 * GiB + GiB,
  ),
);
check("61 GB free is room enough", () => assert.equal(hasRoom(status()), true));
check("5 GB free is not", () =>
  assert.equal(hasRoom(status({ free_disk_bytes: 5 * GiB })), false),
);
check("just enough is room enough", () =>
  assert.equal(hasRoom(status({ free_disk_bytes: 6_975_879_296 + GiB })), true),
);
check("one byte less is not", () =>
  assert.equal(
    hasRoom(status({ free_disk_bytes: 6_975_879_296 + GiB - 1 })),
    false,
  ),
);
check("free space unknown: the download may start", () =>
  assert.equal(hasRoom(status({ free_disk_bytes: null })), true),
);

// ---- the download's error in plain words ------------------------------------
const PROBLEMS: [string, string, ReturnType<typeof downloadProblem>][] = [
  [
    "a wrong checksum",
    "Download verification failed for model local-llm:gemma-4-12b: file is corrupt. Please retry.",
    { kind: "corrupt" },
  ],
  [
    "a check that couldn't run",
    "Failed to verify download for model local-llm:gemma-4-12b: Permission denied. Please retry.",
    { kind: "corrupt" },
  ],
  [
    "a stalled transfer",
    "transfer stalled: no data for 30s",
    { kind: "connection" },
  ],
  [
    "no answer from the server",
    "no response within 30s from https://huggingface.co/x",
    { kind: "connection" },
  ],
  [
    "a request that couldn't be sent",
    "error sending request for url (https://huggingface.co/x)",
    { kind: "connection" },
  ],
  [
    "a transfer that ended early",
    "download incomplete: expected 6975879296 bytes, got 1200",
    { kind: "connection" },
  ],
  [
    "an HTTP status",
    "server returned HTTP 404 Not Found",
    { kind: "server", status: 404 },
  ],
  [
    "a range the server can't give",
    "server object ends before the expected size (HTTP 416)",
    { kind: "server", status: 416 },
  ],
  [
    "a full disk",
    "No space left on device (os error 28)",
    { kind: "disk_full" },
  ],
  [
    "anything else, as it is",
    "Gemma 4 12B is already downloading",
    { kind: "other", error: "Gemma 4 12B is already downloading" },
  ],
];
for (const [name, error, expected] of PROBLEMS) {
  check(`error: ${name}`, () =>
    assert.deepEqual(downloadProblem(error), expected),
  );
}

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`postProcessSetup/localModel: all ${total} checks passed`);
