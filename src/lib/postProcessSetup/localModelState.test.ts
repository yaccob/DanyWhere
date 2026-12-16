// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/postProcessSetup/localModelState.test.ts
//
// DanyWhere: what the model on this computer is doing, decided once from
// the backend's status, the running download and its last error (sidecar
// qa 2026-12-04_0825), the time a download still needs, and the short form
// after a title.
import assert from "node:assert/strict";
import type { LocalModelActivity, LocalModelStatus } from "@/bindings";
import {
  durationLabel,
  localModelShown,
  secondsLeft,
  shortStateKey,
  type LocalModelDownloadView,
} from "./localModelState";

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
const SIZE = 6_975_879_296;
const status = (fields: Partial<LocalModelStatus> = {}): LocalModelStatus => ({
  model_id: "gemma-4-12b",
  name: "Gemma 4 12B",
  size_bytes: SIZE,
  suggested: true,
  downloaded: false,
  partial_bytes: 0,
  downloading: false,
  download_id: "local-llm:gemma-4-12b",
  unavailable: null,
  free_disk_bytes: 61 * GiB,
  activity: { state: "idle" },
  ...fields,
});
const downloaded = (activity: LocalModelActivity) =>
  status({ downloaded: true, activity });
const NO_DOWNLOAD: LocalModelDownloadView = {
  downloading: false,
  verifying: false,
};
const running = (
  percentage: number,
  bytesPerSec: number | null,
): LocalModelDownloadView => ({
  downloading: true,
  verifying: false,
  progress: {
    downloaded: Math.round((SIZE * percentage) / 100),
    total: SIZE,
    percentage,
    bytes_per_sec: bytesPerSec,
  },
});

// --- the state ---------------------------------------------------------

check("can't run here: nothing to show", () =>
  assert.deepEqual(
    localModelShown(
      status({ unavailable: "too_little_memory" }),
      NO_DOWNLOAD,
      null,
    ),
    { kind: "unavailable" },
  ),
);
check("not downloaded, with room", () =>
  assert.deepEqual(localModelShown(status(), NO_DOWNLOAD, null), {
    kind: "not_downloaded",
    partialBytes: 0,
    room: true,
  }),
);
check("not downloaded, without room", () =>
  assert.deepEqual(
    localModelShown(status({ free_disk_bytes: 2 * GiB }), NO_DOWNLOAD, null),
    { kind: "not_downloaded", partialBytes: 0, room: false },
  ),
);
check("interrupted: its bytes", () =>
  assert.deepEqual(
    localModelShown(status({ partial_bytes: 3 * GiB }), NO_DOWNLOAD, null),
    { kind: "not_downloaded", partialBytes: 3 * GiB, room: true },
  ),
);
check("the last download failed: its error", () =>
  assert.deepEqual(localModelShown(status(), NO_DOWNLOAD, "HTTP 503"), {
    kind: "download_failed",
    error: "HTTP 503",
    room: true,
  }),
);
check("downloading: percent, speed and the time left", () =>
  assert.deepEqual(localModelShown(status(), running(25, 50 * MiB), null), {
    kind: "downloading",
    percent: 25,
    bytesPerSec: 50 * MiB,
    secondsLeft: Math.ceil((SIZE - Math.round(SIZE * 0.25)) / (50 * MiB)),
  }),
);
check("downloading before the first progress", () =>
  assert.deepEqual(
    localModelShown(
      status({ downloading: true }),
      { downloading: true, verifying: false },
      null,
    ),
    {
      kind: "downloading",
      percent: null,
      bytesPerSec: null,
      secondsLeft: null,
    },
  ),
);
check("the download is being checked", () =>
  assert.deepEqual(
    localModelShown(
      status(),
      { ...running(100, 50 * MiB), verifying: true },
      null,
    ),
    { kind: "verifying" },
  ),
);
check("downloaded, being prepared", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "preparing" }), NO_DOWNLOAD, null),
    { kind: "preparing" },
  ),
);
check("downloaded, not loaded", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "idle" }), NO_DOWNLOAD, null),
    { kind: "idle" },
  ),
);
check("downloaded, loading", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "loading" }), NO_DOWNLOAD, null),
    { kind: "loading" },
  ),
);
check("downloaded, its helper ending: not loaded, as after the end", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "unloading" }), NO_DOWNLOAD, null),
    { kind: "idle" },
  ),
);
check("downloaded and ready", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "ready" }), NO_DOWNLOAD, null),
    { kind: "ready" },
  ),
);
check("downloaded, couldn't be loaded: the reason", () =>
  assert.deepEqual(
    localModelShown(
      downloaded({ state: "failed", reason: "helper exited" }),
      NO_DOWNLOAD,
      null,
    ),
    { kind: "failed", reason: "helper exited" },
  ),
);
check("downloaded: an old download error no longer counts", () =>
  assert.deepEqual(
    localModelShown(downloaded({ state: "ready" }), NO_DOWNLOAD, "HTTP 503"),
    { kind: "ready" },
  ),
);

