// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-doc-paths.test.ts
//
// The rules of scripts/check-doc-paths.ts on made-up documents and trees,
// so each one is seen to catch a stale path without a real document
// carrying one.
import assert from "node:assert/strict";
import {
  DOCS,
  docsIn,
  headingBase,
  looksLikePath,
  type Mention,
  mentionsIn,
  missing,
  relevant,
  type Tree,
} from "./check-doc-paths";

/** A tree of tracked files; `ignored` lists paths git would ignore. */
function tree(files: string[], ignored: string[] = []): Tree {
  const dirs = new Set<string>();
  const topDirs = new Set<string>();
  for (const file of files) {
    const parts = file.split("/");
    if (parts.length > 1) topDirs.add(parts[0]);
    for (let i = 1; i < parts.length; i++) {
      dirs.add(parts.slice(0, i).join("/"));
    }
  }
  return {
    files: new Set(files),
    dirs,
    topDirs,
    isIgnored: (paths) => new Set(paths.filter((p) => ignored.includes(p))),
  };
}

/** The paths of `doc` that `t` doesn't answer, as "line:path". */
function bad(doc: string, t: Tree): string[] {
  const mentions: Mention[] = relevant(mentionsIn("DOC.md", doc), t);
  return missing(mentions, t).map((m) => `${m.line}:${m.path}`);
}

const TREE = tree([
  "DOC.md",
  "BUILD.md",
  "src-tauri/src/lib.rs",
  "src-tauri/src/cli.rs",
  "src-tauri/src/shortcut/backend.rs",
  "src-tauri/crates/core/src/lib.rs",
  "src-tauri/crates/core/src/notices.rs",
  "src/App.tsx",
  "src/components/settings/Page.tsx",
  "src/stores/noticeStore.ts",
  "scripts/check.ts",
]);

// What a code span must look like to count as a path
{
  for (const path of [
    "src/App.tsx",
    "lib.rs",
    "components/",
    "scripts/check.ts",
    "./src/",
  ]) {
    assert.equal(looksLikePath(path), true, path);
  }
  for (const text of [
    "@/",
    "@tauri-apps/plugin-os",
    "/usr/lib/DanyWhere/",
    "~/.cache/tauri",
    "C:\\h",
    "%LOCALAPPDATA%\\tcs",
    "commands/<domain>.rs",
    "*.test.ts",
    "target\\release\\...",
    "log://log",
    "bun run check:docs",
    "danywhere_core::notices",
    "Contents/Resources/danywhere-llm-host/",
    "danywhere-core",
    "--toggle-transcription",
  ]) {
    assert.equal(looksLikePath(text), false, text);
  }
}

// A heading names its section's folder in parentheses
{
  assert.equal(
    headingBase("Backend Structure (src-tauri/src/)"),
    "src-tauri/src/",
  );
  assert.equal(headingBase("App (`src-tauri/src/`)"), "src-tauri/src/");
  assert.equal(headingBase("Backend Layers (crates)"), null);
  assert.equal(headingBase("Error notices"), null);
}

// The stale list of a based section fails, file by file and in nested lists
{
  const doc = [
    "### Backend Structure (src-tauri/src/)",
    "",
    "- `lib.rs` - setup",
    "- `managers/` - logic:",
    "  - `audio.rs` - recording",
    "- `shortcut/` - shortcuts (`backend.rs`)",
    "- `cli.rs` - flags",
    "- `utils.rs` - helpers",
  ].join("\n");
  assert.deepEqual(bad(doc, TREE), ["4:managers/", "5:audio.rs", "8:utils.rs"]);
}

// A based section never falls back to a file of the same name elsewhere
{
  const doc = ["## Backend (src-tauri/src/)", "", "- `notices.rs`"].join("\n");
  assert.deepEqual(bad(doc, TREE), ["3:notices.rs"]);
}

// A missing base folder fails itself
{
  assert.deepEqual(bad("### Old (src-tauri/old/)\n", TREE), [
    "1:src-tauri/old/",
  ]);
}

// The section ends at the next heading of its level or above
{
  const doc = [
    "## Frontend (src/)",
    "- `App.tsx`",
    "### Stores",
    "- `stores/noticeStore.ts`",
    "## Other",
    "- `App.tsx`",
  ].join("\n");
  // Line 4 is still in the frontend's section (a deeper heading); line 6
  // isn't, and `App.tsx` is a unique suffix there.
  assert.deepEqual(bad(doc, TREE), []);
}

// Outside a based section: from the root, else a unique suffix
{
  const doc = [
    "See `scripts/check.ts`, `stores/noticeStore.ts` and `notices.rs`.",
    "Registered in `lib.rs`.",
    "Gone: `src/lib/types.ts`.",
  ].join("\n");
  assert.deepEqual(bad(doc, TREE), ["2:lib.rs", "3:src/lib/types.ts"]);
}

// Link targets from the document's folder; anchors and URLs aside
{
  const doc = [
    "[Build](BUILD.md#linux) and [site](https://example.com/x.md)",
    "[here](#error-notices) and [gone](MISSING.md)",
  ].join("\n");
  assert.deepEqual(bad(doc, TREE), ["2:MISSING.md"]);
}

// Fenced code: only words that start with a tracked top-level folder
{
  const doc = [
    "```bash",
    "cp usr/bin/danywhere /usr/bin/",
    "bun scripts/check.ts && bun scripts/gone.ts",
    "cd src-tauri/target/release/bundle",
    "```",
  ].join("\n");
  const t = tree([...TREE.files], ["src-tauri/target/release/bundle"]);
  assert.deepEqual(bad(doc, t), ["3:scripts/gone.ts"]);
}

// A build output git ignores counts as present, a folder asked with its slash
{
  const t = tree([...TREE.files], ["src-tauri/runtime-libs/"]);
  assert.deepEqual(bad("Copy `src-tauri/runtime-libs/` along.", t), []);
  assert.deepEqual(bad("Copy `src-tauri/runtime-libs/` along.", TREE), [
    "1:src-tauri/runtime-libs/",
  ]);
}

// A file the app writes at run time may be named
{
  assert.deepEqual(bad("Kept in `settings_store.json`.", TREE), []);
}

// Which documents are read: the fixed ones and every area's
{
  assert.deepEqual(
    docsIn([
      "docs/architecture/keys.md",
      "docs/architecture/deep/app.md",
      "docs/architecture/picture.svg",
      "docs/troubleshooting/README.md",
      "README.md",
    ]),
    [...DOCS, "docs/architecture/deep/app.md", "docs/architecture/keys.md"],
  );
}

console.log("check-doc-paths: all checks passed");
