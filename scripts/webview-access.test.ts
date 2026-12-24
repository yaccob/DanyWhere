// DanyWhere: what the app's windows may reach (`bun scripts/webview-access.test.ts`).
//
// The main window reads files of the app's data folder only to play History's
// recordings (`HistorySettings.tsx`: the recording, or the player's copy in
// `recording-playback`), and the settings window to draw a workflow in the
// colours the person chose (`workflow-colors.json`,
// `src/lib/workflowDiagram/appColours.ts`, `capabilities/workflow-colours.json`).
// The same folder holds the settings file, its backups and the sign-ins'
// file, with the keys in them: a window that could read those would know
// every key, whatever the settings it gets say.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

let failed = 0;
const test = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error).split("\n").join("\n  ")}`);
  }
};

const CAPABILITIES = fileURLToPath(
  new URL("../src-tauri/capabilities/", import.meta.url),
);

type Permission = string | { identifier: string; allow?: { path: string }[] };

interface Capability {
  windows: string[];
  permissions: Permission[];
}

/** Every capability file, as Tauri reads the folder. */
const capabilities = (): Capability[] =>
  readdirSync(CAPABILITIES)
    .filter((file) => file.endsWith(".json"))
    .map((file) => JSON.parse(readFileSync(`${CAPABILITIES}${file}`, "utf8")));

/** The paths the capabilities let the file plugin reach, for `window` or
 * for every window. */
const fsPaths = (window?: string): string[] =>
  capabilities()
    .filter((capability) => !window || capability.windows.includes(window))
    .flatMap((capability) =>
      capability.permissions.flatMap((permission) =>
        typeof permission === "object" &&
        permission.identifier.startsWith("fs:")
          ? (permission.allow ?? []).map((allowed) => allowed.path)
          : [],
      ),
    );

/** The plain permissions `window` has. */
const permissionsFor = (window: string): string[] =>
  capabilities()
    .filter((capability) => capability.windows.includes(window))
    .flatMap((capability) =>
      capability.permissions.filter(
        (permission): permission is string => typeof permission === "string",
      ),
    );

/** The folders of the data folder the windows read from. */
const READABLE = ["$APPDATA/recordings/", "$APPDATA/recording-playback/"];
/** The single files of the data folder the windows read, whole names. */
const READABLE_FILES = ["$APPDATA/workflow-colors.json"];

test("the windows may read the recordings, the workflow's colours and nothing else of the data folder", () => {
  const paths = fsPaths();
  assert.ok(paths.length > 0);
  for (const path of paths) {
    assert.equal(
      READABLE.some((folder) => path.startsWith(folder)) ||
        READABLE_FILES.includes(path),
      true,
      path,
    );
  }
});

test("only the settings window, which draws a workflow, reads its colours", () => {
  assert.deepEqual(fsPaths("settings"), READABLE_FILES);
  assert.equal(permissionsFor("settings").includes("fs:allow-exists"), true);
  assert.equal(
    permissionsFor("settings").includes("fs:allow-read-text-file"),
    true,
  );
  for (const window of ["main", "recording_overlay"]) {
    assert.equal(fsPaths(window).includes(READABLE_FILES[0]), false, window);
    assert.equal(permissionsFor(window).includes("fs:allow-exists"), false);
  }
});

test("the settings window may do what its pages do and no more", () => {
  assert.deepEqual(permissionsFor("settings").sort(), [
    // The page: its events, its own window.
    "core:default",
    // A profile's export and import, and the question before a prompt goes.
    "dialog:default",
    "fs:allow-exists",
    "fs:allow-read-text-file",
    // The page Accessibility.
    "macos-permissions:default",
    "opener:default",
  ]);
});

test("the manual window opens links and no more", () => {
  assert.deepEqual(permissionsFor("manual").sort(), [
    "core:default",
    "opener:default",
  ]);
  assert.deepEqual(fsPaths("manual"), []);
});

// Each window shows notices, some with a button that opens a page in the
// browser (`src/lib/noticeActions.ts`).
test("the editor window has its page, a notice's links and no more", () => {
  assert.deepEqual(permissionsFor("editor").sort(), [
    "core:default",
    "opener:default",
  ]);
  assert.deepEqual(fsPaths("editor"), []);
});

test("no path reaches the files with keys", () => {
  const secretFiles = [
    "$APPDATA/settings_store.json",
    "$APPDATA/settings-backups/settings_store.20261205-041500.json",
    "$APPDATA/settings_store.unreadable-20261205-041500.json",
    "$APPDATA/post_process_signin.json",
    "$APPDATA/editor_sheet.json",
  ];
  for (const path of fsPaths()) {
    for (const file of secretFiles) {
      // A path ends in a pattern at most; what it fixes before it must
      // differ from the secret file's.
      const fixed = path.split("*")[0];
      assert.equal(file.startsWith(fixed), false);
    }
  }
});

if (failed > 0) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("ok");
