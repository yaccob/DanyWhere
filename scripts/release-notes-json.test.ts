// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/release-notes-json.test.ts
//
// scripts/release-notes-json.ts, the writer of a release's
// release-notes.json: what it builds from the notes, which notes stop it,
// that the same notes give the same bytes, and that it reaches the release
// on both ways a release is built.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { YAML } from "bun";
import type { Asset, ReleasePort } from "./latest-json";
import {
  ASSET,
  MAX_BYTES,
  ReleaseNotesError,
  buildReleaseNotes,
  checkReleaseNotes,
  compareVersions,
  dayOfRelease,
  notesUpTo,
  putReleaseNotes,
  readNoteFiles,
  type NoteFiles,
} from "./release-notes-json";

const ROOT = join(import.meta.dir, "..");
const NOTES = join(ROOT, "src/content/release-notes");
const DATES = join(ROOT, "src/content/release-dates.json");

let passed = 0;
let failed = 0;
async function test(name: string, body: () => void | Promise<void>) {
  try {
    await body();
    passed++;
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}: ${error instanceof Error ? error.message : String(error)}`,
    );
  }
}

const bytes = (text: string) => new TextEncoder().encode(text);
const files = (named: Record<string, string>): NoteFiles =>
  Object.fromEntries(
    Object.entries(named).map(([name, text]) => [name, bytes(text)]),
  );
const dates = (named: Record<string, string>) => JSON.stringify(named);

type Parsed = {
  schema: number;
  versions: {
    version: string;
    date: string;
    notes: Record<string, string>;
  }[];
};
const parse = (text: string) => JSON.parse(text) as Parsed;

/** Runs `body` and gives back the message of the ReleaseNotesError it threw. */
function refusal(body: () => unknown): string {
  try {
    body();
  } catch (error) {
    assert.ok(
      error instanceof ReleaseNotesError,
      `expected a ReleaseNotesError, got ${String(error)}`,
    );
    return error.message;
  }
  assert.fail("expected a refusal, but it went through");
}

const TWO = files({
  "danywhere-0.9.9.md": "## Nine\n\nEnglish nine.\n",
  "danywhere-0.9.9.de.md": "## Neun\n\nDeutsch neun.\n",
  "danywhere-0.9.10.md": "## Ten\n\nEnglish ten.\n",
  "danywhere-0.9.10.de.md": "## Zehn\n\nDeutsch zehn.\n",
});
const TWO_DATES = dates({ "0.9.9": "2026-12-14", "0.9.10": "2026-12-15" });

// --- the real notes of the repository -----------------------------------

/** The newest version of the repository's notes. */
const newestNoted = (real: NoteFiles) =>
  Object.keys(real)
    .map((name) => name.match(/^danywhere-(\d+\.\d+\.\d+)/)?.[1] ?? "0.0.0")
    .sort(compareVersions)
    .at(-1)!;

await test("the real notes build, and pass the check for this version", () => {
  const version = JSON.parse(
    readFileSync(join(ROOT, "src-tauri/tauri.conf.json"), "utf8"),
  ).version as string;
  // As the release builds it: the notes up to this version, the day of this
  // one from the list or, before it is in the list, the day it goes out.
  const real = notesUpTo(readNoteFiles(NOTES), version).files;
  const realDates = readFileSync(DATES, "utf8");
  const day = dayOfRelease(realDates, version, null, new Date()).day;
  const text = buildReleaseNotes(real, realDates, {
    released: { version, day },
  });
  checkReleaseNotes(text, real, realDates, version, MAX_BYTES, day);

  const parsed = parse(text);
  assert.equal(parsed.schema, 1);
  // Every note file is in it, word for word.
  const names = Object.keys(real);
  assert.ok(names.length > 50, `only ${names.length} note files found`);
  assert.ok(!names.includes("README.md"), "the README is no note");
  for (const name of names) {
    const match = name.match(/^danywhere-(\d+\.\d+\.\d+)(?:\.([^.]+))?\.md$/);
    assert.ok(match, `${name} is no note's name`);
    const entry = parsed.versions.find((v) => v.version === match[1]);
    assert.ok(entry, `${match[1]} is missing`);
    assert.equal(
      entry.notes[match[2] ?? "en"],
      readFileSync(join(NOTES, name), "utf8"),
      `${name} differs`,
    );
    assert.match(entry.date, /^\d{4}-\d{2}-\d{2}$/);
  }
  // Newest first, 0.10.x before 0.9.10 before 0.9.9.
  const order = parsed.versions.map((v) => v.version);
  assert.ok(order.indexOf("0.10.0") < order.indexOf("0.9.10"));
  assert.ok(order.indexOf("0.9.10") === order.indexOf("0.9.9") - 1);
  assert.equal(order.at(-1), "0.1.4");
  assert.equal(
    parsed.versions.find((v) => v.version === "0.9.10")?.date,
    "2026-12-15",
  );
  assert.ok(Buffer.byteLength(text) < MAX_BYTES);
});

