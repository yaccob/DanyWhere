// scripts/check-agents-md.ts — AGENTS.md stays small and leads to every area
//
// Coding assistants read AGENTS.md at the start of every session and carry it
// along in every request, so it holds only what every change needs. What each
// module does stands in one file per area under docs/architecture/, which
// AGENTS.md names under "Where to Read First". This check fails when
//
//   - AGENTS.md is larger than MAX_CORE_BYTES, or an area's file than
//     MAX_AREA_BYTES: move a description into its area's file, split an
//     area's file by topic;
//   - a file under docs/architecture/ has no line of its own there, or a
//     line names a file that isn't there;
//   - a subfolder holds an AGENTS.md, CLAUDE.md or GEMINI.md: some assistants
//     load it by themselves as soon as they read a file beside it;
//   - AGENTS.md refers to a file with `@`: some assistants put that file's
//     content in its place. A path in a code span is only a name.
//
// Smaller is better: at their defaults Codex reads no more than 32 KiB of
// AGENTS.md and Antigravity no more than 24,000 bytes, and what lies behind
// that is cut off without a word. So the most important things come first.
//
// Run with:
//   bun run check:docs

import { spawnSync } from "child_process";
import { existsSync, readFileSync, statSync } from "fs";
import { join, resolve } from "path";

/** The most bytes AGENTS.md may have. */
export const MAX_CORE_BYTES = 40_000;

/** The most bytes a file under docs/architecture/ may have. */
export const MAX_AREA_BYTES = 60_000;

/** The folder of the areas' files, from the repository's root. */
export const AREA_FOLDER = "docs/architecture/";

/** The section of AGENTS.md that names each area's file. */
const SIGNPOST = "Where to Read First";

export interface Docs {
  /** The text of AGENTS.md. */
  core: string;
  /** Every file under docs/architecture/ with its size in bytes. */
  areas: Map<string, number>;
  /** Every path of the repository. */
  paths: string[];
}

/** The files the signpost has a line for, or null without a signpost. */
function signposted(core: string): string[] | null {
  const lines = core.split("\n");
  const start = lines.indexOf(`## ${SIGNPOST}`);
  if (start < 0) return null;
  const length = lines.slice(start + 1).findIndex((l) => /^#{1,2} /.test(l));
  const section = lines.slice(
    start + 1,
    length < 0 ? undefined : start + 1 + length,
  );
  return section
    .map((line) => line.match(/^- `([^`]+)`/)?.[1])
    .filter((path) => path?.startsWith(AREA_FOLDER)) as string[];
}

/** The `@` references of a text, each with its line. */
function references(text: string): { line: number; reference: string }[] {
  const found: { line: number; reference: string }[] = [];
  let fenced = false;
  text.split("\n").forEach((raw, index) => {
    const line = index + 1;
    if (/^\s*(```|~~~)/.test(raw)) {
      fenced = !fenced;
      return;
    }
    for (const match of raw.matchAll(/@\[[^\]]*\]\([^)]*\)/g)) {
      found.push({ line, reference: match[0] });
    }
    if (fenced) return;
    const words = raw.replace(/(`+).*?\1/g, "``");
    for (const match of words.matchAll(/(?<![\w`])@[\w~./][^\s)\]"']*/g)) {
      found.push({ line, reference: match[0] });
    }
  });
  return found;
}

/** What is wrong with the documents, one line each. */
export function findProblems({ core, areas, paths }: Docs): string[] {
  const problems: string[] = [];

  const size = Buffer.byteLength(core);
  if (size > MAX_CORE_BYTES) {
    problems.push(
      `AGENTS.md has ${size} bytes, more than ${MAX_CORE_BYTES}: move what only one area needs into its file under ${AREA_FOLDER}`,
    );
  }
  for (const [path, bytes] of areas) {
    if (bytes > MAX_AREA_BYTES) {
      problems.push(
        `${path} has ${bytes} bytes, more than ${MAX_AREA_BYTES}: split it by topic`,
      );
    }
  }

  const named = signposted(core);
  if (named === null) {
    problems.push(`AGENTS.md has no section "${SIGNPOST}"`);
  } else {
    for (const path of named) {
      if (!areas.has(path)) {
        problems.push(
          `AGENTS.md names ${path} under "${SIGNPOST}", which isn't there`,
        );
      }
    }
    for (const path of areas.keys()) {
      if (!named.includes(path)) {
        problems.push(
          `${path} has no line in AGENTS.md under "${SIGNPOST}" ("- \`${path}\` - before which work to read it")`,
        );
      }
    }
  }

  for (const path of paths) {
    if (/\/(AGENTS|CLAUDE|GEMINI)(\.local|\.override)?\.md$/i.test(path)) {
      problems.push(
        `${path}: assistants load such a file in a subfolder by themselves; put it under ${AREA_FOLDER} with a name of its own`,
      );
    }
  }

  for (const { line, reference } of references(core)) {
    problems.push(
      `AGENTS.md:${line}: ${reference} pulls a file's content in; name its path in a code span`,
    );
  }
  return problems;
}

/** The documents of the checkout at `root`, files not yet added included. */
export function readDocs(root: string): Docs {
  const listed = spawnSync(
    "git",
    [
      "-C",
      root,
      "ls-files",
      "-z",
      "--cached",
      "--others",
      "--exclude-standard",
    ],
    { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  );
  if (listed.status !== 0) {
    throw new Error(`git ls-files failed: ${listed.stderr}`);
  }
  const paths = [...new Set(listed.stdout.split("\0").filter(Boolean))].filter(
    (path) => existsSync(join(root, path)),
  );
  return {
    core: readFileSync(join(root, "AGENTS.md"), "utf8"),
    areas: new Map(
      paths
        .filter((path) => path.startsWith(AREA_FOLDER))
        .map((path) => [path, statSync(join(root, path)).size]),
    ),
    paths,
  };
}

if (import.meta.main) {
  const docs = readDocs(resolve(import.meta.dir, ".."));
  const problems = findProblems(docs);
  for (const problem of problems) console.error(problem);
  if (problems.length > 0) process.exit(1);
  console.log(
    `AGENTS.md has ${Buffer.byteLength(docs.core)} of ${MAX_CORE_BYTES} bytes and names all ${docs.areas.size} files under ${AREA_FOLDER}.`,
  );
}
