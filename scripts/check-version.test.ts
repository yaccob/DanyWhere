// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-version.test.ts
//
// The rules of scripts/check-version.ts on made-up repositories, so each
// kind of place is seen to be found when it alone names another version.
import assert from "node:assert/strict";
import { checkVersions, type Repo } from "./check-version";

/** A repository from its files, by path from the root. */
function repo(files: Record<string, string>): Repo {
  return {
    read: (path) => files[path] ?? null,
    list: (dir) => {
      const prefix = `${dir}/`;
      const names = Object.keys(files)
        .filter((path) => path.startsWith(prefix))
        .map((path) => path.slice(prefix.length).split("/")[0]);
      return [...new Set(names)].sort();
    },
  };
}

const crateToml = (name: string, version: string | null) =>
  [
    "[package]",
    `name = "${name}"`,
    ...(version === null ? [] : [`version = "${version}"`]),
    'edition = "2021"',
    "",
    "[dependencies]",
    'serde = { version = "1.0.0" }',
    "",
  ].join("\n");

const lockEntry = (name: string, version: string, source?: string) =>
  [
    "[[package]]",
    `name = "${name}"`,
    `version = "${version}"`,
    ...(source ? [`source = "${source}"`] : []),
    "",
  ].join("\n");

const REGISTRY = "registry+https://github.com/rust-lang/crates.io-index";

const readme = (version: string, tagVersion = version, fileVersion = version) =>
  [
    "# DanyWhere",
    "",
    "> Status: early. The Windows builds are new since 0.1.2.",
    "",
    `The download links below are for DanyWhere ${version}; all releases are on the releases page.`,
    "",
    `1. Download [DanyWhere_${fileVersion}_aarch64.dmg](https://github.com/yaccob/DanyWhere/releases/download/danywhere-v${tagVersion}/DanyWhere_${fileVersion}_aarch64.dmg) (Apple silicon).`,
    `| rpm | [DanyWhere-${version}-1.x86_64.rpm](https://github.com/yaccob/DanyWhere/releases/download/danywhere-v${version}/DanyWhere-${version}-1.x86_64.rpm) |`,
    "",
    `   sudo apt install ./DanyWhere_${version}_amd64.deb`,
    "",
    "Start it with `DANYWHERE_GDK_BACKEND=x11` (up to 0.6.2 the variable is `HANDY_GDK_BACKEND`).",
    "",
  ].join("\n");

/** A repository in which every place names 1.2.3: the app, a crate found
 * through `crates/*`, one named by its path, and a registry crate of the
 * same name as one of ours in the lockfile. */
function files(): Record<string, string> {
  return {
    "src-tauri/tauri.conf.json": JSON.stringify(
      { productName: "DanyWhere", version: "1.2.3", build: {} },
      null,
      2,
    ),
    "src-tauri/tauri.linux.conf.json": JSON.stringify({ bundle: {} }),
    "package.json": JSON.stringify({ name: "handy-app", version: "1.2.3" }),
    "src-tauri/Cargo.toml": [
      crateToml("danywhere", "1.2.3"),
      "[workspace]",
      'members = ["crates/*", "tools/extra"]',
      'exclude = ["crates/scratch"]',
      "",
    ].join("\n"),
    "src-tauri/crates/danywhere-core/Cargo.toml": crateToml(
      "danywhere-core",
      "1.2.3",
    ),
    "src-tauri/crates/danywhere-core/src/lib.rs": "",
    "src-tauri/crates/README.md": "not a crate",
    "src-tauri/crates/scratch/Cargo.toml": crateToml("scratch", "0.0.1"),
    "src-tauri/tools/extra/Cargo.toml": crateToml("danywhere-extra", "1.2.3"),
    "src-tauri/Cargo.lock": [
      "version = 4",
      "",
      lockEntry("danywhere", "1.2.3"),
      lockEntry("danywhere-core", "1.2.3"),
      lockEntry("danywhere-extra", "1.2.3"),
      lockEntry("danywhere-core", "0.1.0", REGISTRY),
      lockEntry("serde", "1.0.0", REGISTRY),
    ].join("\n"),
    "README.md": readme("1.2.3"),
  };
}

