// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-layers.test.ts
//
// The rules of scripts/check-layers.ts on made-up crates, so each one is
// seen to fail without a real crate breaking it.
import assert from "node:assert/strict";
import {
  appHandleLines,
  checkLayers,
  type CrateInfo,
  type DirectDep,
  findViolations,
  parseKindTree,
  parseTree,
  untypedEventLines,
  untypedWindowEventLines,
} from "./check-layers";
import {
  type DepKind,
  type KnownBreach,
  RULES,
  type Rules,
} from "./check-layers/rules";
import { blankRust, isTestCfg, scanCrate } from "./check-layers/rust-source";

const failed: string[] = [];
let passed = 0;

/** Runs one case; a failing case is counted and named, the others still
 *  run. */
function test(name: string, body: () => void) {
  try {
    body();
    passed += 1;
  } catch (error) {
    failed.push(name);
    const message = error instanceof Error ? error.message : String(error);
    console.error(`FAIL ${name}\n  ${message.split("\n").join("\n  ")}`);
  }
}

/** The end of a message of the rules that were there before R1 to R9. */
const layers = (list: string) =>
  ` — layers, AGENTS.md "Backend Layers (crates)"; ${list} in scripts/check-layers/rules.ts`;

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
test("parseTree keeps the chain from the root", () => {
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
});

// A clean core passes, OS bindings of its std-level dependencies included
test("A clean core passes, OS bindings of its std-level dependencies included", () => {
  const core = crate("danywhere-core", [
    "1tokio v1.0.0",
    "2windows-sys v0.59.0",
    "2libc v0.2.0",
    "1serde v1.0.0",
  ]);
  assert.deepEqual(findViolations([core], MEMBERS), []);
});

// The core reaching Tauri, the network or a database at any depth fails
test("The core reaching Tauri, the network or a database at any depth fails", () => {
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
});

// The core naming an OS binding itself fails
test("The core naming an OS binding itself fails", () => {
  const core = crate("danywhere-core", ["1windows v0.58.0", "1libc v0.2.0"]);
  assert.deepEqual(findViolations([core], MEMBERS), [
    "danywhere-core names the OS binding windows directly" +
      layers("CORE_FORBIDDEN_DIRECT"),
    "danywhere-core names the OS binding libc directly" +
      layers("CORE_FORBIDDEN_DIRECT"),
  ]);
});

// The core depending on an adapter or the app fails
test("The core depending on an adapter or the app fails", () => {
  const core = crate("danywhere-core", ["1danywhere-storage v0.1.0"]);
  assert.deepEqual(findViolations([core], MEMBERS), [
    "danywhere-core depends on the workspace crate danywhere-storage (danywhere-core -> danywhere-storage)" +
      layers("ALLOWED_ADAPTER_EDGES"),
  ]);
});

// An adapter may use the core and OS libraries, but not Tauri
test("An adapter may use the core and OS libraries, but not Tauri", () => {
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
    "danywhere-storage depends on tauri (danywhere-storage -> some-plugin -> tauri)" +
      layers("ADAPTER_FORBIDDEN_ANYWHERE"),
  ]);
});

// An adapter may not use another adapter, except transcription → audio
test("An adapter may not use another adapter, except transcription → audio", () => {
  const storage = crate("danywhere-storage", ["1danywhere-audio v0.1.0"]);
  assert.deepEqual(findViolations([storage], MEMBERS), [
    "danywhere-storage depends on the workspace crate danywhere-audio (danywhere-storage -> danywhere-audio)" +
      layers("ALLOWED_ADAPTER_EDGES"),
  ]);

  const transcription = crate("danywhere-transcription", [
    "1danywhere-audio v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-core v0.1.0",
  ]);
  assert.deepEqual(findViolations([transcription], MEMBERS), []);

  const appBack = crate("danywhere-audio", ["1danywhere v0.7.3"]);
  assert.deepEqual(findViolations([appBack], MEMBERS), [
    "danywhere-audio depends on the workspace crate danywhere (danywhere-audio -> danywhere)" +
      layers("ALLOWED_ADAPTER_EDGES"),
  ]);
});

// Its background jobs reach History through the core's port JobHistory, so
// transcription → storage is no edge; neither is storage → transcription
test("transcription and storage name each other in neither direction", () => {
  const transcription = crate("danywhere-transcription", [
    "1danywhere-audio v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-storage v0.1.0",
    "2danywhere-core v0.1.0",
    "1danywhere-core v0.1.0",
  ]);
  assert.deepEqual(findViolations([transcription], MEMBERS), [
    "danywhere-transcription depends on the workspace crate danywhere-storage (danywhere-transcription -> danywhere-storage)" +
      layers("ALLOWED_ADAPTER_EDGES"),
  ]);

  const storageUp = crate("danywhere-storage", [
    "1danywhere-transcription v0.1.0",
  ]);
  assert.deepEqual(findViolations([storageUp], MEMBERS), [
    "danywhere-storage depends on the workspace crate danywhere-transcription (danywhere-storage -> danywhere-transcription)" +
      layers("ALLOWED_ADAPTER_EDGES"),
  ]);
});

// AppHandle in code fails, in comments it doesn't
test("AppHandle in code fails, in comments it doesn't", () => {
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
    "src-tauri/crates/danywhere-core/src/x.rs:1 names AppHandle" +
      ' — R7, AGENTS.md "Backend Layers (crates)"',
  ]);
});

// ---------------------------------------------------------------------------
// The scanner: comments and literals blanked, lines kept

/** The code AppHandle is seen in, line by line. */
const handleLines = (...lines: string[]) => appHandleLines(lines.join("\n"));

test("scanner: a URL in a string doesn't hide the code after it", () => {
  const text = 'let u = "https://a"; let h: AppHandle;';
  assert.equal(blankRust(text), 'let u = "         "; let h: AppHandle;');
  assert.deepEqual(appHandleLines(text), [1]);
});

test("scanner: // inside a raw string is no comment", () => {
  const text = 'let s = r#"a // "b" AppHandle"#; let h: AppHandle;';
  const blanked = blankRust(text);
  assert.equal(blanked.length, text.length);
  assert.ok(blanked.endsWith('"#; let h: AppHandle;'), blanked);
  assert.ok(!blanked.slice(0, 30).includes("AppHandle"), blanked);
  assert.deepEqual(appHandleLines(text), [1]);
});

test("scanner: nested block comments are blanked as a whole", () => {
  const text = "/* a /* b */ AppHandle */ let y: AppHandle;";
  assert.equal(blankRust(text), "                          let y: AppHandle;");
  assert.deepEqual(
    handleLines("/* one", "/* two */ AppHandle", "*/ let x = 1;"),
    [],
  );
});

test("scanner: doc comments and a /* */ comment naming AppHandle don't count", () => {
  assert.deepEqual(
    handleLines(
      "/// the AppHandle",
      "//! the AppHandle",
      "/** the AppHandle */",
      "/* the AppHandle */ fn f() {}",
    ),
    [],
  );
});

