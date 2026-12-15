// scripts/language-names.ts — The dictation languages' names in every app language
//
// The settings window names a dictation language with `Intl.DisplayNames` in
// the app's language (`languageName` in src/lib/constants/languages.ts). The
// tray is built in Rust, which has no `Intl`, so it reads the same names from
// a table this script writes: src-tauri/crates/danywhere-core/data/language-names.json,
// which danywhere-core's build.rs compiles into the program.
//
// The table holds, for every app language (each folder under
// src/i18n/locales/) and every dictation language the app knows (the
// languages of every model in the catalog, by their `languageIdentity`: the
// package's catalog and src-tauri's copy of it), the name the window's own
// `languageName` gives. Its source is the CLDR data in the ICU of the Bun that
// runs the script, so the build needs no network. Each app language's names
// are in the order of that language's collation (`Intl.Collator`), which the
// tray sorts by.
//
// The same Bun has another ICU on macOS (the system's) than on Linux, and a
// few names differ between two versions. So the table says which ICU it was
// written with, and only a Bun with the same one compares the names; every
// other one checks that no app language and no dictation language is missing.
//
// Run with:
//   bun run language-names          write the table
//   bun run check:language-names    fail when it is out of date (CI)

import { catalog, languageIdentity } from "@handy-computer/models";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "fs";
import { join } from "path";
import { languageName } from "../src/lib/constants/languages";

/** The table, from the repository's root. */
export const TABLE = "src-tauri/crates/danywhere-core/data/language-names.json";
const LOCALES = "src/i18n/locales";
const CORE_CATALOG = "src-tauri/crates/danywhere-core/src/catalog/catalog.json";

/** What to run when the table is out of date. */
export const FIX = "run `bun run language-names` and commit the table";

export type Table = {
  /** The ICU (and with it the CLDR) the names come from. */
  icu: string;
  /** Per app language: [code, name] in the order of its collation. */
  names: Record<string, [string, string][]>;
};

type CatalogLike = { models: { languages?: readonly string[] }[] };

/** The app languages: the folders under src/i18n/locales/, sorted. */
export function appLanguages(root: string): string[] {
  return readdirSync(join(root, LOCALES), { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
}

/** Every dictation language of the catalogs, one code per language. */
export function dictationLanguages(catalogs: CatalogLike[]): string[] {
  const codes = new Set<string>();
  for (const { models } of catalogs)
    for (const model of models)
      for (const code of model.languages ?? [])
        codes.add(languageIdentity(code));
  return [...codes].sort();
}

/** The table for these app languages and dictation languages, with the
 * window's names and each app language's collation. */
export function buildTable(
  locales: string[],
  codes: string[],
  icu: string,
): Table {
  const names: Table["names"] = {};
  for (const locale of [...locales].sort()) {
    const collator = new Intl.Collator(locale);
    names[locale] = codes
      .map((code): [string, string] => [code, languageName(code, locale)])
      .sort(
        ([codeA, a], [codeB, b]) =>
          collator.compare(a, b) || (codeA < codeB ? -1 : 1),
      );
  }
  return { icu, names };
}

/** The table as the file holds it: one name per line, so a diff shows it. */
export function render(table: Table): string {
  const lines = [
    "{",
    `  "$comment": ${JSON.stringify(
      "Written by scripts/language-names.ts from the window's own names (Intl.DisplayNames, CLDR); don't edit. Per app language: [code, name] in the order of its collation.",
    )},`,
    `  "icu": ${JSON.stringify(table.icu)},`,
    `  "names": {`,
  ];
  const locales = Object.keys(table.names);
  locales.forEach((locale, i) => {
    lines.push(`    ${JSON.stringify(locale)}: [`);
    const pairs = table.names[locale];
    pairs.forEach(([code, name], j) => {
      const comma = j < pairs.length - 1 ? "," : "";
      lines.push(
        `      [${JSON.stringify(code)}, ${JSON.stringify(name)}]${comma}`,
      );
    });
    lines.push(`    ]${i < locales.length - 1 ? "," : ""}`);
  });
  lines.push("  }", "}", "");
  return lines.join("\n");
}

/** Whether the names of the two tables can be compared: both come from the
 * same ICU. */
export function sameIcu(table: Table, expected: Table): boolean {
  return table.icu === expected.icu;
}

/** What is out of date in the file's text against the table it should hold,
 * each problem a line; none when it is up to date. The names count only where
 * both come from the same ICU. */
export function staleness(current: string | null, expected: Table): string[] {
  if (current === null) return [`${TABLE} is missing; ${FIX}`];
  let table: Table;
  try {
    table = JSON.parse(current) as Table;
  } catch {
    return [`${TABLE} can't be read; ${FIX}`];
  }
  const problems: string[] = [];
  const have = Object.keys(table.names ?? {});
  const want = Object.keys(expected.names);
  const missing = want.filter((locale) => !have.includes(locale));
  if (missing.length > 0)
    problems.push(`app languages without names: ${missing.join(", ")}`);
  const gone = have.filter((locale) => !want.includes(locale));
  if (gone.length > 0)
    problems.push(`names of app languages that are gone: ${gone.join(", ")}`);
  const haveCodes = new Set(
    Object.values(table.names ?? {}).flatMap((pairs) => pairs.map(([c]) => c)),
  );
  const wantCodes = expected.names[want[0]]?.map(([code]) => code) ?? [];
  const noName = wantCodes.filter((code) => !haveCodes.has(code));
  if (noName.length > 0)
    problems.push(`dictation languages without names: ${noName.join(", ")}`);
  if (
    problems.length === 0 &&
    sameIcu(table, expected) &&
    current !== render(expected)
  )
    problems.push("names or their order differ from the window's");
  return problems.map((problem) => `${TABLE}: ${problem}; ${FIX}`);
}

/** The table this repository should hold, with this Bun's ICU. */
export function expectedTable(root: string): Table {
  const core = JSON.parse(
    readFileSync(join(root, CORE_CATALOG), "utf8"),
  ) as CatalogLike;
  return buildTable(
    appLanguages(root),
    dictationLanguages([catalog as CatalogLike, core]),
    process.versions.icu ?? "unknown",
  );
}

if (import.meta.main) {
  const root = join(import.meta.dir, "..");
  const path = join(root, TABLE);
  const expected = expectedTable(root);
  const locales = Object.keys(expected.names).length;
  const codes = Object.values(expected.names)[0]?.length ?? 0;
  if (process.argv.includes("--check")) {
    const current = existsSync(path) ? readFileSync(path, "utf8") : null;
    const problems = staleness(current, expected);
    if (problems.length > 0) {
      for (const problem of problems) console.error(problem);
      process.exit(1);
    }
    const { icu } = JSON.parse(current ?? "{}") as Table;
    console.log(
      `${TABLE} names ${codes} dictation languages in ${locales} app languages` +
        (icu === expected.icu
          ? ""
          : ` (written with ICU ${icu}; this Bun has ICU ${expected.icu}, so the names themselves weren't compared)`),
    );
  } else {
    writeFileSync(path, render(expected));
    console.log(
      `${TABLE}: ${codes} dictation languages in ${locales} app languages (ICU ${expected.icu})`,
    );
  }
}