await test("the dates list names a date for every version with a note but the newest, and is sorted", () => {
  const listed = JSON.parse(readFileSync(DATES, "utf8")) as Record<
    string,
    string
  >;
  const real = readNoteFiles(NOTES);
  const newest = newestNoted(real);
  for (const name of Object.keys(real)) {
    const version = name.match(/^danywhere-(\d+\.\d+\.\d+)/)?.[1];
    if (version === undefined || version === newest) continue;
    assert.ok(version in listed, `${version} has a note but no day`);
  }
  const versions = Object.keys(listed);
  assert.deepEqual(
    versions,
    [...versions].sort((a, b) => compareVersions(b, a)),
  );
});

// --- the format ------------------------------------------------------------

await test("the format: schema, newest first, the day, English first", () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  assert.equal(
    text,
    JSON.stringify({
      schema: 1,
      versions: [
        {
          version: "0.9.10",
          date: "2026-12-15",
          notes: {
            en: "## Ten\n\nEnglish ten.\n",
            de: "## Zehn\n\nDeutsch zehn.\n",
          },
        },
        {
          version: "0.9.9",
          date: "2026-12-14",
          notes: {
            en: "## Nine\n\nEnglish nine.\n",
            de: "## Neun\n\nDeutsch neun.\n",
          },
        },
      ],
    }) + "\n",
  );
});

await test("versions in the order of their numbers, not of their letters", () => {
  assert.ok(compareVersions("0.9.10", "0.9.9") > 0);
  assert.ok(compareVersions("0.10.0", "0.9.10") > 0);
  assert.ok(compareVersions("1.0.0", "0.10.1") > 0);
  assert.equal(compareVersions("0.9.9", "0.9.9"), 0);
  const many: Record<string, string> = {};
  const when: Record<string, string> = {};
  for (const v of ["0.9.9", "0.10.0", "0.9.10", "1.0.0", "0.2.0", "0.9.1"]) {
    many[`danywhere-${v}.md`] = `note ${v}\n`;
    when[v] = "2026-12-01";
  }
  assert.deepEqual(
    parse(buildReleaseNotes(files(many), dates(when))).versions.map(
      (v) => v.version,
    ),
    ["1.0.0", "0.10.0", "0.9.10", "0.9.9", "0.9.1", "0.2.0"],
  );
});

await test("a version in English only has its English note only", () => {
  const text = buildReleaseNotes(
    files({
      ...Object.fromEntries(
        Object.entries(TWO).map(([k, v]) => [k, new TextDecoder().decode(v)]),
      ),
      "danywhere-0.9.11.md": "eleven\n",
    }),
    dates({
      "0.9.9": "2026-12-14",
      "0.9.10": "2026-12-15",
      "0.9.11": "2026-12-16",
    }),
  );
  assert.deepEqual(parse(text).versions[0], {
    version: "0.9.11",
    date: "2026-12-16",
    notes: { en: "eleven\n" },
  });
});

