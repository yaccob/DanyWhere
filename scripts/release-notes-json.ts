// scripts/release-notes-json.ts — The writer of a release's release-notes.json
//
// Beside latest.json, every release carries release-notes.json: the notes of
// every version that has one, in every language they are written in, so that
// an installed app can show what changed since its own version before it
// updates, with one request that says nothing about the computer (the same
// file for everybody, at
// https://github.com/yaccob/DanyWhere/releases/latest/download/release-notes.json).
//
//   {"schema":1,"versions":[{"version":"0.10.1","date":"2026-12-15",
//     "notes":{"en":"…","de":"…"}}, …]}
//
// The notes are src/content/release-notes/danywhere-<version>.md (English)
// and danywhere-<version>.<language>.md (a translation), word for word; the
// versions newest first by their numbers (0.9.10 after 0.10.0, before
// 0.9.9), English first and the other languages by their codes. A version
// without a note is left out.
//
// Only the notes up to the version being released go in: a note of a later
// version (a release made again from a commit that already has the next
// one's) is left out, and a line names it.
//
// `date` is the UTC day the version was published on GitHub. It comes from
// src/content/release-dates.json, a list in the repository, so that the file
// built again later, from any commit, says the same. Only the version being
// released may be missing there: it then takes the day GitHub published its
// release on, or today (UTC) while the release is a draft, and a line says
// so. A listed day that isn't GitHub's gives a warning, the list's day
// counts. Any other note without a day stops the build.
//
// The file is checked before it goes out: valid JSON, the version being
// released in it in English and German, every note of the folder up to that
// version in it and nothing else, below 2 MB, and the same bytes the notes
// give whatever order they are read in. Anything wrong stops it with a
// message that names the file, and nothing is written or uploaded.
//
// Run with:
//   bun scripts/release-notes-json.ts --version <version>
//       (--repo <owner/repo> --tag danywhere-v<version> [--release-id <id>]
//        [--replace-published] | --out <file>) [--notes <folder>] [--dates <file>]
//
//   --repo, --tag  upload it into that release, whose tag must be
//                  danywhere-v<version>; the same file already there is
//                  left alone, another one replaced in a draft; through `gh`
//                  as scripts/latest-json.ts does
//   --replace-published
//                  replace another file in a published release too (without
//                  it, a published release only gets one where it has none)
//   --out          write it to a file only, without GitHub (both may be given)
//   --notes        the folder of notes (default: src/content/release-notes)
//   --dates        the list of days (default: src/content/release-dates.json)

import { readdirSync, readFileSync, statSync, writeFileSync } from "fs";
import { join } from "path";
import { parseReleaseNotePath } from "../src/components/whats-new/releaseNoteFiles";
import { findRelease, ghRelease, type ReleasePort } from "./latest-json";

export const ASSET = "release-notes.json";
/** GitHub has no limit this close, but the app reads the whole file. */
export const MAX_BYTES = 2 * 1024 * 1024;
export const SCHEMA = 1;

const ROOT = join(import.meta.dir, "..");
const NOTES_DIR = "src/content/release-notes";
const DATES_FILE = "src/content/release-dates.json";
/** Not a note: what the folder says about itself. */
const README = "README.md";
/** The language of `danywhere-<version>.md`. */
const ENGLISH = "en";
/** The languages the version being released must have. */
const REQUIRED: Record<string, string> = { en: "English", de: "German" };

/** A note file's bytes by its name in the folder. */
export type NoteFiles = Record<string, Uint8Array>;

type Version = { version: string; date: string; notes: Record<string, string> };

/** A refusal: the message names what to mend. */
export class ReleaseNotesError extends Error {}

const refuse = (message: string): never => {
  throw new ReleaseNotesError(message);
};

