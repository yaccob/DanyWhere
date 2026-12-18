// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/whats-new/releaseNoteFiles.test.ts
import assert from "node:assert";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { LANGUAGE_METADATA } from "../../i18n/languages";
import {
  parseReleaseNotePath,
  pickReleaseNoteMarkdown,
  versionNotesOf,
} from "./releaseNoteFiles";

let failures = 0;
let checks = 0;
const check = (name: string, actual: unknown, expected: unknown) => {
  checks += 1;
  try {
    assert.deepStrictEqual(actual, expected);
  } catch {
    failures += 1;
    console.error(
      `FAIL ${name}: got ${JSON.stringify(actual)}, want ${JSON.stringify(expected)}`,
    );
  }
};

const dir = "../../content/release-notes";

// A note named only by a version, as Handy named its notes, is never shown
// as DanyWhere news, whatever DanyWhere's own version is.
check("Handy note", parseReleaseNotePath(`${dir}/0.9.7.md`), null);
check("Handy-like name", parseReleaseNotePath(`${dir}/0.1.0.md`), null);
check("README", parseReleaseNotePath(`${dir}/README.md`), null);

// DanyWhere's own notes are named danywhere-<version>.md (English, the
// fallback for every language) ...
check("English note", parseReleaseNotePath(`${dir}/danywhere-0.1.1.md`), {
  version: "0.1.1",
  language: null,
});
check("major version", parseReleaseNotePath(`${dir}/danywhere-1.0.0.md`), {
  version: "1.0.0",
  language: null,
});
// ... and danywhere-<version>.<language>.md for a translation.
check("German note", parseReleaseNotePath(`${dir}/danywhere-0.1.4.de.md`), {
  version: "0.1.4",
  language: "de",
});
check(
  "regional language",
  parseReleaseNotePath(`${dir}/danywhere-0.1.4.zh-TW.md`),
  { version: "0.1.4", language: "zh-TW" },
);
check("not a version", parseReleaseNotePath(`${dir}/danywhere-draft.md`), null);

// The note in the app's language, else its base language, else English.
const notes = { "": "english", de: "deutsch", zh: "chinese" };
check("exact language", pickReleaseNoteMarkdown(notes, "de"), "deutsch");
check("language case", pickReleaseNoteMarkdown(notes, "DE"), "deutsch");
check("regional variant", pickReleaseNoteMarkdown(notes, "de-AT"), "deutsch");
check("base of zh-TW", pickReleaseNoteMarkdown(notes, "zh-TW"), "chinese");
check("untranslated", pickReleaseNoteMarkdown(notes, "fr"), "english");
check("English itself", pickReleaseNoteMarkdown(notes, "en"), "english");
check("no language", pickReleaseNoteMarkdown(notes, ""), "english");
check(
  "regional file wins",
  pickReleaseNoteMarkdown({ "": "english", "zh-TW": "traditional" }, "zh-TW"),
  "traditional",
);
check(
  "no English file",
  pickReleaseNoteMarkdown({ de: "deutsch" }, "fr"),
  null,
);

// The bundled notes themselves: every translation has its English file and
// names a language the app offers.
const bundled = readdirSync(new URL(`${dir}/`, import.meta.url))
  .map((name) => parseReleaseNotePath(`${dir}/${name}`))
  .filter((file) => file !== null);
const englishVersions = new Set(
  bundled.filter((f) => f.language === null).map((f) => f.version),
);
for (const file of bundled.filter((f) => f.language !== null)) {
  check(
    `danywhere-${file.version}.${file.language}.md has an English file`,
    englishVersions.has(file.version),
    true,
  );
  check(
    `danywhere-${file.version}.${file.language}.md names an app language`,
    file.language! in LANGUAGE_METADATA,
    true,
  );
}

// Every English note comes with a German one laid out alike: both start with
// a section, and they have as many sections ("## ") and points ("- "), so a
// point added to one isn't missing from the other.
const layout = (name: string) => {
  const lines = readFileSync(
    new URL(`${dir}/${name}`, import.meta.url),
    "utf8",
  ).split("\n");
  return {
    startsWithSection: lines[0].startsWith("## "),
    sections: lines.filter((line) => line.startsWith("## ")).length,
    points: lines.filter((line) => line.startsWith("- ")).length,
  };
};
const germanVersions = new Set(
  bundled.filter((f) => f.language === "de").map((f) => f.version),
);
for (const version of englishVersions) {
  check(
    `danywhere-${version}.md has a German note`,
    germanVersions.has(version),
    true,
  );
  if (!germanVersions.has(version)) continue;
  const english = layout(`danywhere-${version}.md`);
  check(
    `danywhere-${version}.md starts with a section`,
    english.startsWithSection,
    true,
  );
  check(
    `danywhere-${version}.de.md is laid out as the English note`,
    layout(`danywhere-${version}.de.md`),
    english,
  );
}

// The folder holds DanyWhere's notes and nothing else: Handy's notes, which
// the app never showed, are gone, and so are the images only they used.
for (const name of readdirSync(new URL(`${dir}/`, import.meta.url))) {
  check(
    `${name} is DanyWhere's note or the README`,
    name === "README.md" || parseReleaseNotePath(`${dir}/${name}`) !== null,
    true,
  );
}
const noteTexts = readdirSync(new URL(`${dir}/`, import.meta.url))
  .filter((name) => parseReleaseNotePath(`${dir}/${name}`) !== null)
  .map((name) =>
    readFileSync(new URL(`${dir}/${name}`, import.meta.url), "utf8"),
  )
  .join("\n");
const imagesDir = new URL("../../../public/release-notes/", import.meta.url);
const imageFolders = existsSync(imagesDir) ? readdirSync(imagesDir) : [];
for (const folder of imageFolders) {
  check(
    `public/release-notes/${folder} is used by one of DanyWhere's notes`,
    noteTexts.includes(`/release-notes/${folder}/`),
    true,
  );
}

// The notes inside the program as the backend's rule of the news after an
// update reads them (`get_news_after_update`): one entry per version, its
// languages by code with English as `en`, its day from release-dates.json,
// newest first; Handy's notes and files of no version left out.
check(
  "the bundled notes as versions",
  versionNotesOf(
    {
      [`${dir}/danywhere-0.10.1.md`]: "## A",
      [`${dir}/danywhere-0.10.1.de.md`]: "## A de",
      [`${dir}/danywhere-0.9.10.md`]: "## B",
      [`${dir}/danywhere-0.11.0.zh-TW.md`]: "## C zh-TW",
      [`${dir}/0.9.7.md`]: "## Handy",
      [`${dir}/README.md`]: "# Readme",
    },
    { "0.10.1": "2026-12-15", "0.9.10": "2026-12-15" },
  ),
  [
    {
      version: "0.11.0",
      date: "",
      notes: { "zh-TW": "## C zh-TW" },
    },
    {
      version: "0.10.1",
      date: "2026-12-15",
      notes: { en: "## A", de: "## A de" },
    },
    { version: "0.9.10", date: "2026-12-15", notes: { en: "## B" } },
  ],
);

if (failures > 0) {
  console.error(`release note files: ${failures} of ${checks} checks failed`);
  process.exit(1);
}
console.log(`release note files: all ${checks} checks passed`);