await test("other languages follow English in the order of their codes", () => {
  const text = buildReleaseNotes(
    files({
      "danywhere-0.9.9.zh-TW.md": "zh-TW\n",
      "danywhere-0.9.9.md": "en\n",
      "danywhere-0.9.9.fr.md": "fr\n",
      "danywhere-0.9.9.de.md": "de\n",
    }),
    dates({ "0.9.9": "2026-12-14" }),
  );
  assert.deepEqual(Object.keys(parse(text).versions[0].notes), [
    "en",
    "de",
    "fr",
    "zh-TW",
  ]);
});

await test("a version without a note is left out, though it has a date", () => {
  const text = buildReleaseNotes(
    TWO,
    dates({
      "0.9.9": "2026-12-14",
      "0.9.10": "2026-12-15",
      "0.9.11": "2026-12-16",
    }),
  );
  assert.deepEqual(
    parse(text).versions.map((v) => v.version),
    ["0.9.10", "0.9.9"],
  );
});

await test("the same notes give the same bytes, read in any order", () => {
  const reversed = Object.fromEntries(Object.entries(TWO).reverse());
  assert.equal(
    buildReleaseNotes(TWO, TWO_DATES),
    buildReleaseNotes(reversed, TWO_DATES),
  );
  const real = readNoteFiles(NOTES);
  const realDates = readFileSync(DATES, "utf8");
  // The newest version may have no day in the list yet.
  const released = { version: newestNoted(real), day: "2026-01-01" };
  assert.equal(
    buildReleaseNotes(real, realDates, { released }),
    buildReleaseNotes(
      Object.fromEntries(Object.entries(real).reverse()),
      realDates,
      { released },
    ),
  );
});

// --- what stops it ----------------------------------------------------------

await test("an empty note stops it, naming the file", () => {
  const message = refusal(() =>
    buildReleaseNotes(
      { ...TWO, "danywhere-0.9.10.de.md": bytes("") },
      TWO_DATES,
    ),
  );
  assert.match(message, /danywhere-0\.9\.10\.de\.md/);
  assert.match(message, /empty/);
  assert.match(
    refusal(() =>
      buildReleaseNotes(
        { ...TWO, "danywhere-0.9.10.md": bytes(" \n\t\n") },
        TWO_DATES,
      ),
    ),
    /danywhere-0\.9\.10\.md is empty/,
  );
});

await test("a note that is no UTF-8 stops it, naming the file", () => {
  const message = refusal(() =>
    buildReleaseNotes(
      {
        ...TWO,
        "danywhere-0.9.9.de.md": new Uint8Array([0x23, 0x20, 0xc3, 0x28]),
      },
      TWO_DATES,
    ),
  );
  assert.match(message, /danywhere-0\.9\.9\.de\.md/);
  assert.match(message, /UTF-8/);
});

await test("a file of another name stops it", () => {
  assert.match(
    refusal(() =>
      buildReleaseNotes(
        { ...TWO, "danywhere-0.9.x.md": bytes("x\n") },
        TWO_DATES,
      ),
    ),
    /danywhere-0\.9\.x\.md/,
  );
});

await test("a translation without its English note stops it", () => {
  assert.match(
    refusal(() =>
      buildReleaseNotes(
        { ...TWO, "danywhere-0.9.11.de.md": bytes("elf\n") },
        TWO_DATES,
      ),
    ),
    /danywhere-0\.9\.11\.de\.md.*danywhere-0\.9\.11\.md/,
  );
});

await test("a note without a date stops it, naming the list", () => {
  const message = refusal(() =>
    buildReleaseNotes(TWO, dates({ "0.9.9": "2026-12-14" })),
  );
  assert.match(message, /0\.9\.10/);
  assert.match(message, /release-dates\.json/);
});