/** Newer is greater: compares the three numbers, not the letters. */
export function compareVersions(a: string, b: string): number {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

const codeOrder = (a: string, b: string) =>
  a === ENGLISH ? -1 : b === ENGLISH ? 1 : a < b ? -1 : a > b ? 1 : 0;

/** The version being released and its day, where the list names none. */
export type Released = { version: string; day: string };

/** The days of the list, each checked. */
function readDates(text: string): Record<string, string> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    return refuse(
      `${DATES_FILE} is no valid JSON (${error instanceof Error ? error.message : String(error)})`,
    );
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return refuse(
      `${DATES_FILE} must be an object of "<version>": "<YYYY-MM-DD>"`,
    );
  }
  const days: Record<string, string> = {};
  for (const [version, day] of Object.entries(parsed)) {
    const valid =
      typeof day === "string" &&
      /^\d{4}-\d{2}-\d{2}$/.test(day) &&
      !Number.isNaN(Date.parse(`${day}T00:00:00Z`)) &&
      new Date(`${day}T00:00:00Z`).toISOString().startsWith(day);
    if (!valid) {
      refuse(
        `${DATES_FILE}: the day of ${version} is ${JSON.stringify(day)}, not a day as YYYY-MM-DD`,
      );
    }
    days[version] = day as string;
  }
  return days;
}

/** One note's text, or a refusal naming the file. */
function noteText(name: string, content: Uint8Array): string {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(content);
  } catch {
    return refuse(`${name} is not valid UTF-8`);
  }
  if (text.trim() === "") refuse(`${name} is empty`);
  return text;
}

/** The versions the notes give, newest first, each with its languages. */
function versionsOf(
  files: NoteFiles,
  datesText: string,
  released?: Released,
): Version[] {
  const names = Object.keys(files).sort();
  if (names.length === 0) refuse(`${NOTES_DIR} holds no note`);
  const days = readDates(datesText);
  const byVersion = new Map<string, Record<string, string>>();
  for (const name of names) {
    const parsed = parseReleaseNotePath(`release-notes/${name}`);
    if (!parsed) {
      refuse(
        `${name} is no note's name (danywhere-<version>.md, or danywhere-<version>.<language>.md)`,
      );
    }
    const { version, language } = parsed!;
    const notes = byVersion.get(version) ?? {};
    notes[language ?? ENGLISH] = noteText(name, files[name]);
    byVersion.set(version, notes);
  }
  const versions: Version[] = [];
  for (const [version, notes] of byVersion) {
    if (!(ENGLISH in notes)) {
      const other = Object.keys(notes)[0];
      refuse(
        `danywhere-${version}.${other}.md is a translation without its English note danywhere-${version}.md`,
      );
    }
    const date =
      days[version] ??
      (released?.version === version ? released.day : undefined);
    if (date === undefined) {
      refuse(
        `${version} has a note but no day in ${DATES_FILE}; add "${version}": "<YYYY-MM-DD>", the UTC day it was published`,
      );
    }
    const sorted: Record<string, string> = {};
    for (const code of Object.keys(notes).sort(codeOrder))
      sorted[code] = notes[code];
    versions.push({ version, date, notes: sorted });
  }
  return versions.sort((a, b) => compareVersions(b.version, a.version));
}

const sizeOf = (text: string) => new TextEncoder().encode(text).length;

function refuseTooLarge(text: string, maxBytes: number) {
  const size = sizeOf(text);
  if (size >= maxBytes) {
    const limit = maxBytes === MAX_BYTES ? "2 MB" : `${maxBytes} bytes`;
    refuse(`${ASSET} would be ${size} bytes, not below ${limit}`);
  }
}

export type BuildOptions = {
  maxBytes?: number;
  /** The version being released, which may take this day where the list
   * names none. */
  released?: Released;
};

/** The file's text from the notes: one line of JSON and a line break. */
export function buildReleaseNotes(
  files: NoteFiles,
  datesText: string,
  options: BuildOptions = {},
): string {
  const versions = versionsOf(files, datesText, options.released);
  const text = JSON.stringify({ schema: SCHEMA, versions }) + "\n";
  refuseTooLarge(text, options.maxBytes ?? MAX_BYTES);
  return text;
}

