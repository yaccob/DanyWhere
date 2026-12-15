// scripts/check-layers.ts — Keep the backend's crates in their layers
//
// The Rust backend is split into layers (AGENTS.md, "Architecture"):
// `danywhere-core` holds the domain logic and its ports, the adapter crates
// under `src-tauri/crates/` talk to the outside world, and the app crate
// (`src-tauri/`) wires them to Tauri. This check fails when a crate reaches
// past its layer:
//
//   - danywhere-core: no Tauri, UI, network, audio, speech engine, key or
//     clipboard library and no database anywhere in its normal dependencies
//     (all targets), and no OS binding (windows, libc, objc2, …) as a direct
//     dependency (std-level crates such as tokio pull windows-sys in on
//     Windows, which is fine).
//   - every adapter crate: no Tauri anywhere in its normal dependencies.
//   - every crate under crates/: no other workspace crate except
//     danywhere-core, and danywhere-audio and danywhere-storage for
//     danywhere-transcription; danywhere-server, the program beside the
//     app, may name danywhere-transcription and with it those two, and
//     danywhere-llm, which itself names the core only.
//   - no `AppHandle` in the code under crates/ (comments don't count).
//
// Run with:
//   bun run check:layers
//
// New crates under src-tauri/crates/ are checked without changing this file.

import { readdirSync, readFileSync, statSync } from "fs";
import { join, relative, resolve } from "path";

import {
  ADAPTER_FORBIDDEN_ANYWHERE,
  ALLOWED_ADAPTER_EDGES,
  CORE,
  CORE_FORBIDDEN_ANYWHERE,
  CORE_FORBIDDEN_DIRECT,
  type DepKind,
  RULES,
  type Rules,
} from "./check-layers/rules";
import { type SourceFile } from "./check-layers/rust-source";

export { ALLOWED_ADAPTER_EDGES, CORE };

export type TreeNode = {
  depth: number;
  name: string;
  chain: string[];
  /** The kind of the root's own edge on the way (parseKindTree only). */
  kind?: DepKind;
};

/** A direct dependency as `cargo metadata --no-deps` lists it. */
export type DirectDep = {
  name: string;
  kind: DepKind;
  /** `cfg(…)` or a target triple; null on every target. */
  target: string | null;
  features: string[];
};

export type CrateInfo = {
  name: string;
  /** The crate's folder from the repository's root; by default
   *  `src-tauri/crates/<name>`. */
  dir?: string;
  /** `cargo tree -e normal --target all --prefix depth --format {p}` */
  tree: TreeNode[];
  /** `cargo tree -e normal,build,dev --target all --format {p}`, parsed
   *  with parseKindTree; unchecked when absent. */
  kindTree?: TreeNode[];
  /** Direct dependencies; unchecked when absent. */
  deps?: DirectDep[];
  /** The crate's features; unchecked when absent. */
  features?: Record<string, string[]>;
  /** The crate's .rs files: path from the repository's root, and text. */
  sources: SourceFile[];
};

/** STUB */
export function parseKindTree(_text: string): TreeNode[] {
  return [];
}

/** Parses `cargo tree --prefix depth --format {p}` into nodes with their
 *  chain from the root, e.g. ["danywhere-core", "tokio", "windows-sys"]. */
export function parseTree(text: string): TreeNode[] {
  const nodes: TreeNode[] = [];
  const stack: string[] = [];
  for (const line of text.split("\n")) {
    const match = /^(\d+)(\S+)/.exec(line.trim());
    if (!match) continue;
    const depth = Number(match[1]);
    const name = match[2];
    stack.length = depth;
    stack.push(name);
    nodes.push({ depth, name, chain: [...stack] });
  }
  return nodes;
}

/** Lines that name `AppHandle` outside a `//` comment. */
export function appHandleLines(text: string): number[] {
  const lines: number[] = [];
  text.split("\n").forEach((line, index) => {
    const code = line.split("//")[0];
    if (/\bAppHandle\b/.test(code)) lines.push(index + 1);
  });
  return lines;
}

export type CheckResult = {
  violations: string[];
  /** Lines every run prints: the known breaches, ceilings to lower. */
  notes: string[];
};