await test("a broken or empty dates list or a date that is none stops it", () => {
  assert.match(
    refusal(() => buildReleaseNotes(TWO, "{")),
    /release-dates\.json/,
  );
  assert.match(
    refusal(() => buildReleaseNotes(TWO, "")),
    /release-dates\.json/,
  );
  assert.match(
    refusal(() => buildReleaseNotes(TWO, "[]")),
    /release-dates\.json/,
  );
  assert.match(
    refusal(() =>
      buildReleaseNotes(
        TWO,
        dates({ "0.9.9": "2026-12-14", "0.9.10": "2026-13-01" }),
      ),
    ),
    /0\.9\.10.*2026-13-01/,
  );
  assert.match(
    refusal(() =>
      buildReleaseNotes(
        TWO,
        dates({ "0.9.9": "2026-12-14", "0.9.10": "15.12.2026" }),
      ),
    ),
    /15\.12\.2026/,
  );
});

await test("a folder without any note stops it", () => {
  assert.match(
    refusal(() => buildReleaseNotes({}, "{}")),
    /no note/,
  );
});

await test("too large stops it", () => {
  const huge = files({
    "danywhere-0.9.9.md": "x".repeat(MAX_BYTES) + "\n",
    "danywhere-0.9.9.de.md": "y\n",
  });
  const hugeDates = dates({ "0.9.9": "2026-12-14" });
  assert.match(
    refusal(() => buildReleaseNotes(huge, hugeDates)),
    /2 MB/,
  );
  const text = buildReleaseNotes(TWO, TWO_DATES);
  assert.match(
    refusal(() => checkReleaseNotes(text, TWO, TWO_DATES, "0.9.10", 100)),
    /100 bytes/,
  );
});

// --- the check before it goes out -------------------------------------------

await test("the check passes what the notes give", () => {
  checkReleaseNotes(
    buildReleaseNotes(TWO, TWO_DATES),
    TWO,
    TWO_DATES,
    "0.9.10",
  );
});

await test("the check wants the version being released, in English and German", () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  assert.match(
    refusal(() => checkReleaseNotes(text, TWO, TWO_DATES, "0.9.11")),
    /0\.9\.11/,
  );
  const english = files({
    "danywhere-0.9.9.md": "nine\n",
    "danywhere-0.9.10.md": "ten\n",
    "danywhere-0.9.10.de.md": "zehn\n",
  });
  const englishText = buildReleaseNotes(english, TWO_DATES);
  checkReleaseNotes(englishText, english, TWO_DATES, "0.9.10");
  assert.match(
    refusal(() => checkReleaseNotes(englishText, english, TWO_DATES, "0.9.9")),
    /0\.9\.9.*German/,
  );
});

await test("the check finds a lost note, a changed one and broken JSON", () => {
  const good = parse(buildReleaseNotes(TWO, TWO_DATES));
  const lost = structuredClone(good);
  delete lost.versions[1].notes.de;
  assert.match(
    refusal(() =>
      checkReleaseNotes(JSON.stringify(lost) + "\n", TWO, TWO_DATES, "0.9.10"),
    ),
    /danywhere-0\.9\.9\.de\.md/,
  );
  const changed = structuredClone(good);
  changed.versions[0].notes.en = "other\n";
  assert.match(
    refusal(() =>
      checkReleaseNotes(
        JSON.stringify(changed) + "\n",
        TWO,
        TWO_DATES,
        "0.9.10",
      ),
    ),
    /danywhere-0\.9\.10\.md/,
  );
  assert.match(
    refusal(() => checkReleaseNotes('{"schema":1,', TWO, TWO_DATES, "0.9.10")),
    /JSON/,
  );
  // Other bytes for the same notes (another order, other spacing) are
  // refused too: the same input gives the same bytes.
  assert.match(
    refusal(() =>
      checkReleaseNotes(
        JSON.stringify(good, null, 2),
        TWO,
        TWO_DATES,
        "0.9.10",
      ),
    ),
    /same/,
  );
});

// --- the version being released ---------------------------------------------

