// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-layers.test.ts
//
// The rules of scripts/check-layers.ts on made-up crates, so each one is
// seen to fail without a real crate breaking it.
import assert from "node:assert/strict";
import {
  appHandleLines,
  type CrateInfo,
  findViolations,
  parseTree,
  TRANSCRIBE_CPP_ADAPTERS,
  transcribeCppLines,
} from "./check-layers";

const MEMBERS = [
  "danywhere",
  "danywhere-core",
  "danywhere-storage",
  "danywhere-audio",
  "danywhere-transcription",
];

/** A crate whose tree is written like cargo tree's depth prefix. */
const crate = (
  name: string,
  tree: string[],
  sources: { path: string; text: string }[] = [],
): CrateInfo => ({
  name,
  tree: parseTree([`0${name} v0.1.0`, ...tree].join("\n")),
  sources,
});

// parseTree keeps the chain from the root
{
  const nodes = parseTree(
    [
      "0danywhere-core v0.1.0 (/x)",
      "1tokio v1.0.0",
      "2windows-sys v0.59.0",
      "1serde v1.0.0",
      "2serde_derive v1.0.0 (proc-macro)",
      "1tokio v1.0.0 (*)",
    ].join("\n"),
  );
  assert.equal(nodes.length, 6);
  assert.deepEqual(nodes[2].chain, ["danywhere-core", "tokio", "windows-sys"]);
  assert.deepEqual(nodes[4].chain, ["danywhere-core", "serde", "serde_derive"]);
  assert.equal(nodes[5].depth, 1);
}

// A clean core passes, OS bindings of its std-level dependencies included
{
  const core = crate("danywhere-core", [
    "1tokio v1.0.0",
    "2windows-sys v0.59.0",
    "2libc v0.2.0",
    "1serde v1.0.0",
  ]);
  assert.deepEqual(findViolations([core], MEMBERS), []);
}

// The core reaching Tauri, the network or a database at any depth fails
{
  const core = crate("danywhere-core", [
    "1some-helper v1.0.0",
    "2reqwest v0.12.0",
    "1tauri-specta v2.0.0",
    "1rusqlite v0.32.0",
  ]);
  const violations = findViolations([core], MEMBERS);
  assert.equal(violations.length, 3);
  assert.match(
    violations[0],
    /danywhere-core depends on reqwest \(danywhere-core -> some-helper -> reqwest\)/,
  );
  assert.match(violations[1], /tauri-specta/);
  assert.match(violations[2], /rusqlite/);
}

// The core naming an OS binding itself fails
{
  const core = crate("danywhere-core", ["1windows v0.58.0", "1libc v0.2.0"]);
  assert.deepEqual(findViolations([core], MEMBERS), [
    "danywhere-core names the OS binding windows directly",
    "danywhere-core names the OS binding libc directly",
  ]);
}

// The core depending on an adapter or the app fails
{
  const core = crate("danywhere-core", ["1danywhere-storage v0.1.0"]);
  assert.deepEqual(findViolations([core], MEMBERS), [
    "danywhere-core depends on the workspace crate danywhere-storage (danywhere-core -> danywhere-storage)",
  ]);
}

// An adapter may use the core and OS libraries, but not Tauri
{
  const storage = crate("danywhere-storage", [
    "1danywhere-core v0.1.0",
    "1rusqlite v0.32.0",
    "1libc v0.2.0",
  ]);
  assert.deepEqual(findViolations([storage], MEMBERS), []);

  const withTauri = crate("danywhere-storage", [
    "1some-plugin v1.0.0",
    "2tauri v2.0.0",
  ]);
  assert.deepEqual(findViolations([withTauri], MEMBERS), [
    "danywhere-storage depends on tauri (danywhere-storage -> some-plugin -> tauri)",
  ]);
}