const problemsOf = (changes: Record<string, string | null>) => {
  const all: Record<string, string> = files();
  for (const [path, text] of Object.entries(changes)) {
    if (text === null) delete all[path];
    else all[path] = text;
  }
  return checkVersions(repo(all)).problems;
};

const NOT = "not 1.2.3 as src-tauri/tauri.conf.json";

// every place names the version that counts
{
  const result = checkVersions(repo(files()));
  assert.deepEqual(result.problems, []);
  assert.equal(result.version, "1.2.3");
  // package.json, three crates in Cargo.toml and in Cargo.lock, and the
  // README's sentence, two tags and three file names
  assert.equal(result.places, 1 + 3 + 3 + 6);
}

// package.json
{
  assert.deepEqual(
    problemsOf({
      "package.json": JSON.stringify({ name: "handy-app", version: "1.2.2" }),
    }),
    [`package.json: version 1.2.2, ${NOT}`],
  );
  assert.deepEqual(
    problemsOf({ "package.json": JSON.stringify({ name: "handy-app" }) }),
    ["package.json: names no version"],
  );
}

// a crate's Cargo.toml: the app's, one found through a glob, one named by
// its path
{
  assert.deepEqual(
    problemsOf({
      "src-tauri/Cargo.toml": files()["src-tauri/Cargo.toml"].replace(
        'version = "1.2.3"',
        'version = "1.2.4"',
      ),
    }),
    [`src-tauri/Cargo.toml: crate danywhere has version 1.2.4, ${NOT}`],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/crates/danywhere-core/Cargo.toml": crateToml(
        "danywhere-core",
        "1.2.2",
      ),
    }),
    [
      `src-tauri/crates/danywhere-core/Cargo.toml: crate danywhere-core has version 1.2.2, ${NOT}`,
    ],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/tools/extra/Cargo.toml": crateToml("danywhere-extra", "1.0.0"),
    }),
    [
      `src-tauri/tools/extra/Cargo.toml: crate danywhere-extra has version 1.0.0, ${NOT}`,
    ],
  );
  // a new crate is a member through the glob, without a list to extend
  assert.deepEqual(
    problemsOf({
      "src-tauri/crates/danywhere-new/Cargo.toml": crateToml(
        "danywhere-new",
        "0.1.0",
      ),
    }),
    [
      `src-tauri/crates/danywhere-new/Cargo.toml: crate danywhere-new has version 0.1.0, ${NOT}`,
      "src-tauri/Cargo.lock: no entry for crate danywhere-new",
    ],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/crates/danywhere-core/Cargo.toml": crateToml(
        "danywhere-core",
        null,
      ),
    }),
    [
      "src-tauri/crates/danywhere-core/Cargo.toml: crate danywhere-core names no version of its own",
    ],
  );
  assert.deepEqual(problemsOf({ "src-tauri/tools/extra/Cargo.toml": null }), [
    "src-tauri/Cargo.toml: workspace member tools/extra has no Cargo.toml",
  ]);
}

// a crate's entry in Cargo.lock
{
  const lock = files()["src-tauri/Cargo.lock"];
  assert.deepEqual(
    problemsOf({
      "src-tauri/Cargo.lock": lock.replace(
        lockEntry("danywhere-extra", "1.2.3"),
        lockEntry("danywhere-extra", "1.2.2"),
      ),
    }),
    [`src-tauri/Cargo.lock: crate danywhere-extra has version 1.2.2, ${NOT}`],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/Cargo.lock": lock.replace(
        lockEntry("danywhere-core", "1.2.3"),
        "",
      ),
    }),
    ["src-tauri/Cargo.lock: no entry for crate danywhere-core"],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/Cargo.lock": lock + "\n" + lockEntry("danywhere", "1.2.3"),
    }),
    ["src-tauri/Cargo.lock: 2 entries for crate danywhere, one expected"],
  );
}