await test("the version being released may miss its day, and takes the one it is given", () => {
  const text = buildReleaseNotes(TWO, dates({ "0.9.9": "2026-12-14" }), {
    released: { version: "0.9.10", day: "2026-12-20" },
  });
  assert.equal(parse(text).versions[0].date, "2026-12-20");
  checkReleaseNotes(
    text,
    TWO,
    dates({ "0.9.9": "2026-12-14" }),
    "0.9.10",
    MAX_BYTES,
    "2026-12-20",
  );
  // A day the list names wins over the one given.
  assert.equal(
    parse(
      buildReleaseNotes(TWO, TWO_DATES, {
        released: { version: "0.9.10", day: "2026-12-20" },
      }),
    ).versions[0].date,
    "2026-12-15",
  );
});

await test("an older version without its day still stops it", () => {
  const message = refusal(() =>
    buildReleaseNotes(TWO, dates({ "0.9.10": "2026-12-15" }), {
      released: { version: "0.9.10", day: "2026-12-15" },
    }),
  );
  assert.match(message, /0\.9\.9/);
  assert.match(message, /release-dates\.json/);
});

await test("the day of the version being released: the list, GitHub's, or today", () => {
  const now = new Date("2026-12-18T23:30:00Z");
  // Not in the list, a draft: today in UTC, said in a line.
  const draft = dayOfRelease(TWO_DATES, "0.9.11", null, now);
  assert.equal(draft.day, "2026-12-18");
  assert.equal(draft.warnings.length, 0);
  assert.match(draft.lines.join("\n"), /0\.9\.11.*2026-12-18.*today/);
  // Not in the list, published: the UTC day GitHub published it on.
  const published = dayOfRelease(
    TWO_DATES,
    "0.9.11",
    "2026-12-16T23:59:59Z",
    now,
  );
  assert.equal(published.day, "2026-12-16");
  assert.match(published.lines.join("\n"), /0\.9\.11.*2026-12-16.*GitHub/);
  // In the list: the list's, without a word while GitHub agrees or is silent.
  for (const at of [null, "2026-12-15T08:00:00Z"]) {
    const listed = dayOfRelease(TWO_DATES, "0.9.10", at, now);
    assert.equal(listed.day, "2026-12-15");
    assert.deepEqual(listed.lines, []);
    assert.deepEqual(listed.warnings, []);
  }
  // In the list with another day than GitHub's: the list's, and a warning.
  const differs = dayOfRelease(
    TWO_DATES,
    "0.9.10",
    "2026-12-16T00:00:01Z",
    now,
  );
  assert.equal(differs.day, "2026-12-15");
  assert.match(differs.warnings.join("\n"), /2026-12-15.*2026-12-16/);
});

await test("notes newer than the version being released are left out", () => {
  const withNext = {
    ...TWO,
    ...files({
      "danywhere-0.10.0.md": "ten-zero\n",
      "danywhere-0.10.0.de.md": "zehn-null\n",
    }),
  };
  const kept = notesUpTo(withNext, "0.9.10");
  assert.deepEqual(Object.keys(kept.files).sort(), Object.keys(TWO).sort());
  assert.deepEqual(kept.later, ["0.10.0"]);
  // A name that is no note's stays, so that the build refuses it.
  assert.ok(
    "notes.txt" in
      notesUpTo({ ...TWO, "notes.txt": bytes("x") }, "0.9.10").files,
  );
  assert.deepEqual(notesUpTo(TWO, "0.9.10").later, []);
});

// --- reading the folder -----------------------------------------------------

