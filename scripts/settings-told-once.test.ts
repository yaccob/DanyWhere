// DanyWhere: a stored change of the settings is told to the windows in one
// place, once (`bun scripts/settings-told-once.test.ts`).
//
// `settings::update` calls `SettingsFile::changed` after each stored change
// (its test is `settings/tests/changed.rs`), the app's file pokes
// `tray::AfterChange`, and that thread's look sends `SettingsChanged`. A
// second sender would tell a change twice, and a file that doesn't hand
// `changed` on would leave the windows with the old value; no test runs the
// app itself, so this script holds both.
import assert from "node:assert/strict";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../src-tauri/", import.meta.url));

/** `source` without its line comments. */
const code = (source: string) => source.replace(/^\s*\/\/.*$/gm, "");

const files = [
  ...new Glob("src/**/*.rs").scanSync(ROOT),
  ...new Glob("crates/*/src/**/*.rs").scanSync(ROOT),
];
assert.ok(files.length > 100, "the sources are found");

const named = files.flatMap((path) =>
  code(readFileSync(join(ROOT, path), "utf8"))
    .split("\n")
    .filter((line) => /\bSettingsChanged\b/.test(line))
    .map((line) => `${path.replaceAll("\\", "/")}: ${line.trim()}`),
);
assert.deepEqual(named.sort(), [
  "src/app_events.rs: pub struct SettingsChanged;",
  "src/lib.rs: app_events::Bus::put(&app, app_events::SettingsChanged);",
  "src/lib.rs: app_events::SettingsChanged,",
]);

const lib = code(readFileSync(join(ROOT, "src/lib.rs"), "utf8"));
const look = /AfterChange::start\(\{[\s\S]*?\n {4}\}\);/.exec(lib)?.[0] ?? "";
assert.match(look, /Bus::put\(&app, app_events::SettingsChanged\)/);

/** The body of `changed` in the implementation of `SettingsFile` that
 * begins with `head`. */
const changedIn = (path: string, head: string): string => {
  const source = code(readFileSync(join(ROOT, path), "utf8"));
  const at = source.indexOf(head);
  assert.ok(at >= 0, `${head} is in ${path}`);
  const body = /fn changed\(&self\) \{([\s\S]*?)\n {4}\}/.exec(
    source.slice(at),
  );
  assert.ok(body, `${head} hands a change on`);
  return body[1];
};
assert.match(
  changedIn(
    "src/settings_store.rs",
    "impl SettingsFile for AppSettingsFile<'_>",
  ),
  /AfterChange[\s\S]*\.poke\(\)/,
);
assert.match(
  changedIn("src/app_managers.rs", "impl SettingsFile for AppSide"),
  /AppSettingsFile\(&self\.0\)\.changed\(\)/,
);

console.log("A stored change of the settings is told in one place, once.");
