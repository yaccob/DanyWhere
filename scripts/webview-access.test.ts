// DanyWhere: what the app's windows may reach (`bun scripts/webview-access.test.ts`).
//
// The windows read files of the app's data folder only to play History's
// recordings (`HistorySettings.tsx`: the recording, or the player's copy in
// `recording-playback`) and to draw a workflow in the colours the person
// chose (`workflow-colors.json`, `src/lib/workflowDiagram/appColours.ts`).
// The same folder holds the settings file, its backups and the sign-ins'
// file, with the keys in them: a window that could read those would know
// every key, whatever the settings it gets say.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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

const permissionsOf = (file: string): Permission[] =>
  JSON.parse(readFileSync(`${CAPABILITIES}${file}`, "utf8")).permissions;

/** The paths every capability lets the file plugin reach. */
const fsPaths = (): string[] =>
  ["default.json", "desktop.json"].flatMap((file) =>
    permissionsOf(file).flatMap((permission) =>
      typeof permission === "object" && permission.identifier.startsWith("fs:")
        ? (permission.allow ?? []).map((allowed) => allowed.path)
        : [],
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

test("no path reaches the files with keys", () => {
  const secretFiles = [
    "$APPDATA/settings_store.json",
    "$APPDATA/settings-backups/settings_store.20261205-041500.json",
    "$APPDATA/settings_store.unreadable-20261205-041500.json",
    "$APPDATA/post_process_signin.json",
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