// --- the time left -----------------------------------------------------

check("time left: none without a speed", () =>
  assert.equal(secondsLeft(running(10, null).progress), null),
);
check("time left: none without progress", () =>
  assert.equal(secondsLeft(undefined), null),
);
check("time left: rounded up", () =>
  assert.equal(
    secondsLeft({
      downloaded: 0,
      total: 10 * MiB + 1,
      percentage: 0,
      bytes_per_sec: MiB,
    }),
    11,
  ),
);

check("duration: under a minute counts as one", () =>
  assert.equal(durationLabel(20, "en"), "1 minute"),
);
check("duration: minutes rounded up, English", () =>
  assert.equal(durationLabel(11 * 60 + 5, "en"), "12 minutes"),
);
check("duration: minutes, German", () =>
  assert.equal(durationLabel(11 * 60 + 5, "de"), "12 Minuten"),
);
check("duration: hours and minutes", () =>
  assert.equal(durationLabel(65 * 60, "en"), "1 hour, 5 minutes"),
);
check("duration: whole hours", () =>
  assert.equal(durationLabel(120 * 60, "de"), "2 Stunden"),
);

// --- the short form ----------------------------------------------------

const SHORT = "settings.postProcessing.setup.local.state.short";
const SHORTS: Array<[string, Parameters<typeof shortStateKey>[0], unknown]> = [
  ["unavailable", { kind: "unavailable" }, null],
  [
    "not downloaded",
    { kind: "not_downloaded", partialBytes: 0, room: true },
    { key: `${SHORT}.notDownloaded` },
  ],
  [
    "failed download",
    { kind: "download_failed", error: "x", room: true },
    { key: `${SHORT}.notDownloaded` },
  ],
  [
    "downloading",
    { kind: "downloading", percent: 25, bytesPerSec: 1, secondsLeft: 1 },
    { key: `${SHORT}.downloading`, percent: 25 },
  ],
  [
    "downloading, no progress yet",
    {
      kind: "downloading",
      percent: null,
      bytesPerSec: null,
      secondsLeft: null,
    },
    { key: `${SHORT}.downloading`, percent: 0 },
  ],
  ["verifying", { kind: "verifying" }, { key: `${SHORT}.verifying` }],
  ["preparing", { kind: "preparing" }, { key: `${SHORT}.preparing` }],
  ["idle", { kind: "idle" }, { key: `${SHORT}.idle` }],
  ["loading", { kind: "loading" }, { key: `${SHORT}.loading` }],
  ["ready", { kind: "ready" }, { key: `${SHORT}.ready` }],
  ["failed", { kind: "failed", reason: "x" }, { key: `${SHORT}.failed` }],
];
for (const [name, shown, expected] of SHORTS) {
  check(`short: ${name}`, () =>
    assert.deepEqual(shortStateKey(shown), expected),
  );
}

if (failures.length > 0) {
  console.error(`${failures.length} of ${total} checks failed:`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`postProcessSetup/localModelState: all ${total} checks passed`);