/** The notes up to `version`, and the later versions left out. A name that
 * is no note's stays, so that the build refuses it. */
export function notesUpTo(
  files: NoteFiles,
  version: string,
): { files: NoteFiles; later: string[] } {
  const kept: NoteFiles = {};
  const later = new Set<string>();
  for (const [name, content] of Object.entries(files)) {
    const parsed = parseReleaseNotePath(`release-notes/${name}`);
    if (parsed && compareVersions(parsed.version, version) > 0) {
      later.add(parsed.version);
    } else {
      kept[name] = content;
    }
  }
  return {
    files: kept,
    later: [...later].sort((a, b) => compareVersions(b, a)),
  };
}

const utcDay = (moment: Date) => moment.toISOString().slice(0, 10);

/** The day of the version being released: the list's; where the list names
 * none, the UTC day GitHub published its release on (`publishedAt`, null
 * for a draft or without GitHub), else today's. `lines` say where a day
 * not listed came from, `warnings` a listed one that isn't GitHub's. */
export function dayOfRelease(
  datesText: string,
  version: string,
  publishedAt: string | null,
  now: Date,
): { day: string; lines: string[]; warnings: string[] } {
  const listed = readDates(datesText)[version];
  const github =
    publishedAt === null || Number.isNaN(Date.parse(publishedAt))
      ? null
      : utcDay(new Date(publishedAt));
  if (listed !== undefined) {
    const warnings =
      github !== null && github !== listed
        ? [
            `${DATES_FILE} names ${listed} for ${version}, GitHub published it on ${github} (UTC); the list's day counts, mend the list if it is wrong`,
          ]
        : [];
    return { day: listed, lines: [], warnings };
  }
  if (github !== null) {
    return {
      day: github,
      lines: [
        `${version} has no day in ${DATES_FILE}; it takes ${github}, the day GitHub published it on (UTC)`,
      ],
      warnings: [],
    };
  }
  const today = utcDay(now);
  return {
    day: today,
    lines: [
      `${version} has no day in ${DATES_FILE}; it takes ${today}, today (UTC), the day it is being released`,
    ],
    warnings: [],
  };
}

/** Refuses `text` unless it is what may go out for `version`; `day` is the
 * one it took where the list names none. `files` are the notes up to
 * `version` (`notesUpTo`). */
export function checkReleaseNotes(
  text: string,
  files: NoteFiles,
  datesText: string,
  version: string,
  maxBytes = MAX_BYTES,
  day?: string,
): void {
  refuseTooLarge(text, maxBytes);
  let parsed: { schema?: unknown; versions?: unknown };
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    return refuse(
      `${ASSET} is no valid JSON (${error instanceof Error ? error.message : String(error)})`,
    );
  }
  if (parsed?.schema !== SCHEMA || !Array.isArray(parsed.versions)) {
    refuse(`${ASSET} is not of schema ${SCHEMA} with a list of versions`);
  }
  const found = parsed.versions as Partial<Version>[];
  const released = found.find((entry) => entry?.version === version);
  if (!released)
    refuse(`${ASSET} has no note of ${version}, the version being released`);
  for (const [code, language] of Object.entries(REQUIRED)) {
    if (typeof released!.notes?.[code] !== "string") {
      refuse(
        `${version}, the version being released, has no note in ${language} (danywhere-${version}${code === ENGLISH ? "" : `.${code}`}.md)`,
      );
    }
  }
  // Every note of the folder, word for word, and nothing else.
  let count = 0;
  for (const [name, content] of Object.entries(files)) {
    const parsedName = parseReleaseNotePath(`release-notes/${name}`);
    const entry = parsedName
      ? found.find((e) => e?.version === parsedName.version)
      : undefined;
    const note = entry?.notes?.[parsedName?.language ?? ENGLISH];
    if (note === undefined) refuse(`${ASSET} lost the note ${name}`);
    if (note !== noteText(name, content)) {
      refuse(`${ASSET} holds another text than ${name}`);
    }
    count++;
  }
  const inFile = found.reduce(
    (sum, entry) => sum + Object.keys(entry?.notes ?? {}).length,
    0,
  );
  if (inFile !== count) {
    refuse(`${ASSET} holds ${inFile} notes, the folder ${count}`);
  }
  // The same notes give the same bytes, read in any order.
  const reversed = Object.fromEntries(Object.entries(files).reverse());
  const again = buildReleaseNotes(reversed, datesText, {
    maxBytes,
    released: day === undefined ? undefined : { version, day },
  });
  if (again !== text) {
    refuse(`${ASSET} is not the same bytes the notes give when built again`);
  }
}

