// DanyWhere: nothing writes the settings past the place that keeps a workflow
// a person built (`bun scripts/settings-writes.test.ts`).
//
// Whatever changes the settings goes through `settings::update`, whose `store`
// hands what each layer's workflow was to `workflow::stored::note_changes`, so
// that "Previous State" brings it back (`src-tauri/crates/danywhere-core/src/
// settings/mod.rs`). A second way to the file would lose it without a word.
// This finds every call of the port `SettingsFile`, `write` and
// `keep_workflows`, outside the tests, and fails on one that isn't below: a new
// one belongs into `store`, or names here what keeps the workflows it replaces.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const CORE = "src-tauri/crates/danywhere-core/src";

/** The calls each file may hold, by what keeps a workflow a person built. */
const KNOWN: Record<string, { calls: string[]; reason: string }> = {
  [`${CORE}/settings/mod.rs`]: {
    calls: [
      "file.write(stored_value(&settings))",
      "keep_workflows(file, kept.as_ref(), &settled.kept)",
      "file.keep_workflows(now.to_json())",
    ],
    reason: "`store`, which calls `note_changes`, and the one it writes with",
  },
  [`${CORE}/settings/migrations.rs`]: {
    calls: [
      "file.write(stored_value(&settings))",
      "super::keep_workflows(file, kept.as_ref(), &now)",
    ],
    reason:
      "a read changes no list, and `settle` keeps what an older app's did",
  },
  [`${CORE}/settings/reset.rs`]: {
    calls: [
      "file.write(reset_value(&current, &fresh))",
      "file.keep_workflows(crate::workflow::stored::Kept::default().to_json())",
    ],
    reason: "the backup written before holds the workflows and all kept states",
  },
  [`${CORE}/settings/reset/restore.rs`]: {
    calls: ["file.write(value)", "file.keep_workflows(now.to_json())"],
    reason: "`keep_built` keeps what was built since the reset",
  },
  [`${CORE}/fake_app.rs`]: {
    calls: ["self.0.write(value)", "self.0.keep_workflows(value)"],
    reason: "a test's port, handed on",
  },
  "src-tauri/src/app_managers.rs": {
    calls: [
      "AppSettingsFile(&self.0).write(value)",
      "AppSettingsFile(&self.0).keep_workflows(value)",
    ],
    reason: "the port, handed on",
  },
  "src-tauri/src/settings_store.rs": {
    calls: [
      "disk(self.0).write(value)",
      "workflows_file(self.0).write(&value)",
    ],
    reason: "the port itself",
  },
};

/** Files with a `write` of another kind that name the port. */
const OTHER_WRITES = new Set([
  "src-tauri/crates/danywhere-storage/src/history.rs",
]);

/** Receivers of a `write` of another kind beside the port: a conversion to
 * JSON, and the backup of a reset. */
const OTHER_RECEIVERS = /^(?:self \.)?json ?\.|^backup ?\./;

/** The Rust files of the app and its crates, without test files. */
function rustFiles(folder: string): string[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) {
      return name === "tests" || name === "target" ? [] : rustFiles(path);
    }
    const test = name === "tests.rs" || name.endsWith("_tests.rs");
    return name.endsWith(".rs") && !test ? [path] : [];
  });
}

/** `source` without its test modules, comments and what only tests use. */
function withoutTests(source: string): string {
  const at = source.search(
    /^#\[cfg\((?:test|any\(test, feature = "test-support"\))\)\]\s*\npub(?:\([a-z]+\))? mod testing\b|^#\[cfg\((?:all\()?test\b[^\]]*\]\s*\n\s*mod \w*tests\b/m,
  );
  const kept = at === -1 ? source : source.slice(0, at);
  return kept.replace(/^\s*\/\/.*$/gm, "");
}

/** The whole call whose `(` is at `open`, its receiver from `start` on. */
function callAt(source: string, start: number, open: number): string {
  let depth = 0;
  let end = open;
  for (; end < source.length; end++) {
    if (source[end] === "(") depth++;
    if (source[end] === ")" && --depth === 0) break;
  }
  return source.slice(start, end + 1).replace(/\s+/g, " ");
}

/** The calls of `write` and `keep_workflows` in `source`. */
function writes(source: string): string[] {
  const text = withoutTests(source);
  const call =
    /(?:\b[\w:]+(?:\([^()]*\))?(?:\s*\.\s*\w+(?:\([^()]*\))?)*?\s*\.\s*(?:write|keep_workflows)|\b(?:\w+::)*keep_workflows)\s*\(/g;
  return [...text.matchAll(call)]
    .filter((match) => !/\bfn\s+$/.test(text.slice(0, match.index)))
    .map((match) =>
      callAt(text, match.index, match.index + match[0].length - 1),
    )
    .filter((call) => !OTHER_RECEIVERS.test(call));
}

/** Whether the settings' port is within reach of `source`, of `path`. */
function hasThePort(path: string, source: string): boolean {
  return (
    path.startsWith(`${CORE}/settings/`) ||
    /\bSettingsFile\b|\bkeep_workflows\b/.test(source)
  );
}

// It finds what it is there for.
assert.deepEqual(writes("fn a() { file.write(value); }"), [
  "file.write(value)",
]);
assert.deepEqual(
  writes("fn a() { app.settings_file()\n    .keep_workflows(b(c)); }"),
  ["app.settings_file() .keep_workflows(b(c))"],
);
assert.deepEqual(
  writes("fn keep_workflows(a: B) { super::keep_workflows(a) }"),
  ["super::keep_workflows(a)"],
);
assert.deepEqual(writes("// file.write(value)\n#[cfg(test)]\nmod tests {"), []);

const wrong: string[] = [];
const seen = new Set<string>();
for (const full of rustFiles(join(ROOT, "src-tauri"))) {
  const path = relative(ROOT, full).split(sep).join("/");
  const source = readFileSync(full, "utf8");
  if (OTHER_WRITES.has(path) || !hasThePort(path, source)) continue;
  const found = writes(source);
  const known = KNOWN[path]?.calls ?? [];
  if (known.length > 0) seen.add(path);
  for (const call of new Set([...found, ...known])) {
    const [has, may] = [found, known].map(
      (calls) => calls.filter((one) => one === call).length,
    );
    if (has > may) wrong.push(`${path}: a write not known here: ${call}`);
    if (has < may) wrong.push(`${path}: no longer there: ${call}`);
  }
}
for (const path of Object.keys(KNOWN)) {
  if (!seen.has(path)) wrong.push(`${path}: the file is gone`);
}
assert.deepEqual(
  wrong,
  [],
  `the settings are written past what keeps a person's workflow:\n${wrong.join("\n")}`,
);
console.log(`settings are written only in ${seen.size} known files`);
