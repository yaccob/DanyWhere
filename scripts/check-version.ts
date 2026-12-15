// scripts/check-version.ts — Every place names DanyWhere's one version
//
// DanyWhere's version stands in many files, and a release raises it in all
// of them in one commit. A place that was forgotten builds a package whose
// name, updater entry or `--version` says the old number, or a README whose
// download links lead to the last release but one. This check compares every
// place with the version that counts, the one in src-tauri/tauri.conf.json
// (Tauri names the packages and the updater's entries after it):
//
//   - package.json's `version`;
//   - the `version` in the Cargo.toml of each crate of the Cargo workspace:
//     the app's (src-tauri/Cargo.toml) and every member that the workspace's
//     `members` names, a glob such as `crates/*` read on disk, so that a new
//     crate is covered without a list to extend;
//   - each of those crates' entry in src-tauri/Cargo.lock (the entry without
//     a `source`; a registry crate of the same name is another crate);
//   - in README.md, the sentence that says which version the download links
//     are for, the release tag in every download link, and every package
//     file name (`DanyWhere_<version>_…`, `DanyWhere-<version>-…`).
//
// A place that names no version, a crate with no entry or with two in the
// lockfile, and a `version` in a platform's tauri.<os>.conf.json (which
// would win over the one that counts on that platform) are messages of
// their own. Every place that differs is named, not only the first.
//
// README.md follows in the same commit: every version raise in the history
// changed it together with tauri.conf.json, so it may not name an older one.
//
// Run with:
//   bun run check:version

import { TOML } from "bun";
import { existsSync, readdirSync, readFileSync } from "fs";
import { join, resolve } from "path";

/** What the check reads of a repository, by paths from its root. */
export type Repo = {
  /** A file's text, or null when there is none. */
  read(path: string): string | null;
  /** The names of the files and folders in a folder. */
  list(dir: string): string[];
};

export type VersionCheck = {
  /** The version that counts, or null when tauri.conf.json names none. */
  version: string | null;
  /** How many places were compared with it. */
  places: number;
  /** One line per place that differs or is missing. */
  problems: string[];
};

const TAURI_CONF = "src-tauri/tauri.conf.json";
const WORKSPACE = "src-tauri";
const WORKSPACE_TOML = `${WORKSPACE}/Cargo.toml`;
const CARGO_LOCK = `${WORKSPACE}/Cargo.lock`;
const README = "README.md";

type Toml = { [key: string]: unknown };
const isTable = (value: unknown): value is Toml =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const strings = (value: unknown): string[] =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];

/** A member pattern of the workspace as a test of a folder's path; `*` and
 * `?` stand for any characters but a slash, as in Cargo's globs. */
function memberPattern(pattern: string): RegExp {
  const escaped = pattern
    .split("")
    .map((c) =>
      c === "*"
        ? "[^/]*"
        : c === "?"
          ? "[^/]"
          : c.replace(/[.+^${}()|[\]\\]/g, "\\$&"),
    )
    .join("");
  return new RegExp(`^${escaped}$`);
}

/** The folders, relative to the workspace, that a member pattern names.
 * A pattern without a wildcard is the folder itself, there or not. */