test("scanner: a character that is a quote", () => {
  const text = "let q = '\"'; let h: AppHandle; // \"";
  assert.equal(blankRust(text).slice(0, 30), "let q = ' '; let h: AppHandle;");
  assert.deepEqual(appHandleLines(text), [1]);
});

test("scanner: an escaped apostrophe as a character", () => {
  const text = "let q = '\\''; let s = \"AppHandle\"; let h: AppHandle;";
  assert.equal(
    blankRust(text),
    "let q = '  '; let s = \"         \"; let h: AppHandle;",
  );
});

test("scanner: a lifetime is no character literal", () => {
  const text =
    "fn f<'a>(x: &'a str, c: char) -> &'a str { if c == 'x' { x } else { \"AppHandle\" } }";
  const blanked = blankRust(text);
  assert.ok(blanked.startsWith("fn f<'a>(x: &'a str, c: char) -> &'a str"));
  assert.ok(blanked.includes("c == ' '"), blanked);
  assert.ok(!blanked.includes("AppHandle"), blanked);
  assert.deepEqual(
    handleLines("struct S<'a> { s: &'static str, h: &'a AppHandle }"),
    [1],
  );
});

test("scanner: byte strings and byte characters", () => {
  const text =
    "let b = b\"AppHandle \\\" //\"; let c = b'\\''; let h: AppHandle;";
  const blanked = blankRust(text);
  assert.equal(blanked.length, text.length);
  assert.ok(blanked.endsWith("; let h: AppHandle;"), blanked);
  assert.deepEqual(appHandleLines(text), [1]);
  assert.deepEqual(handleLines('let r = br#"AppHandle"#;'), []);
});

test("scanner: a string over several lines keeps its lines", () => {
  const text = 'let s = "one\nAppHandle // two\n";\nlet h: AppHandle;';
  const blanked = blankRust(text);
  assert.equal(blanked.split("\n").length, 4);
  assert.deepEqual(appHandleLines(text), [4]);
});

test("scanner: line numbers after each kind of literal and comment", () => {
  const text = [
    'let u = "https://a";', // 1
    "let a: AppHandle;", // 2
    'let r = r#"// "x" "#;', // 3
    "let b: AppHandle;", // 4
    "/* a /* nested */", // 5
    "   still a comment */", // 6
    "let c: AppHandle;", // 7
    "let q = '\"';", // 8
    "let d: AppHandle;", // 9
    "let e = '\\'';", // 10
    "let f: AppHandle;", // 11
    "fn g<'a>(x: &'a str) {}", // 12
    "let h: AppHandle;", // 13
    'let i = b"\\" //";', // 14
    "let j: AppHandle;", // 15
    'let k = "one', // 16
    'two";', // 17
    "let l: AppHandle;", // 18
  ].join("\n");
  const blanked = blankRust(text);
  assert.equal(blanked.length, text.length);
  assert.deepEqual(
    blanked.split("\n").map((line) => line.length),
    text.split("\n").map((line) => line.length),
  );
  assert.deepEqual(appHandleLines(text), [2, 4, 7, 9, 11, 13, 15, 18]);
});

// ---------------------------------------------------------------------------
// Made-up crates for the new rules

const CORE_DIR = "src-tauri/crates/danywhere-core";

/** The core's real direct dependencies, as on the lists. */
const coreDeps = (rules: Rules = RULES): DirectDep[] =>
  (Object.keys(rules.coreDependencies) as DepKind[]).flatMap((kind) =>
    Object.keys(rules.coreDependencies[kind]).map((name) => ({
      name,
      kind,
      target: null,
      features: [],
    })),
  );

const dep = (
  name: string,
  kind: DepKind = "normal",
  features: string[] = [],
  target: string | null = null,
): DirectDep => ({ name, kind, target, features });

const file = (path: string, ...lines: string[]) => ({
  path,
  text: lines.join("\n") + "\n",
});

const coreWith = (...sources: { path: string; text: string }[]): CrateInfo => ({
  name: "danywhere-core",
  tree: [],
  sources,
});

const withDeps = (name: string, deps: DirectDep[]): CrateInfo => ({
  name,
  tree: [],
  deps,
  sources: [],
});

const appWith = (...sources: { path: string; text: string }[]): CrateInfo => ({
  name: "danywhere",
  dir: "src-tauri",
  tree: [],
  sources,
});

/** The lists empty, so a whole made-up workspace has nothing stale. */
const EMPTY: Rules = {
  ...RULES,
  adapterDevEdges: {},
  knownBreaches: [],
  appHandleFiles: {},
  globalStateCeilings: {},
  fileSizeCeilings: {},
};

const ALL_MEMBERS = [
  ...MEMBERS,
  "danywhere-platform",
  "danywhere-llm",
  "danywhere-server",
];

// ---------------------------------------------------------------------------
// R1: the core's direct dependencies are an allowlist

test("R1: the core's dependencies as listed pass", () => {
  assert.deepEqual(
    findViolations([withDeps("danywhere-core", coreDeps())], MEMBERS),
    [],
  );
});

test("R1: a dependency of the core not on its list fails, whatever its name", () => {
  const core = withDeps("danywhere-core", [
    ...coreDeps(),
    dep("ureq"),
    dep("friendly-helper"),
    dep("cc", "build"),
    dep("mockall", "dev"),
  ]);
  const violations = findViolations([core], MEMBERS);
  assert.equal(violations.length, 4, violations.join("\n"));
  assert.match(violations[0], /danywhere-core.*normal dependency ureq/);
  assert.match(violations[1], /normal dependency friendly-helper/);
  assert.match(violations[2], /build dependency cc/);
  assert.match(violations[3], /dev dependency mockall/);
  for (const v of violations) assert.match(v, /R1/);
  for (const v of violations)
    assert.match(v, /scripts\/check-layers\/rules\.ts/);
});

test("R1: a name on a list the core no longer uses fails", () => {
  const core = withDeps(
    "danywhere-core",
    coreDeps().filter(
      (d) =>
        !(d.name === "strsim" || (d.name === "tempfile" && d.kind === "dev")),
    ),
  );
  const violations = findViolations([core], MEMBERS);
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /strsim.*no longer/);
  assert.match(violations[1], /tempfile.*no longer/);
});

// ---------------------------------------------------------------------------
// R2: build and dev dependencies count too

const KIND_TREE = [
  "danywhere-storage v0.1.0 (/x)",
  "├── danywhere-core v0.1.0 (/y)",
  "│   └── serde v1.0.0",
  "│   [build-dependencies]",
  "│   └── cc v1.0.0",
  "[build-dependencies]",
  "└── some-build v1.0.0",
  "    └── tauri-build v2.0.0",
  "[dev-dependencies]",
  "├── danywhere-core v0.1.0 (/y) (*)",
  "└── tempfile v3.0.0",
].join("\n");