await test("the folder is read without its README", () => {
  const folder = mkdtempSync(join(tmpdir(), "release-notes-"));
  try {
    writeFileSync(join(folder, "README.md"), "how to write notes\n");
    writeFileSync(join(folder, "danywhere-0.9.9.md"), "nine\n");
    const read = readNoteFiles(folder);
    assert.deepEqual(Object.keys(read), ["danywhere-0.9.9.md"]);
    assert.equal(
      new TextDecoder().decode(read["danywhere-0.9.9.md"]),
      "nine\n",
    );
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

// --- the command line: a refusal stops the build ----------------------------

await test("the command line writes the file, and stops with a clear message", async () => {
  const folder = mkdtempSync(join(tmpdir(), "release-notes-cli-"));
  try {
    const notes = join(folder, "notes");
    const out = join(folder, "release-notes.json");
    const list = join(folder, "release-dates.json");
    Bun.spawnSync(["mkdir", notes]);
    writeFileSync(join(notes, "danywhere-0.9.10.md"), "ten\n");
    writeFileSync(join(notes, "danywhere-0.9.10.de.md"), "zehn\n");
    writeFileSync(list, dates({ "0.9.10": "2026-12-15" }));
    const run = () =>
      Bun.spawnSync(
        [
          process.execPath,
          join(import.meta.dir, "release-notes-json.ts"),
          "--version",
          "0.9.10",
          "--notes",
          notes,
          "--dates",
          list,
          "--out",
          out,
        ],
        { stdout: "pipe", stderr: "pipe" },
      );
    const good = run();
    assert.equal(good.exitCode, 0, good.stderr.toString());
    assert.equal(
      parse(readFileSync(out, "utf8")).versions[0].notes.de,
      "zehn\n",
    );

    writeFileSync(join(notes, "danywhere-0.9.10.de.md"), "");
    rmSync(out);
    const bad = run();
    assert.equal(bad.exitCode, 1);
    assert.match(bad.stderr.toString(), /danywhere-0\.9\.10\.de\.md is empty/);
    assert.throws(
      () => readFileSync(out),
      "nothing is written after a refusal",
    );
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

await test("the command line leaves out later notes, takes today for a day not listed, and wants the tag of its version", () => {
  const folder = mkdtempSync(join(tmpdir(), "release-notes-cli-"));
  try {
    const notes = join(folder, "notes");
    const out = join(folder, "release-notes.json");
    const list = join(folder, "release-dates.json");
    Bun.spawnSync(["mkdir", notes]);
    writeFileSync(join(notes, "danywhere-0.9.9.md"), "nine\n");
    writeFileSync(join(notes, "danywhere-0.9.10.md"), "ten\n");
    writeFileSync(join(notes, "danywhere-0.9.10.de.md"), "zehn\n");
    writeFileSync(join(notes, "danywhere-0.10.0.md"), "ten-zero\n");
    writeFileSync(list, dates({ "0.9.9": "2026-12-14" }));
    const run = (...more: string[]) =>
      Bun.spawnSync(
        [
          process.execPath,
          join(import.meta.dir, "release-notes-json.ts"),
          "--version",
          "0.9.10",
          "--notes",
          notes,
          "--dates",
          list,
          ...more,
        ],
        {
          stdout: "pipe",
          stderr: "pipe",
          // A gh that fails: nothing here may reach GitHub.
          env: { ...process.env, DANYWHERE_GH: "/bin/false" },
        },
      );
    const good = run("--out", out);
    assert.equal(good.exitCode, 0, good.stderr.toString());
    const said = good.stdout.toString() + good.stderr.toString();
    const parsed = parse(readFileSync(out, "utf8"));
    assert.deepEqual(
      parsed.versions.map((v) => v.version),
      ["0.9.10", "0.9.9"],
    );
    assert.match(said, /0\.10\.0/, "the later note left out is named");
    const today = new Date().toISOString().slice(0, 10);
    assert.equal(parsed.versions[0].date, today);
    assert.match(said, new RegExp(`0\\.9\\.10.*${today}`));

    rmSync(out);
    const wrongTag = run(
      "--repo",
      "owner/repo",
      "--tag",
      "stable",
      "--out",
      out,
    );
    assert.notEqual(wrongTag.exitCode, 0);
    assert.match(wrongTag.stderr.toString(), /stable.*danywhere-v0\.9\.10/);
    assert.throws(
      () => readFileSync(out),
      "nothing is written for a wrong tag",
    );
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

// --- the release --------------------------------------------------------------

class FakeRelease implements ReleasePort {
  stored: (Asset & { content: string })[] = [];
  private nextId = 1;
  /** An upload another run makes in the moment before ours. */
  sneakIn: string | null = null;
  changes: string[] = [];

  put(name: string, content: string) {
    this.stored.push({ id: this.nextId++, name, state: "uploaded", content });
  }
  async assets() {
    return this.stored.map(({ id, name, state }) => ({ id, name, state }));
  }
  async read(asset: Asset) {
    return this.stored.find((a) => a.id === asset.id)?.content ?? null;
  }
  async remove(asset: Asset) {
    const before = this.stored.length;
    this.stored = this.stored.filter((a) => a.id !== asset.id);
    if (this.stored.length === before) return "gone" as const;
    this.changes.push("remove");
    return "removed" as const;
  }
  async add(name: string, content: string) {
    if (this.sneakIn !== null) {
      this.put(name, this.sneakIn);
      this.sneakIn = null;
    }
    if (this.stored.some((a) => a.name === name)) return "exists" as const;
    this.put(name, content);
    this.changes.push("add");
    return "added" as const;
  }
  content() {
    const found = this.stored.filter((a) => a.name === ASSET);
    assert.equal(found.length, 1);
    return found[0].content;
  }
}

const noPause = async () => {};

await test("the release gets the file, once, and keeps the same one", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const release = new FakeRelease();
  release.put("latest.json", "{}");
  assert.equal(
    await putReleaseNotes(release, text, { pause: noPause }),
    "written",
  );
  assert.equal(release.content(), text);
  assert.equal(
    await putReleaseNotes(release, text, { pause: noPause }),
    "unchanged",
  );
  assert.deepEqual(release.changes, ["add"]);
});

await test("an older file in the release is replaced", async () => {
  const release = new FakeRelease();
  release.put(ASSET, "old\n");
  const text = buildReleaseNotes(TWO, TWO_DATES);
  assert.equal(
    await putReleaseNotes(release, text, { pause: noPause }),
    "written",
  );
  assert.equal(release.content(), text);
});

await test("another run's upload in the same moment is replaced by ours", async () => {
  const release = new FakeRelease();
  release.sneakIn = "another run's\n";
  const text = buildReleaseNotes(TWO, TWO_DATES);
  assert.equal(
    await putReleaseNotes(release, text, { pause: noPause }),
    "written",
  );
  assert.equal(release.content(), text);
});

await test("an upload under way is waited for, not deleted", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const release = new FakeRelease();
  release.put(ASSET, text);
  release.stored[0].state = "starter";
  let pauses = 0;
  const outcome = await putReleaseNotes(release, text, {
    pause: async () => {
      pauses++;
      release.stored[0].state = "uploaded";
    },
  });
  assert.equal(outcome, "unchanged");
  assert.equal(pauses, 1);
  assert.deepEqual(release.changes, []);
});

await test("an upload that stays under way is taken for broken and replaced", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const release = new FakeRelease();
  release.put(ASSET, "");
  release.stored[0].state = "starter";
  assert.equal(
    await putReleaseNotes(release, text, { pause: noPause }),
    "written",
  );
  assert.equal(release.content(), text);
  assert.deepEqual(release.changes, ["remove", "add"]);
});

await test("an upload in the last attempt is a success", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const release = new FakeRelease();
  release.put(ASSET, "old\n");
  assert.equal(
    await putReleaseNotes(release, text, { attempts: 1, pause: noPause }),
    "written",
  );
  assert.equal(release.content(), text);
});

await test("an upload that fails after the old file went says that the release has none now", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const release = new FakeRelease();
  release.put(ASSET, "old\n");
  release.add = async () => {
    throw new Error("Uploading release-notes.json: HTTP 502");
  };
  await assert.rejects(
    putReleaseNotes(release, text, { pause: noPause }),
    (error: Error) =>
      /HTTP 502/.test(error.message) &&
      /has no release-notes\.json now/.test(error.message),
  );
  // Without an old file to lose, the message says nothing of one.
  const empty = new FakeRelease();
  empty.add = release.add;
  await assert.rejects(
    putReleaseNotes(empty, text, { pause: noPause }),
    (error: Error) =>
      /HTTP 502/.test(error.message) && !/now/.test(error.message),
  );
});

await test("another file in a published release is replaced only when that is asked for", async () => {
  const text = buildReleaseNotes(TWO, TWO_DATES);
  const kept = new FakeRelease();
  kept.put(ASSET, "old\n");
  await assert.rejects(
    putReleaseNotes(kept, text, { pause: noPause, replaceOther: false }),
    (error: Error) => /published/.test(error.message),
  );
  assert.equal(kept.content(), "old\n");
  assert.deepEqual(kept.changes, []);
  // The same file, or none yet, needs no switch.
  const same = new FakeRelease();
  same.put(ASSET, text);
  assert.equal(
    await putReleaseNotes(same, text, { pause: noPause, replaceOther: false }),
    "unchanged",
  );
  const none = new FakeRelease();
  assert.equal(
    await putReleaseNotes(none, text, { pause: noPause, replaceOther: false }),
    "written",
  );
});

// --- both ways a release is built carry it ------------------------------------

type Step = { [key: string]: unknown };
function stepsOf(workflow: string, job: string): Step[] {
  const doc = YAML.parse(readFileSync(join(ROOT, workflow), "utf8")) as {
    jobs: Record<string, { steps: Step[] }>;
  };
  return doc.jobs[job].steps;
}
const runs = (step: Step, pattern: RegExp) =>
  typeof step.run === "string" && pattern.test(step.run);
const indexIn = (steps: Step[], pattern: RegExp) =>
  steps.findIndex((step) => runs(step, pattern));
const UPLOADS = /release-notes-json\.ts[^\n]*--repo "\$GITHUB_REPOSITORY"/;
const CHECKS = /release-notes-json\.ts[^\n]*--out /;

/** The upload never turns a release red, and says what to run instead. */
function assertGentleUpload(workflow: string, step: Step) {
  assert.equal(
    step["continue-on-error"],
    true,
    `${workflow}: the upload has continue-on-error`,
  );
  assert.match(
    String(step.run),
    /::warning::[^\n]*release-notes\.json[^\n]*bun scripts\/release-notes-json\.ts --repo/,
    `${workflow}: a failed upload warns with the call that makes up for it`,
  );
}

await test("the release workflow checks the notes before the draft, and uploads them gently", () => {
  const workflow = ".github/workflows/release-danywhere.yml";
  const steps = stepsOf(workflow, "create-release");
  const check = indexIn(steps, CHECKS);
  const draft = steps.findIndex(
    (step) => step.name === "Find or create the draft release",
  );
  const upload = indexIn(steps, UPLOADS);
  assert.ok(check >= 0, "a step checks the notes with --out");
  assert.ok(draft >= 0 && upload >= 0);
  assert.ok(check < draft, "the check comes before the draft is made or moved");
  assert.ok(draft < upload);
  assert.notEqual(
    steps[check]["continue-on-error"],
    true,
    "the check may fail",
  );
  assertGentleUpload(workflow, steps[upload]);
});

await test("the builder's workflow checks the notes before it fetches anything, and uploads them gently", () => {
  const workflow = ".github/workflows/release-packages-from-builder.yml";
  const steps = stepsOf(workflow, "packages");
  const check = indexIn(steps, CHECKS);
  const fetch = indexIn(steps, /release-packages-from-builder\.ts fetch\b/);
  const release = indexIn(steps, /release-packages-from-builder\.ts release\b/);
  const latest = indexIn(steps, /latest-json\.ts/);
  const upload = indexIn(steps, UPLOADS);
  assert.ok(check >= 0, "a step checks the notes with --out");
  assert.ok(check < release && check < fetch, "the check comes first");
  assert.notEqual(
    steps[check]["continue-on-error"],
    true,
    "the check may fail",
  );
  assert.ok(upload > latest, "the upload comes last");
  assertGentleUpload(workflow, steps[upload]);
  // A published release's file is replaced only with replace_published.
  const env = steps[upload].env as Record<string, string>;
  assert.equal(env.REPLACE_PUBLISHED, "${{ inputs.replace_published }}");
  assert.match(
    String(steps[upload].run),
    /"\$REPLACE_PUBLISHED" = true[^\n]*--replace-published/,
  );
});

console.log(`${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