// README.md: the version the downloads are for, a release's tag in a link, a
// package's file name
{
  assert.deepEqual(
    problemsOf({
      "README.md": readme("1.2.3").replace(
        "links below are for DanyWhere 1.2.3",
        "links below are for DanyWhere 1.2.2",
      ),
    }),
    [`README.md:5: "for DanyWhere 1.2.2" names 1.2.2, ${NOT}`],
  );
  assert.deepEqual(problemsOf({ "README.md": readme("1.2.3", "1.2.2") }), [
    `README.md:7: release tag danywhere-v1.2.2 names 1.2.2, ${NOT}`,
  ]);
  assert.deepEqual(
    problemsOf({ "README.md": readme("1.2.3", "1.2.3", "1.2.2") }),
    [`README.md:7: DanyWhere_1.2.2_aarch64.dmg names 1.2.2, ${NOT}`],
  );
  assert.deepEqual(
    problemsOf({
      "README.md": readme("1.2.3").replace(
        "./DanyWhere_1.2.3_amd64.deb",
        "./DanyWhere_1.2.0_amd64.deb",
      ),
    }),
    [`README.md:10: DanyWhere_1.2.0_amd64.deb names 1.2.0, ${NOT}`],
  );
  assert.deepEqual(
    problemsOf({ "README.md": "# DanyWhere\n\nNo downloads here.\n" }),
    ["README.md: names no release to download"],
  );
}

// src-tauri/tauri.conf.json is the one place the version counts from
{
  assert.deepEqual(
    problemsOf({
      "src-tauri/tauri.conf.json": JSON.stringify({ productName: "x" }),
    }),
    [
      "src-tauri/tauri.conf.json: names no version, and it is the one that counts",
    ],
  );
  assert.deepEqual(
    problemsOf({
      "src-tauri/tauri.linux.conf.json": JSON.stringify({ version: "1.2.3" }),
    }),
    [
      "src-tauri/tauri.linux.conf.json: names a version of its own (1.2.3); src-tauri/tauri.conf.json is the one place for it",
    ],
  );
}

// every place that differs is named, not only the first
{
  assert.deepEqual(
    problemsOf({
      "package.json": JSON.stringify({ name: "handy-app", version: "1.2.4" }),
      "src-tauri/crates/danywhere-core/Cargo.toml": crateToml(
        "danywhere-core",
        "1.2.4",
      ),
      "src-tauri/Cargo.lock": files()["src-tauri/Cargo.lock"].replaceAll(
        'version = "1.2.3"',
        'version = "1.2.4"',
      ),
      "README.md": readme("1.2.4"),
    }),
    [
      `package.json: version 1.2.4, ${NOT}`,
      `src-tauri/crates/danywhere-core/Cargo.toml: crate danywhere-core has version 1.2.4, ${NOT}`,
      `src-tauri/Cargo.lock: crate danywhere has version 1.2.4, ${NOT}`,
      `src-tauri/Cargo.lock: crate danywhere-core has version 1.2.4, ${NOT}`,
      `src-tauri/Cargo.lock: crate danywhere-extra has version 1.2.4, ${NOT}`,
      `README.md:5: "for DanyWhere 1.2.4" names 1.2.4, ${NOT}`,
      `README.md:7: release tag danywhere-v1.2.4 names 1.2.4, ${NOT}`,
      `README.md:7: DanyWhere_1.2.4_aarch64.dmg names 1.2.4, ${NOT}`,
      `README.md:8: release tag danywhere-v1.2.4 names 1.2.4, ${NOT}`,
      `README.md:8: DanyWhere-1.2.4-1.x86_64.rpm names 1.2.4, ${NOT}`,
      `README.md:10: DanyWhere_1.2.4_amd64.deb names 1.2.4, ${NOT}`,
    ],
  );
}

console.log("check-version: all checks passed");