test("R2: parseKindTree reads cargo's ASCII prefix and CRLF as well", () => {
  const ascii = KIND_TREE.replaceAll("├── ", "|-- ")
    .replaceAll("└── ", "`-- ")
    .replaceAll("│   ", "|   ")
    .replaceAll("\n", "\r\n");
  assert.deepEqual(
    parseKindTree(ascii).map((n) => [n.depth, n.name, n.kind]),
    parseKindTree(KIND_TREE).map((n) => [n.depth, n.name, n.kind]),
  );
});

test("R2: parseKindTree knows the kind of the root's edge", () => {
  const nodes = parseKindTree(KIND_TREE);
  assert.deepEqual(
    nodes.map((n) => [n.depth, n.name, n.kind]),
    [
      [0, "danywhere-storage", undefined],
      [1, "danywhere-core", "normal"],
      [2, "serde", "normal"],
      [2, "cc", "normal"],
      [1, "some-build", "build"],
      [2, "tauri-build", "build"],
      [1, "danywhere-core", "dev"],
      [1, "tempfile", "dev"],
    ],
  );
  assert.deepEqual(nodes[5].chain, [
    "danywhere-storage",
    "some-build",
    "tauri-build",
  ]);
});

const kindCrate = (name: string, lines: string[]): CrateInfo => ({
  name,
  tree: [],
  kindTree: parseKindTree([`${name} v0.1.0 (/x)`, ...lines].join("\n")),
  sources: [],
});

test("R2: Tauri in a build or dev dependency fails, and says which kind", () => {
  const storage = kindCrate("danywhere-storage", [
    "├── danywhere-core v0.1.0 (/y)",
    "[build-dependencies]",
    "└── some-build v1.0.0",
    "    └── tauri-build v2.0.0",
    "[dev-dependencies]",
    "└── tauri v2.0.0",
    "    └── tauri-utils v2.0.0",
  ]);
  const violations = findViolations([storage], MEMBERS);
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(
    violations[0],
    /danywhere-storage depends on tauri-build as a build dependency \(danywhere-storage -> some-build -> tauri-build\)/,
  );
  assert.match(violations[1], /tauri as a dev dependency/);
  const core = kindCrate("danywhere-core", [
    "[dev-dependencies]",
    "└── tauri-specta v2.0.0",
  ]);
  assert.match(
    findViolations([core], MEMBERS).join("\n"),
    /tauri-specta as a dev dependency/,
  );
});

test("R2: a dev dependency on another adapter fails, the allowed edges pass", () => {
  const storage = kindCrate("danywhere-storage", [
    "[dev-dependencies]",
    "├── danywhere-audio v0.1.0 (/a)",
    "└── danywhere-core v0.1.0 (/y)",
  ]);
  const violations = findViolations([storage], MEMBERS);
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /danywhere-storage depends on the workspace crate danywhere-audio as a dev dependency/,
  );
  const transcription = kindCrate("danywhere-transcription", [
    "├── danywhere-core v0.1.0 (/y)",
    "[dev-dependencies]",
    "├── danywhere-audio v0.1.0 (/a)",
    "├── danywhere-core v0.1.0 (/y) (*)",
    "└── tempfile v3.0.0",
  ]);
  assert.deepEqual(findViolations([transcription], MEMBERS), []);
});

// The jobs' tests open a real History (ALLOWED_DEV_EDGES)
test("R2: an edge of the tests alone passes as a dev dependency only", () => {
  const inTests = kindCrate("danywhere-transcription", [
    "├── danywhere-core v0.1.0 (/y)",
    "[dev-dependencies]",
    "└── danywhere-storage v0.1.0 (/s)",
  ]);
  assert.deepEqual(findViolations([inTests], MEMBERS), []);

  const inTheBuild = kindCrate("danywhere-transcription", [
    "├── danywhere-core v0.1.0 (/y)",
    "[build-dependencies]",
    "└── danywhere-storage v0.1.0 (/s)",
  ]);
  const violations = findViolations([inTheBuild], MEMBERS);
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /danywhere-transcription depends on the workspace crate danywhere-storage as a build dependency/,
  );
});

test("R2: an edge of the tests alone that its crate no longer has fails", () => {
  const transcription = (...dev: string[]): CrateInfo => ({
    ...kindCrate("danywhere-transcription", []),
    deps: dev.map((name) => dep(name, "dev")),
  });
  const check = (...crates: CrateInfo[]) =>
    findViolations(crates, MEMBERS, appWith(), {
      ...EMPTY,
      adapterDevEdges: {
        "danywhere-transcription": { "danywhere-storage": "its tests" },
      },
    });
  assert.deepEqual(check(transcription("danywhere-storage")), []);
  for (const violations of [check(transcription("tempfile")), check()]) {
    assert.equal(violations.length, 1, violations.join("\n"));
    assert.match(
      violations[0],
      /ALLOWED_DEV_EDGES names danywhere-storage, which danywhere-transcription no longer has as a dev dependency; remove the entry/,
    );
  }
});

// ---------------------------------------------------------------------------
// R3: each adapter reaches one kind of outside world

test("R3: an adapter naming a library of another world fails, on any target and kind", () => {
  const violations = findViolations(
    [
      withDeps("danywhere-storage", [dep("danywhere-core"), dep("ureq")]),
      withDeps("danywhere-audio", [dep("rusqlite", "dev")]),
      withDeps("danywhere-platform", [
        dep("cpal", "normal", [], 'cfg(target_os = "windows")'),
      ]),
      withDeps("danywhere-server", [dep("rusqlite", "build")]),
      withDeps("danywhere-llm", [dep("enigo")]),
    ],
    ALL_MEMBERS,
  );
  assert.equal(violations.length, 5, violations.join("\n"));
  assert.match(violations[0], /danywhere-storage.*ureq.*network/);
  assert.match(
    violations[1],
    /danywhere-audio.*rusqlite.*database.*dev dependency/,
  );
  assert.match(violations[2], /danywhere-platform.*cpal.*audio devices/);
  assert.match(violations[3], /danywhere-server.*rusqlite.*database/);
  assert.match(violations[4], /danywhere-llm.*enigo.*keys and clipboard/);
  for (const v of violations) assert.match(v, /R3/);
});

test("R3: each adapter may name its own world", () => {
  assert.deepEqual(
    findViolations(
      [
        withDeps("danywhere-storage", [dep("rusqlite"), dep("hound")]),
        withDeps("danywhere-audio", [dep("cpal"), dep("rodio")]),
        withDeps("danywhere-platform", [
          dep("enigo"),
          dep("arboard"),
          dep("webkit2gtk-sys"),
        ]),
        withDeps("danywhere-llm", [dep("reqwest")]),
        withDeps("danywhere-transcription", [
          dep("hf-hub"),
          dep("tokio-tungstenite"),
        ]),
        withDeps("danywhere-server", [dep("tokio-tungstenite")]),
      ],
      ALL_MEMBERS,
    ),
    [],
  );
});