/** Every layer violation of `crates`, one message each; `members` are the
 *  workspace's package names (the app crate included). With `app` the
 *  whole workspace is described, and entries of the lists that match
 *  nothing fail too. */
export function findViolations(
  crates: CrateInfo[],
  members: string[],
  app?: CrateInfo,
  rules: Rules = RULES,
): string[] {
  return checkLayers(crates, members, app, rules).violations;
}

/** STUB */
export function checkLayers(
  crates: CrateInfo[],
  members: string[],
  _app?: CrateInfo,
  _rules: Rules = RULES,
): CheckResult {
  return { violations: oldViolations(crates, members), notes: [] };
}

function oldViolations(crates: CrateInfo[], members: string[]): string[] {
  const violations: string[] = [];
  for (const crate of crates) {
    const isCore = crate.name === CORE;
    const allowedMembers = new Set([
      crate.name,
      CORE,
      ...(ALLOWED_ADAPTER_EDGES[crate.name] ?? []),
    ]);
    const anywhere = isCore
      ? CORE_FORBIDDEN_ANYWHERE
      : ADAPTER_FORBIDDEN_ANYWHERE;
    const reported = new Set<string>();
    const report = (message: string) => {
      if (reported.has(message)) return;
      reported.add(message);
      violations.push(message);
    };

    for (const node of crate.tree) {
      if (node.depth === 0) continue;
      const path = node.chain.join(" -> ");
      if (anywhere.some((pattern) => pattern.test(node.name))) {
        report(`${crate.name} depends on ${node.name} (${path})`);
      }
      if (
        isCore &&
        node.depth === 1 &&
        CORE_FORBIDDEN_DIRECT.some((pattern) => pattern.test(node.name))
      ) {
        report(`${crate.name} names the OS binding ${node.name} directly`);
      }
      if (members.includes(node.name) && !allowedMembers.has(node.name)) {
        report(
          `${crate.name} depends on the workspace crate ${node.name} (${path})`,
        );
      }
    }

    for (const source of crate.sources) {
      for (const line of appHandleLines(source.text)) {
        report(`${source.path}:${line} names AppHandle`);
      }
    }
  }
  return violations;
}

function run(command: string[], cwd: string): string {
  const result = Bun.spawnSync(command, { cwd, stderr: "pipe" });
  if (result.exitCode !== 0) {
    console.error(`${command.join(" ")} failed:`);
    console.error(result.stderr.toString());
    process.exit(2);
  }
  return result.stdout.toString();
}

function rustFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) return rustFiles(path);
    return path.endsWith(".rs") ? [path] : [];
  });
}

function main() {
  const root = resolve(import.meta.dirname, "..");
  const backend = join(root, "src-tauri");
  const cratesDir = join(backend, "crates");

  const metadata = JSON.parse(
    run(["cargo", "metadata", "--no-deps", "--format-version", "1"], backend),
  ) as { packages: { name: string; manifest_path: string }[] };
  const members = metadata.packages.map((p) => p.name);
  const layered = metadata.packages.filter((p) =>
    resolve(p.manifest_path).startsWith(cratesDir + "/"),
  );

  const crates: CrateInfo[] = layered.map((p) => {
    const crateDir = resolve(p.manifest_path, "..");
    const tree = run(
      [
        "cargo",
        "tree",
        "-p",
        p.name,
        "-e",
        "normal",
        "--target",
        "all",
        "--prefix",
        "depth",
        "--format",
        "{p}",
      ],
      backend,
    );
    const sources = rustFiles(join(crateDir, "src")).map((path) => ({
      path: relative(root, path),
      text: readFileSync(path, "utf8"),
    }));
    return { name: p.name, tree: parseTree(tree), sources };
  });

  const violations = findViolations(crates, members);
  const names = crates.map((c) => c.name).join(", ");
  if (violations.length > 0) {
    console.error(`Layer check failed (${names}):`);
    for (const violation of violations) console.error(`  - ${violation}`);
    console.error(
      "The core holds logic and ports only; adapters reach the app through ports (AGENTS.md, Architecture).",
    );
    process.exit(1);
  }
  console.log(`Layers ok: ${names}`);
}

if (import.meta.main) main();