/** The notes of a folder, every file but its README. */
export function readNoteFiles(dir: string): NoteFiles {
  const files: NoteFiles = {};
  for (const name of readdirSync(dir).sort()) {
    if (name === README) continue;
    const path = join(dir, name);
    if (!statSync(path).isFile()) continue;
    files[name] = new Uint8Array(readFileSync(path));
  }
  return files;
}

export type PutOptions = {
  /** How many times it may delete or upload before it gives up. */
  attempts?: number;
  /** Waits before the next look (a random moment, so two runs that got in
   * each other's way don't meet again). */
  pause?: () => Promise<void>;
  /** Replaces another file the release holds (false for a published
   * release without replace_published: it only gets one where it has none). */
  replaceOther?: boolean;
  log?: (line: string) => void;
};

/** How many looks an upload under way gets before it counts as broken. */
const PATIENCE = 2;

/** Puts `text` into the release as release-notes.json: leaves the same file
 * alone, replaces another one where it may. Two runs at the same moment
 * upload the same bytes; one that finds the other's upload in its way reads
 * again, and an upload under way is waited for before it counts as broken. */
export async function putReleaseNotes(
  port: ReleasePort,
  text: string,
  options: PutOptions = {},
): Promise<"written" | "unchanged"> {
  const attempts = options.attempts ?? 6;
  const replaceOther = options.replaceOther ?? true;
  const log = options.log ?? (() => {});
  const pause =
    options.pause ??
    (() =>
      new Promise<void>((r) => setTimeout(r, 1000 + Math.random() * 2000)));
  let wrote = false;
  let removed = false;
  let waited = 0;
  let tries = 0;
  /** What the release lacks now, for a message of failure. */
  const loss = async () => {
    if (!removed) return "";
    const there = (await port.assets().catch(() => null))?.some(
      (a) => a.name === ASSET,
    );
    return there === false
      ? `; the old one was deleted, so the release has no ${ASSET} now`
      : "";
  };
  // The round after the last delete or upload only reads.
  for (;;) {
    const current = (await port.assets()).find((a) => a.name === ASSET);
    if (current && current.state !== "uploaded" && waited < PATIENCE) {
      waited++;
      log(`${ASSET} is still being uploaded (${current.state}); waiting`);
      await pause();
      continue;
    }
    if (current && current.state === "uploaded") {
      const found = await port.read(current);
      if (found === text) return wrote ? "written" : "unchanged";
      if (found === null) {
        await pause();
        continue;
      }
      if (!replaceOther) {
        throw new ReleaseNotesError(
          `the release is published and holds another ${ASSET}; replacing it needs --replace-published (the workflow's replace_published)`,
        );
      }
    }
    if (tries >= attempts) {
      throw new Error(
        `${ASSET} did not settle in the release after ${attempts} attempts${await loss()}; run this again`,
      );
    }
    tries++;
    try {
      if (current) {
        if ((await port.remove(current)) === "gone") {
          await pause();
          continue;
        }
        removed = true;
      }
      if ((await port.add(ASSET, text)) === "exists") {
        await pause();
        continue;
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      throw new Error(`${message}${await loss()}`);
    }
    wrote = true;
    // The next round reads it back.
  }
}

// --- command line ------------------------------------------------------------

const USAGE =
  "usage: bun scripts/release-notes-json.ts --version <version> (--repo <owner/repo> --tag danywhere-v<version> [--release-id <id>] [--replace-published] | --out <file>) [--notes <folder>] [--dates <file>]";

/** A warning, an annotation in a GitHub workflow. */
const warn = (line: string) =>
  console.error(
    process.env.GITHUB_ACTIONS === "true"
      ? `::warning::${line}`
      : `warning: ${line}`,
  );

function usage(why: string): never {
  console.error(`${why}\n${USAGE}`);
  process.exit(2);
}

async function main() {
  const args = process.argv.slice(2);
  const values: Record<string, string> = {};
  const known = [
    "--version",
    "--repo",
    "--tag",
    "--release-id",
    "--out",
    "--notes",
    "--dates",
  ];
  let replacePublished = false;
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === "--replace-published") {
      replacePublished = true;
      continue;
    }
    if (!known.includes(arg)) usage(`unknown argument ${arg}`);
    const value = args[++i];
    if (value === undefined || value === "") usage(`${arg} needs a value`);
    values[arg.slice(2)] = value;
  }
  const { version, repo, tag, out } = values;
  if (!version) usage("--version is needed");
  if (!out && !(repo && tag)) usage("--repo and --tag, or --out, are needed");
  const id = values["release-id"];
  if (id !== undefined && !/^\d+$/.test(id))
    usage("--release-id must be a number");

  if (!/^\d+\.\d+\.\d+$/.test(version)) usage("--version must be x.y.z");
  if (tag !== undefined && tag !== `danywhere-v${version}`) {
    usage(
      `--tag ${tag} is not the tag of ${version}; the file of ${version} belongs into danywhere-v${version}`,
    );
  }

  const { files, later } = notesUpTo(
    readNoteFiles(values.notes ?? join(ROOT, NOTES_DIR)),
    version,
  );
  if (later.length > 0) {
    console.log(
      `left out the notes of ${later.join(", ")}, later than ${version}`,
    );
  }
  const datesText = readFileSync(
    values.dates ?? join(ROOT, DATES_FILE),
    "utf8",
  );
  const gh = process.env.DANYWHERE_GH || "gh";
  const release =
    repo && tag
      ? ((await findRelease(
          gh,
          repo,
          tag,
          id === undefined ? undefined : Number(id),
        )) as Awaited<ReturnType<typeof findRelease>> & {
          published_at?: string | null;
        })
      : null;
  const publishedAt =
    release && !release.draft ? (release.published_at ?? null) : null;
  const { day, lines, warnings } = dayOfRelease(
    datesText,
    version,
    publishedAt,
    new Date(),
  );
  for (const line of lines) console.log(line);
  for (const line of warnings) warn(line);
  const text = buildReleaseNotes(files, datesText, {
    released: { version, day },
  });
  checkReleaseNotes(text, files, datesText, version, MAX_BYTES, day);
  const parsed = JSON.parse(text) as { versions: Version[] };
  const notes = parsed.versions.reduce(
    (sum, v) => sum + Object.keys(v.notes).length,
    0,
  );
  const what = `${ASSET}: ${parsed.versions.length} versions, ${notes} notes, ${sizeOf(text)} bytes`;

  if (out) {
    writeFileSync(out, text);
    console.log(`${what}, written to ${out}`);
  }
  if (release && repo && tag) {
    const outcome = await putReleaseNotes(
      ghRelease(gh, repo, release.id),
      text,
      {
        replaceOther: release.draft || replacePublished,
        log: (line) => console.log(line),
      },
    );
    console.log(
      `${what}, ${outcome === "written" ? "uploaded into" : "already in"} ${tag} (${release.draft ? "draft" : "published"}, release ${release.id})`,
    );
  }
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    console.error(
      `release-notes-json: ${error instanceof Error ? error.message : String(error)}`,
    );
    process.exit(1);
  }
}