test("R3: a crate under crates/ without an entry fails and says where to add it", () => {
  const violations = findViolations(
    [withDeps("danywhere-new", [dep("serde")])],
    [...ALL_MEMBERS, "danywhere-new"],
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /danywhere-new.*ADAPTER_WORLDS.*scripts\/check-layers\/rules\.ts/,
  );
});

// ---------------------------------------------------------------------------
// R4: the core reaches processes, sockets and files only through ports

const r4 = (text: string) =>
  findViolations([coreWith({ path: `${CORE_DIR}/src/x.rs`, text })], MEMBERS);

test("R4: a nested import of fs and a socket fails, once each", () => {
  const violations = r4("use std::{fs, net::TcpStream};\n");
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /src\/x\.rs:1 names std::fs/);
  assert.match(violations[1], /src\/x\.rs:1 names std::net::TcpStream/);
  assert.match(violations[0], /R4/);
});

test("R4: a renamed import fails", () => {
  const violations = r4(
    'use std::fs as files;\nfn f() { files::read("x"); }\n',
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /x\.rs:1 names std::fs/);
});

test("R4: an import of the module alone fails", () => {
  const violations = r4("use std::net;\n");
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /x\.rs:1 names std::net/);
});

test("R4: paths in code, tokio's modules and disk methods fail", () => {
  const violations = r4(
    [
      "fn f(p: &Path) {",
      '    let _ = std::fs::read("x");',
      "    let _ = tokio::process::Command::new(p);",
      "    let _ = ::tokio::net::TcpListener::bind(a);",
      "    if p.exists() || p.is_file() || p.metadata().is_ok() {}",
      "    let _ = tokio::fs::read(p);",
      "}",
    ].join("\n"),
  );
  assert.equal(violations.length, 7, violations.join("\n"));
  assert.match(violations[0], /x\.rs:2 names std::fs/);
  assert.match(violations[1], /x\.rs:3 names tokio::process/);
  assert.match(violations[2], /x\.rs:4 names tokio::net/);
  assert.match(violations[3], /x\.rs:5 names \.exists\(\)/);
  assert.match(violations[4], /x\.rs:5 names \.is_file\(\)/);
  assert.match(violations[5], /x\.rs:5 names \.metadata\(\)/);
  assert.match(violations[6], /x\.rs:6 names tokio::fs/);
});

test("R4: a cfg(test) module in the middle hides only itself", () => {
  const violations = r4(
    [
      "fn a() {}", // 1
      "#[cfg(test)]", // 2
      "mod tests {", // 3
      "    use std::fs;", // 4
      '    fn t() { std::fs::read("x"); }', // 5
      "}", // 6
      'fn b() { let _ = std::fs::read("y"); }', // 7
      '#[cfg(any(test, feature = "test-support"))]', // 8
      "pub mod testing {", // 9
      "    pub fn bind() { std::net::TcpListener::bind(a); }", // 10
      "}", // 11
      "fn c(p: &Path) -> bool { p.exists() }", // 12
    ].join("\n"),
  );
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /x\.rs:7 names std::fs/);
  assert.match(violations[1], /x\.rs:12 names \.exists\(\)/);
});

test("R4: a file is test code through its parent's mod declaration", () => {
  const core = coreWith(
    file(
      `${CORE_DIR}/src/lib.rs`,
      "#[cfg(test)]",
      "mod helpers;",
      "pub mod a;",
      "pub mod other;",
    ),
    file(`${CORE_DIR}/src/helpers.rs`, "use std::fs;", "mod deep;"),
    file(`${CORE_DIR}/src/helpers/deep.rs`, "use std::net::TcpListener;"),
    file(
      `${CORE_DIR}/src/a/mod.rs`,
      '#[cfg(any(test, feature = "test-support"))]',
      "pub mod fake;",
    ),
    file(`${CORE_DIR}/src/a/fake.rs`, "use std::process::Command;"),
    file(`${CORE_DIR}/src/other.rs`, "use std::fs::File;"),
    file(`${CORE_DIR}/tests/it.rs`, "use std::fs;"),
    file(
      `${CORE_DIR}/build.rs`,
      "use std::fs;",
      'fn main() { let _ = fs::read("x"); }',
    ),
  );
  const violations = findViolations([core], MEMBERS);
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /danywhere-core\/src\/other\.rs:1 names std::fs/);
});

test("R4: the value types of std::net, comments and strings pass", () => {
  assert.deepEqual(
    r4(
      [
        "use std::net::{IpAddr, Ipv4Addr};",
        "use std::net::SocketAddr;",
        "fn f(a: std::net::Ipv6Addr) -> Result<IpAddr, std::net::AddrParseError> { todo!() }",
        "// std::fs::read and p.exists()",
        'const S: &str = "std::process::Command";',
        "fn g(m: &Map) -> bool { m.exists(&k) && fs_like::read() }",
      ].join("\n"),
    ),
    [],
  );
  // An adapter may reach the disk
  const platform: CrateInfo = {
    name: "danywhere-platform",
    tree: [],
    sources: [
      file("src-tauri/crates/danywhere-platform/src/x.rs", "use std::fs;"),
    ],
  };
  assert.deepEqual(findViolations([platform], ALL_MEMBERS), []);
});

// The real list is empty; these made-up breaches keep the mechanism and its
// printed lines covered.
const HOOK = `${CORE_DIR}/src/runs_a_hook.rs`;
const TRANSFER = `${CORE_DIR}/src/reads_a_file.rs`;
const KNOWN: KnownBreach[] = [
  {
    rule: "R4",
    file: HOOK,
    names: ["std::process", "tokio::process", ".is_file()"],
    why: "a hook started as a process from the core",
  },
  {
    rule: "R4",
    file: TRANSFER,
    names: ["std::fs"],
    why: "a file read from the core",
  },
];
const hookFile = (...extra: string[]) =>
  file(
    HOOK,
    "use std::process::Stdio;",
    "use tokio::process::Command;",
    "fn f(hook: &Path) -> bool { hook.is_file() }",
    ...extra,
  );
const transferFile = file(TRANSFER, 'fn r() { std::fs::read_to_string("x"); }');

test("R4: a known breach is excused for what it names and printed", () => {
  const { violations, notes } = checkLayers(
    [coreWith(hookFile(), transferFile)],
    MEMBERS,
    appWith(),
    { ...EMPTY, knownBreaches: KNOWN },
  );
  assert.deepEqual(violations, []);
  const breaches = notes.filter((n) => n.startsWith("known breach: "));
  assert.equal(breaches.length, 2, notes.join("\n"));
  assert.match(
    breaches[0],
    /runs_a_hook\.rs names std::process.*\(R4\): a hook started/,
  );
  assert.match(
    breaches[1],
    /reads_a_file\.rs names std::fs \(R4\): a file read/,
  );
});