// An adapter may not use another adapter, except transcription → audio
{
  const storage = crate("danywhere-storage", ["1danywhere-audio v0.1.0"]);
  assert.deepEqual(findViolations([storage], MEMBERS), [
    "danywhere-storage depends on the workspace crate danywhere-audio (danywhere-storage -> danywhere-audio)",
  ]);

  const transcription = crate("danywhere-transcription", [
    "1danywhere-audio v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-core v0.1.0",
  ]);
  assert.deepEqual(findViolations([transcription], MEMBERS), []);

  const appBack = crate("danywhere-audio", ["1danywhere v0.7.3"]);
  assert.deepEqual(findViolations([appBack], MEMBERS), [
    "danywhere-audio depends on the workspace crate danywhere (danywhere-audio -> danywhere)",
  ]);
}

// transcription → storage is allowed too (its background jobs write the
// History); storage → transcription stays forbidden
{
  const transcription = crate("danywhere-transcription", [
    "1danywhere-audio v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-storage v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-core v0.1.0",
  ]);
  assert.deepEqual(findViolations([transcription], MEMBERS), []);

  const storageUp = crate("danywhere-storage", [
    "1danywhere-transcription v0.1.0",
  ]);
  assert.deepEqual(findViolations([storageUp], MEMBERS), [
    "danywhere-storage depends on the workspace crate danywhere-transcription (danywhere-storage -> danywhere-transcription)",
  ]);
}

// AppHandle in code fails, in comments it doesn't
{
  assert.deepEqual(
    appHandleLines(
      [
        "//! reads them through the `AppHandle`",
        "/// without a Tauri `AppHandle`",
        "    // the AppHandle stays in the app",
        "fn f(app: &AppHandle) {}",
        "let x = 1; // AppHandle",
        "struct AppHandleLike;",
      ].join("\n"),
    ),
    [4],
  );

  const core = crate(
    "danywhere-core",
    [],
    [
      {
        path: "src-tauri/crates/danywhere-core/src/x.rs",
        text: "use tauri::AppHandle;\n",
      },
    ],
  );
  assert.deepEqual(findViolations([core], MEMBERS), [
    "src-tauri/crates/danywhere-core/src/x.rs:1 names AppHandle",
  ]);
}

// transcribe.cpp's crate in code fails, its name in comments, strings and
// other identifiers doesn't
{
  assert.deepEqual(
    transcribeCppLines(
      [
        "//! the worker's report (`transcribe_cpp::Capabilities`)",
        "use transcribe_cpp::{Backend, RunOptions};",
        "    fn record(update: &transcribe_cpp::StreamUpdate) {}",
        "let transcribe_cpp: Arc<dyn LanguageIdentifier> = make();",
        "fn transcribe_cpp_run_plan() {}",
        'origin_of(&worker_target("transcribe_cpp::engine"));',
        "parse(&ROOT.transcribe_cpp) <= parse(engine);",
        "use transcribe_cpp;",
        "let x = 1; // transcribe_cpp::Model",
      ].join("\n"),
    ),
    [2, 3, 8],
  );
}

// transcribe.cpp's crate is named in its adapters only
{
  const transcription = crate(
    "danywhere-transcription",
    [],
    [
      {
        path: "src-tauri/crates/danywhere-transcription/src/engine_supervisor/worker.rs",
        text: "use transcribe_cpp::Model;\n",
      },
      {
        path: "src-tauri/crates/danywhere-transcription/src/transcription.rs",
        text: "fn f() {}\nuse transcribe_cpp::RunOptions;\n",
      },
    ],
  );
  assert.ok(
    TRANSCRIBE_CPP_ADAPTERS.includes(
      "src-tauri/crates/danywhere-transcription/src/engine_supervisor/worker.rs",
    ),
  );
  assert.deepEqual(findViolations([transcription], MEMBERS), [
    "src-tauri/crates/danywhere-transcription/src/transcription.rs:2 names transcribe_cpp outside its adapters",
  ]);
}

console.log("check-layers: all checks passed");