function membersOf(repo: Repo, pattern: string): string[] {
  const clean = pattern.replace(/\/+$/, "");
  if (!/[*?[]/.test(clean)) return [clean];
  const parts = clean.split("/");
  let found = [""];
  for (const part of parts) {
    const test = memberPattern(part);
    found = found.flatMap((dir) =>
      repo
        .list(dir ? `${WORKSPACE}/${dir}` : WORKSPACE)
        .filter((name) => test.test(name))
        .map((name) => (dir ? `${dir}/${name}` : name)),
    );
  }
  // a glob takes only the folders that hold a crate, as Cargo does
  return found.filter(
    (dir) => repo.read(`${WORKSPACE}/${dir}/Cargo.toml`) !== null,
  );
}

/** The README's places that name a version: the sentence the downloads are
 * for, the release tags in links, the packages' file names. */
function readmePlaces(
  text: string,
): { line: number; text: string; version: string }[] {
  const places: { line: number; text: string; version: string }[] = [];
  text.split("\n").forEach((line, index) => {
    const seen = new Set<string>();
    const add = (shown: string, version: string) => {
      if (seen.has(shown)) return;
      seen.add(shown);
      places.push({ line: index + 1, text: shown, version });
    };
    for (const m of line.matchAll(/\bfor DanyWhere (\d+\.\d+\.\d+)\b/g)) {
      add(`"${m[0]}"`, m[1]);
    }
    for (const m of line.matchAll(
      /\/releases\/download\/([\w.-]*?v(\d+\.\d+\.\d+))\//g,
    )) {
      add(`release tag ${m[1]}`, m[2]);
    }
    for (const m of line.matchAll(
      /\bDanyWhere[_-](\d+\.\d+\.\d+)[_-][^\s/()[\]`'"]*/g,
    )) {
      add(m[0], m[1]);
    }
  });
  return places;
}

/** Every place of `repo` compared with tauri.conf.json's version. */
export function checkVersions(repo: Repo): VersionCheck {
  const problems: string[] = [];
  let places = 0;

  const conf = repo.read(TAURI_CONF);
  const version =
    conf === null ? null : (JSON.parse(conf) as { version?: unknown }).version;
  if (typeof version !== "string") {
    return {
      version: null,
      places,
      problems: [
        `${TAURI_CONF}: names no version, and it is the one that counts`,
      ],
    };
  }
  const differs = (found: string) =>
    `${found}, not ${version} as ${TAURI_CONF}`;

  // a platform's file is merged over tauri.conf.json and would win there
  for (const name of repo.list(WORKSPACE)) {
    if (
      !/^tauri\.[\w-]+\.conf\.json$/.test(name) ||
      name === "tauri.conf.json"
    ) {
      continue;
    }
    const text = repo.read(`${WORKSPACE}/${name}`);
    const own = text === null ? undefined : (JSON.parse(text) as Toml).version;
    if (own !== undefined) {
      problems.push(
        `${WORKSPACE}/${name}: names a version of its own (${String(own)}); ${TAURI_CONF} is the one place for it`,
      );
    }
  }

  const pkg = repo.read("package.json");
  const pkgVersion =
    pkg === null ? undefined : (JSON.parse(pkg) as Toml).version;
  places++;
  if (typeof pkgVersion !== "string") {
    problems.push("package.json: names no version");
  } else if (pkgVersion !== version) {
    problems.push(`package.json: version ${differs(pkgVersion)}`);
  }

  // the workspace's crates: the app at its root, and its members
  const workspaceText = repo.read(WORKSPACE_TOML);
  const workspace =
    workspaceText === null ? {} : (TOML.parse(workspaceText) as Toml);
  const settings = isTable(workspace.workspace) ? workspace.workspace : {};
  const excluded = new Set(
    strings(settings.exclude).map((p) => p.replace(/\/+$/, "")),
  );
  const dirs = [
    ...(isTable(workspace.package) ? [""] : []),
    ...strings(settings.members).flatMap((pattern) => membersOf(repo, pattern)),
  ].filter(
    (dir, index, all) => !excluded.has(dir) && all.indexOf(dir) === index,
  );

  const crates: string[] = [];
  for (const dir of dirs) {
    const path = dir ? `${WORKSPACE}/${dir}/Cargo.toml` : WORKSPACE_TOML;
    const text = dir ? repo.read(path) : workspaceText;
    if (text === null) {
      problems.push(
        `${WORKSPACE_TOML}: workspace member ${dir} has no Cargo.toml`,
      );
      continue;
    }
    const manifest = TOML.parse(text) as Toml;
    const pkgTable = isTable(manifest.package) ? manifest.package : {};
    const name = typeof pkgTable.name === "string" ? pkgTable.name : dir;
    crates.push(name);
    places++;
    if (typeof pkgTable.version !== "string") {
      problems.push(`${path}: crate ${name} names no version of its own`);
    } else if (pkgTable.version !== version) {
      problems.push(
        `${path}: crate ${name} has version ${differs(pkgTable.version)}`,
      );
    }
  }

  const lockText = repo.read(CARGO_LOCK);
  const lock = lockText === null ? {} : (TOML.parse(lockText) as Toml);
  const entries = (Array.isArray(lock.package) ? lock.package : []).filter(
    (entry): entry is Toml => isTable(entry) && !("source" in entry),
  );
  for (const name of crates) {
    const own = entries.filter((entry) => entry.name === name);
    if (own.length === 0) {
      problems.push(`${CARGO_LOCK}: no entry for crate ${name}`);
      continue;
    }
    if (own.length > 1) {
      problems.push(
        `${CARGO_LOCK}: ${own.length} entries for crate ${name}, one expected`,
      );
      continue;
    }
    places++;
    if (own[0].version !== version) {
      problems.push(
        `${CARGO_LOCK}: crate ${name} has version ${differs(String(own[0].version))}`,
      );
    }
  }

  const readme = readmePlaces(repo.read(README) ?? "");
  if (!readme.some((place) => place.text.startsWith("release tag"))) {
    problems.push(`${README}: names no release to download`);
  }
  for (const place of readme) {
    places++;
    if (place.version !== version) {
      problems.push(
        `${README}:${place.line}: ${place.text} names ${differs(place.version)}`,
      );
    }
  }

  return { version, places, problems };
}

function main() {
  const root = resolve(import.meta.dir, "..");
  const repo: Repo = {
    read: (path) => {
      const full = join(root, path);
      return existsSync(full) ? readFileSync(full, "utf8") : null;
    },
    list: (dir) => {
      const full = join(root, dir);
      return existsSync(full) ? readdirSync(full).sort() : [];
    },
  };
  const { version, places, problems } = checkVersions(repo);
  if (problems.length > 0) {
    for (const problem of problems) console.error(problem);
    console.error(
      `\ncheck-version: ${problems.length} place(s) differ from ${TAURI_CONF}${version ? ` (${version})` : ""}. The places and why are at the top of scripts/check-version.ts.`,
    );
    process.exit(1);
  }
  console.log(
    `check-version: ${version} in ${TAURI_CONF} and ${places} other places`,
  );
}

if (import.meta.main) main();