test("R4: without known breaches nothing is printed for them", () => {
  const { violations, notes } = checkLayers(
    [coreWith(file(TRANSFER, "fn r() {}"))],
    MEMBERS,
    appWith(),
    EMPTY,
  );
  assert.deepEqual(violations, []);
  assert.deepEqual(
    notes.filter((n) => n.startsWith("known breach: ")),
    [],
  );
});

test("R4: a known breach covers only what it names", () => {
  const violations = findViolations(
    [
      coreWith(
        hookFile("fn s() { std::net::TcpStream::connect(a); }"),
        transferFile,
      ),
    ],
    MEMBERS,
    appWith(),
    { ...EMPTY, knownBreaches: KNOWN },
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /runs_a_hook\.rs:4 names std::net::TcpStream/);
});

test("R4: a known breach without a breach fails", () => {
  const violations = findViolations(
    [coreWith(hookFile(), file(TRANSFER, "fn r() {}"))],
    MEMBERS,
    appWith(),
    { ...EMPTY, knownBreaches: KNOWN },
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /reads_a_file\.rs.*std::fs.*KNOWN_BREACHES/);
});

// ---------------------------------------------------------------------------
// R5: no platform code in the core's logic

const r5 = (...lines: string[]) =>
  findViolations([coreWith(file(`${CORE_DIR}/src/x.rs`, ...lines))], MEMBERS);

test("R5: cfg, cfg_attr and cfg! asking for the platform fail", () => {
  const violations = r5(
    '#[cfg(target_os = "macos")]', // 1
    "fn a() {}", // 2
    "fn b() -> bool { cfg!(windows) }", // 3
    "#[cfg_attr(unix, derive(Debug))]", // 4
    "struct S;", // 5
    "#[cfg(any(", // 6
    '    target_family = "wasm",', // 7
    '    target_arch = "aarch64"', // 8
    "))]", // 9
    "fn c() {}", // 10
    "#![cfg(not(unix))]", // 11
  );
  assert.equal(violations.length, 5, violations.join("\n"));
  assert.match(violations[0], /x\.rs:1 .*target_os/);
  assert.match(violations[1], /x\.rs:3 .*windows/);
  assert.match(violations[2], /x\.rs:4 .*unix/);
  assert.match(violations[3], /x\.rs:6 .*target_family/);
  assert.match(violations[4], /x\.rs:11 .*unix/);
  for (const v of violations) assert.match(v, /R5/);
});

test("R5: other cfgs, test code and adapters pass", () => {
  assert.deepEqual(
    r5(
      '#[cfg(feature = "x")]',
      "fn a() {}",
      '#[cfg_attr(test, path = "windows.rs")]',
      "mod m;",
      'const S: &str = "cfg!(windows)";',
      "// #[cfg(unix)]",
      "#[cfg(test)]",
      "mod tests {",
      "    fn t() -> bool { cfg!(windows) }",
      "}",
    ),
    [],
  );
  const platform: CrateInfo = {
    name: "danywhere-platform",
    tree: [],
    sources: [
      file(
        "src-tauri/crates/danywhere-platform/src/x.rs",
        '#[cfg(target_os = "macos")]',
        "fn a() {}",
      ),
    ],
  };
  assert.deepEqual(findViolations([platform], ALL_MEMBERS), []);
});

// ---------------------------------------------------------------------------
// R6: test-support stays out of release builds

test("R6: a normal or build dependency that turns test-support on fails", () => {
  const violations = findViolations(
    [
      withDeps("danywhere-storage", [
        dep("danywhere-core", "normal", ["test-support"]),
      ]),
      withDeps("danywhere-audio", [
        dep("danywhere-core", "build", ["test-support"]),
      ]),
    ],
    MEMBERS,
  );
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(
    violations[0],
    /danywhere-storage.*danywhere-core.*test-support.*normal dependency/,
  );
  assert.match(violations[1], /danywhere-audio.*build dependency/);
  for (const v of violations) assert.match(v, /R6/);
});

test("R6: the app crate counts too, and so does a default feature", () => {
  const app: CrateInfo = {
    ...appWith(),
    deps: [dep("danywhere-platform", "normal", ["test-support"])],
  };
  const storage: CrateInfo = {
    ...withDeps("danywhere-storage", [dep("danywhere-core")]),
    features: {
      default: ["fakes"],
      fakes: ["danywhere-core/test-support"],
      "test-support": [],
    },
  };
  const audio: CrateInfo = {
    ...withDeps("danywhere-audio", [dep("danywhere-core")]),
    features: { default: ["test-support"], "test-support": [] },
  };
  const violations = findViolations([storage, audio], ALL_MEMBERS, app, EMPTY);
  assert.equal(violations.length, 3, violations.join("\n"));
  assert.match(violations[0], /danywhere-storage.*default/);
  assert.match(violations[1], /danywhere-audio.*default/);
  assert.match(violations[2], /danywhere .*danywhere-platform.*test-support/);
});

test("R6: dev dependencies and a test-support feature of its own pass", () => {
  const storage: CrateInfo = {
    ...withDeps("danywhere-storage", [
      dep("danywhere-core"),
      dep("danywhere-core", "dev", ["test-support"]),
      dep("serde", "normal", ["test-support"]),
    ]),
    features: { "test-support": ["danywhere-core/test-support"] },
  };
  assert.deepEqual(findViolations([storage], MEMBERS), []);
});

// ---------------------------------------------------------------------------
// R7: AppHandle in the app only in commands, wiring and adapters

test("R7: an app file not on the list that names AppHandle fails", () => {
  const violations = findViolations(
    [],
    MEMBERS,
    appWith(
      file(
        "src-tauri/src/new_thing.rs",
        "use tauri::AppHandle;",
        "fn f(app: &AppHandle) {}",
      ),
    ),
    EMPTY,
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /src-tauri\/src\/new_thing\.rs:1 names AppHandle.*APP_HANDLE_FILES/,
  );
});

test("R7: commands, app_ports, lib.rs, listed files, comments and tests pass", () => {
  const violations = findViolations(
    [],
    MEMBERS,
    appWith(
      file(
        "src-tauri/src/lib.rs",
        "use tauri::AppHandle;",
        "#[cfg(test)]",
        "mod tests;",
      ),
      file("src-tauri/src/commands/x.rs", "fn f(app: AppHandle) {}"),
      file(
        "src-tauri/src/app_ports/y.rs",
        "pub struct AppSide(pub AppHandle);",
      ),
      file("src-tauri/src/tray.rs", "fn f(app: &AppHandle) {}"),
      file(
        "src-tauri/src/quiet.rs",
        "/// takes no AppHandle",
        'const S: &str = "AppHandle";',
      ),
      file("src-tauri/src/tests.rs", "fn t(app: AppHandle) {}"),
      file(
        "src-tauri/src/other.rs",
        "#[cfg(test)]",
        "mod t { fn t(app: AppHandle) {} }",
      ),
    ),
    { ...EMPTY, appHandleFiles: { "src-tauri/src/tray.rs": "adapter" } },
  );
  assert.deepEqual(violations, []);
});

test("R7: a listed file that no longer names AppHandle fails", () => {
  const violations = findViolations(
    [],
    MEMBERS,
    appWith(file("src-tauri/src/tray.rs", "fn f() {}")),
    { ...EMPTY, appHandleFiles: { "src-tauri/src/tray.rs": "adapter" } },
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /tray\.rs.*APP_HANDLE_FILES/);
});

test("R7: a crate's AppHandle fails in its build.rs and tests too, not in a block comment", () => {
  const storage: CrateInfo = {
    name: "danywhere-storage",
    tree: [],
    sources: [
      file(
        "src-tauri/crates/danywhere-storage/build.rs",
        "fn main(_: AppHandle) {}",
      ),
      file(
        "src-tauri/crates/danywhere-storage/tests/it.rs",
        "fn t(_: AppHandle) {}",
      ),
      file(
        "src-tauri/crates/danywhere-storage/src/lib.rs",
        "/* without an",
        "   AppHandle */",
        'let s = "x"; let h: AppHandle;',
      ),
    ],
  };
  const violations = findViolations([storage], MEMBERS);
  assert.equal(violations.length, 3, violations.join("\n"));
  assert.match(
    violations[0],
    /^src-tauri\/crates\/danywhere-storage\/build\.rs:1 names AppHandle/,
  );
  assert.match(
    violations[1],
    /^src-tauri\/crates\/danywhere-storage\/tests\/it\.rs:1 names AppHandle/,
  );
  assert.match(
    violations[2],
    /^src-tauri\/crates\/danywhere-storage\/src\/lib\.rs:3 names AppHandle/,
  );
});

// ---------------------------------------------------------------------------
// R8: ceilings for global state and untyped events

const STATE = "src-tauri/src/state.rs";
const r8 = (rules: Partial<Rules>, ...lines: string[]) =>
  checkLayers([], MEMBERS, appWith(file(STATE, ...lines)), {
    ...EMPTY,
    ...rules,
  });

test("R8: global state in a file without an entry fails, every form counted", () => {
  const { violations } = r8(
    {},
    "static A: Mutex<u8> = Mutex::new(0);", // 1
    "static ANSWERED:", // 2
    "    std::sync::LazyLock<Mutex<Answered>> = LazyLock::new(Default::default);", // 3
    "fn f() {", // 4
    "    static REJECTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();", // 5
    "}", // 6
    "thread_local! {", // 7
    "    static ONE: RefCell<u8> = const { RefCell::new(0) };", // 8
    "    static TWO: Cell<u8> = const { Cell::new(0) };", // 9
    "}", // 10
    "static mut COUNT: u32 = 0;", // 11
    "pub(crate) static B: Arc<RwLock<u8>> = todo!();", // 12
    "lazy_static! { static ref C: Mutex<u8> = Mutex::new(0); }", // 13
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /state\.rs has 8 global states .*lines 1, 2, 5, 8, 9, 11, 12, 13.*GLOBAL_STATE_CEILINGS/,
  );
  assert.match(violations[0], /R8/);
});

test("R8: other statics and test code are no global state", () => {
  const { violations } = r8(
    {},
    "static FLAG: AtomicBool = AtomicBool::new(false);",
    'static NAME: &str = "Mutex";',
    "const M: Mutex<u8> = Mutex::new(0);",
    "// static C: Mutex<u8>",
    "#[cfg(test)]",
    "mod tests { static T: Mutex<u8> = Mutex::new(0); }",
  );
  assert.deepEqual(violations, []);
});

test("R8: untyped events counted, a typed event's .emit(app) not", () => {
  const { violations } = r8(
    {},
    'app.emit("check-for-updates", ());', // 1
    'handle.emit_to("recording_overlay", "mic-level", levels);', // 2
    'app.emit_filter("x", p, |t| true);', // 3
    "if let Err(e) = event.emit(app) {}", // 4
    "(RecordingStateEvent { phase })", // 5
    "    .emit(", // 6
    "        &app,", // 7
    "    )", // 8
    "    .ok();", // 9
    "window.emit(", // 10
    '    "overlay-profile",', // 11
    "    profile,", // 12
    ");", // 13
    "Event::new(a, b).emit(&self.app);", // 14
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(
    violations[0],
    /state\.rs has 4 untyped events? .*lines 1, 2, 3, 10.*typed event/,
  );
});

test("R8: more than the ceiling fails, fewer passes with a note", () => {
  const over = r8(
    { globalStateCeilings: { [STATE]: { max: 1, why: "test" } } },
    "static A: Mutex<u8> = Mutex::new(0);",
    "static B: Mutex<u8> = Mutex::new(0);",
  );
  assert.equal(over.violations.length, 1, over.violations.join("\n"));
  assert.match(over.violations[0], /state\.rs has 2 global states.*ceiling.*1/);

  const under = r8(
    { globalStateCeilings: { [STATE]: { max: 3, why: "test" } } },
    "static A: Mutex<u8> = Mutex::new(0);",
  );
  assert.deepEqual(under.violations, []);
  assert.ok(
    under.notes.some((n) =>
      /state\.rs.*1 global state.*ceiling of 3 can be lowered/.test(n),
    ),
    under.notes.join("\n"),
  );
});

// ---------------------------------------------------------------------------
// R8: every event between the backend and the windows is typed

test("R8: an untyped event fails in any file; no list excuses one", () => {
  const { violations } = r8({}, 'app.emit("a", ());');
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /state\.rs has 1 untyped event \(line 1\)/);
  assert.doesNotMatch(violations[0], /CEILINGS/);
});

test("R8: a listener by name counts, a typed event's listen and emit_to don't", () => {
  assert.deepEqual(
    untypedEventLines(
      [
        'app.listen("model-state-changed", move |_| {});', // 1
        'app_handle.listen_any("x", |_| {});', // 2
        'app.once("x", |_| {});', // 3
        'Listener::listen(&app, "x", |_| {});', // 4
        'tauri::Listener::once_any(&app, "x", |_| {});', // 5
        "ModelStateChanged::listen(&app, |_| {});", // 6
        "server.listen(listener).await;", // 7
        "START.once(|| {});", // 8
        'RecordingReady.emit_to(&handle, "recording_overlay");', // 9
        "event.emit_filter(&app, |t| true);", // 10
        'handle.emit_to("recording_overlay", "mic-level", levels);', // 11
      ].join("\n"),
    ),
    [1, 2, 3, 4, 5, 11],
  );
});

test("R8: emit_str and its kin send by a name too, a unit type in a turbofish hides nothing", () => {
  assert.deepEqual(
    untypedEventLines(
      [
        'app.emit_str("x", payload);', // 1
        'app.emit_str_to("main", "x", payload);', // 2
        'app.emit_str_filter("x", payload, |t| true);', // 3
        'Emitter::emit_str(&app, "x", payload);', // 4
        'app.emit::<()>("x", ());', // 5
        "ThemeChanged(theme).emit(&app);", // 6
      ].join("\n"),
    ),
    [1, 2, 3, 4, 5],
  );
});

const OWN = { "log://log": "test" };

test("R8: the windows' listen and emit by name fail, typed ones and Tauri's own pass", () => {
  assert.deepEqual(
    untypedWindowEventLines(
      [
        'import { listen, once as onceEvent, emit } from "@tauri-apps/api/event";', // 1
        'import * as tauriEvent from "@tauri-apps/api/event";', // 2
        'import { events } from "@/bindings";', // 3
        'listen("model-deleted", () => {});', // 4
        'onceEvent("x", () => {});', // 5
        'emit("x");', // 6
        'tauriEvent.listen("x", () => {});', // 7
        'getCurrentWindow().listen("x", () => {});', // 8
        "win.emit(`x`, 1);", // 9
        "events.modelDeleted.listen(() => {});", // 10
        'events.modelDeleted.emit("parakeet");', // 11
        "const once = (f: () => void) => f; once(() => {});", // 12
        '// listen("x", () => {})', // 13
        "const s = 'listen(\"x\", cb)';", // 14
        'listen("log://log", () => {});', // 15
        "getCurrentWindow().onFocusChanged(() => {});", // 16
        "listen(NAME, () => {});", // 17
      ].join("\n"),
      OWN,
    ),
    [4, 5, 6, 7, 8, 9, 17],
  );
});

test("R8: a .ts file is read as TypeScript, not TSX, so a generic arrow hides nothing", () => {
  const code = [
    'import { listen } from "@tauri-apps/api/event";',
    "const id = <T>(x: T) => x;",
    'listen("a", id);',
  ].join("\n");
  assert.deepEqual(untypedWindowEventLines(code, OWN, "src/x.ts"), [3]);
});

test("R8: a window file with an untyped event fails and names its lines", () => {
  const { violations } = checkLayers([], MEMBERS, appWith(), EMPTY, [
    {
      path: "src/x.tsx",
      text: 'import { listen } from "@tauri-apps/api/event";\nlisten("a", () => {});',
    },
    {
      path: "src/y.test.tsx",
      text: 'import { emit } from "@tauri-apps/api/event";\n\nemit("a");',
    },
  ]);
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /^src\/x\.tsx has 1 untyped event \(line 2\)/);
  assert.match(
    violations[1],
    /^src\/y\.test\.tsx has 1 untyped event \(line 3\)/,
  );
});

test("R8: an event type collect_events! doesn't list fails, one listed or in tests passes", () => {
  const { violations } = checkLayers(
    [],
    MEMBERS,
    appWith(
      file(
        "src-tauri/src/lib.rs",
        "fn b() { Builder::new().events(collect_events![",
        "    app_events::Known,",
        "    other::Shown,",
        "]); }",
      ),
      file(
        "src-tauri/src/app_events.rs",
        "#[derive(Clone, Serialize, Type, tauri_specta::Event)]",
        "pub struct Known;",
        "#[derive(Clone, Serialize, Type, Event)]",
        '#[serde(tag = "a")]',
        "pub enum Forgotten { A }",
        "#[derive(Clone, Serialize)]",
        "pub struct Plain;",
        "#[cfg(test)]",
        "mod tests { #[derive(tauri_specta::Event)] struct InTest; }",
      ),
      file(
        "src-tauri/src/other.rs",
        "pub struct Shown;",
        'impl tauri_specta::Event for Shown { const NAME: &\'static str = "x"; }',
        "pub struct Hand;",
        'impl Event for Hand { const NAME: &\'static str = "y"; }',
      ),
    ),
    EMPTY,
  );
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /app_events\.rs:5 .*Forgotten.*collect_events!/);
  assert.match(violations[1], /other\.rs:4 .*Hand.*collect_events!/);
});

test("R8: an entry whose file is gone or has none left fails", () => {
  const { violations } = r8(
    {
      globalStateCeilings: {
        [STATE]: { max: 1, why: "test" },
        "src-tauri/src/gone.rs": { max: 1, why: "test" },
      },
    },
    "fn f() {}",
  );
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /state\.rs.*GLOBAL_STATE_CEILINGS.*none/);
  assert.match(violations[1], /gone\.rs.*GLOBAL_STATE_CEILINGS.*gone/);
});

// ---------------------------------------------------------------------------
// R9: file size

const lines = (n: number) => Array.from({ length: n }, () => "fn f() {}");
const BIG = "src-tauri/crates/danywhere-core/src/big.rs";

test("R9: a file over 2000 lines without an entry fails, test code too", () => {
  const core = coreWith(
    file(BIG, ...lines(2001)),
    file(`${CORE_DIR}/src/fine.rs`, ...lines(2000)),
    file(`${CORE_DIR}/src/x/tests.rs`, ...lines(2001)),
  );
  const violations = findViolations([core], MEMBERS);
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /big\.rs has 2001 lines.*2000.*R9/);
  assert.match(violations[1], /x\/tests\.rs has 2001 lines/);
});

test("R9: a listed file up to its ceiling passes, past it fails", () => {
  const rules = { ...EMPTY, fileSizeCeilings: { [BIG]: 2100 } };
  assert.deepEqual(
    findViolations(
      [coreWith(file(BIG, ...lines(2050)))],
      MEMBERS,
      appWith(),
      rules,
    ),
    [],
  );
  const violations = findViolations(
    [coreWith(file(BIG, ...lines(2101)))],
    MEMBERS,
    appWith(),
    rules,
  );
  assert.equal(violations.length, 1, violations.join("\n"));
  assert.match(violations[0], /big\.rs has 2101 lines.*ceiling of 2100/);
});

test("R9: an entry whose file is gone or has 2000 lines or fewer fails", () => {
  const rules = {
    ...EMPTY,
    fileSizeCeilings: { [BIG]: 2100, "src-tauri/src/gone.rs": 2500 },
  };
  const violations = findViolations(
    [coreWith(file(BIG, ...lines(1990)))],
    MEMBERS,
    appWith(),
    rules,
  );
  assert.equal(violations.length, 2, violations.join("\n"));
  assert.match(violations[0], /big\.rs.*1990 lines.*FILE_SIZE_CEILINGS/);
  assert.match(violations[1], /gone\.rs.*FILE_SIZE_CEILINGS/);
});

// ---------------------------------------------------------------------------
// Test code as scanCrate sees it

test("scanCrate: an inline test module's own files are test code", () => {
  const files = scanCrate(CORE_DIR, [
    file(
      `${CORE_DIR}/src/lib.rs`,
      "mod a {",
      "    #[cfg(test)]",
      "    mod t;",
      "}",
    ),
    file(`${CORE_DIR}/src/a/t.rs`, "use std::fs;"),
    file(`${CORE_DIR}/src/b.rs`, "#![cfg(test)]", "use std::fs;"),
  ]);
  assert.deepEqual(
    files.map((f) => [f.rel, f.test]),
    [
      ["src/lib.rs", false],
      ["src/a/t.rs", true],
      ["src/b.rs", true],
    ],
  );
});

// ---------------------------------------------------------------------------
// Test code by the structure of its cfg predicate, #[path] test modules,
// and events in the other spelling

test("isTestCfg: a predicate that can only hold under test is test code", () => {
  for (const attribute of [
    "cfg(test)",
    "cfg(all(test, unix))",
    'cfg(all(test, target_os = "macos"))',
    "cfg(all(unix, test))",
    'cfg(any(test, feature = "test-support"))',
    'cfg(any(feature = "test-support", test))',
    "cfg(any(all(test, unix), all(test, windows)))",
    "cfg(all(any(test, all(test, windows)), unix))",
    "cfg( all ( test , unix ) )",
    'cfg(feature = "test-support")',
  ]) {
    assert.equal(isTestCfg(attribute), true, attribute);
  }
  for (const attribute of [
    "cfg(any(test, windows))",
    "cfg(not(test))",
    "cfg(all(not(test), unix))",
    "cfg_attr(test, derive(Debug))",
    "cfg(any())",
    "cfg(all())",
    'cfg(feature = "test")',
    "cfg(unix)",
    "allow(dead_code)",
    "cfg(testing)",
  ]) {
    assert.equal(isTestCfg(attribute), false, attribute);
  }
});

test("R4/R5: code under cfg(all(test, …)) is test code, cfg(any(test, windows)) isn't", () => {
  const violations = r4(
    [
      "#[cfg(all(test, unix))]", // 1
      "mod unix_tests { use std::fs; }", // 2
      '#[cfg(all(test, target_os = "macos"))]', // 3
      'fn t() { std::process::Command::new("x"); }', // 4
      "#[cfg(any(all(test, unix), all(test, windows)))]", // 5
      "mod both { use std::net::TcpStream; }", // 6
      "#[cfg(any(test, windows))]", // 7
      'fn w() { std::fs::read("y"); }', // 8
      "#[cfg(not(test))]", // 9
      'fn n() { std::fs::read("z"); }', // 10
    ].join("\n"),
  );
  assert.equal(violations.length, 3, violations.join("\n"));
  const found = violations.join("\n");
  assert.match(found, /x\.rs:7 asks cfg for windows/);
  assert.match(found, /x\.rs:8 names std::fs/);
  assert.match(found, /x\.rs:10 names std::fs/);
});

test("scanCrate: a test module with #[path] makes its file test code, relative to the file's folder", () => {
  const files = scanCrate(CORE_DIR, [
    file(`${CORE_DIR}/src/lib.rs`, "pub mod coord;", "pub mod plain;"),
    file(
      `${CORE_DIR}/src/coord/tap.rs`,
      "fn a() {}",
      "#[cfg(test)]",
      '#[path = "tap_tests.rs"]',
      "mod tests;",
    ),
    file(`${CORE_DIR}/src/coord/tap_tests.rs`, "use std::fs;", "mod sub;"),
    file(`${CORE_DIR}/src/coord/sub.rs`, "use std::fs;"),
    file(
      `${CORE_DIR}/src/plain.rs`,
      '#[path = "elsewhere.rs"]',
      "#[cfg(all(test, unix))]",
      "mod t;",
      '#[path = "real.rs"]',
      "mod r;",
    ),
    file(`${CORE_DIR}/src/elsewhere.rs`, "use std::fs;"),
    file(`${CORE_DIR}/src/real.rs`, "use std::fs;"),
    file(`${CORE_DIR}/src/plain/t.rs`, "use std::fs;"),
  ]);
  assert.deepEqual(
    files.map((f) => [f.rel, f.test]),
    [
      ["src/lib.rs", false],
      ["src/coord/tap.rs", false],
      ["src/coord/tap_tests.rs", true],
      ["src/coord/sub.rs", true],
      ["src/plain.rs", false],
      ["src/elsewhere.rs", true],
      ["src/real.rs", false],
      ["src/plain/t.rs", false],
    ],
  );
});

test("scanCrate: #[path] inside an inline module is relative to the module's folder", () => {
  const files = scanCrate(CORE_DIR, [
    file(
      `${CORE_DIR}/src/a.rs`,
      "mod inner {",
      "    #[cfg(test)]",
      '    #[path = "t.rs"]',
      "    mod tests;",
      "}",
    ),
    file(`${CORE_DIR}/src/a/inner/t.rs`, "use std::fs;"),
    file(`${CORE_DIR}/src/t.rs`, "use std::fs;"),
  ]);
  assert.deepEqual(
    files.map((f) => [f.rel, f.test]),
    [
      ["src/a.rs", false],
      ["src/a/inner/t.rs", true],
      ["src/t.rs", false],
    ],
  );
});

test("R8: a comma between generic arguments is no second argument", () => {
  assert.deepEqual(
    untypedEventLines(
      [
        "event.emit(pick::<A, B>(app));", // 1
        "event.emit(Vec::<(u8, u8)>::new());", // 2
        "e.emit(f::<A, B>(app), payload);", // 3
        "e.emit(a < b, c);", // 4
        "e.emit(x.cmp::<A>(&y) as u8 >> 2);", // 5
      ].join("\n"),
    ),
    [3, 4],
  );
});

test("R8: Emitter::emit, emit_to and emit_filter count, a typed event's own emit doesn't", () => {
  assert.deepEqual(
    untypedEventLines(
      [
        'Emitter::emit(&app, "name", payload);', // 1
        'tauri::Emitter::emit(&app, "name", payload);', // 2
        '<AppHandle as Emitter<_>>::emit(&app, "n", p);', // 3
        'Emitter::emit_to(&app, "main", "n", p);', // 4
        'tauri::Emitter::emit_filter(&app, "n", p, |t| true);', // 5
        "SomeEvent::emit(&event, &app);", // 6
        "<SomeEvent as Event>::emit(&event, &app);", // 7
        "MyEmitter::emit(&a, b);", // 8
        "Emitter :: emit (", // 9
        "    &app,", // 10
        '    "n", p);', // 11
      ].join("\n"),
    ),
    [1, 2, 3, 4, 5, 9],
  );
});

if (failed.length > 0) {
  console.error(`check-layers: ${failed.length} failed, ${passed} passed:`);
  for (const name of failed) console.error(`  - ${name}`);
  process.exit(1);
}
console.log(`check-layers: all ${passed} checks passed`);
