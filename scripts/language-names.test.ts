// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/language-names.test.ts
//
// The tray's table of language names (scripts/language-names.ts) against the
// window's names, and the check that says when the table is out of date.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "fs";
import { join } from "path";
import { languageName } from "../src/lib/constants/languages";
import {
  appLanguages,
  buildTable,
  expectedTable,
  render,
  sameIcu,
  staleness,
  TABLE,
  type Table,
} from "./language-names";

const ROOT = join(import.meta.dir, "..");
let failures = 0;
function check(name: string, run: () => void) {
  try {
    run();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.error(`FAIL ${name}\n${(error as Error).message}`);
  }
}

const path = join(ROOT, TABLE);
const table: Table | null = existsSync(path)
  ? (JSON.parse(readFileSync(path, "utf8")) as Table)
  : null;
const expected = expectedTable(ROOT);
const codes = expected.names.en.map(([code]) => code);

check("the table is up to date with the locales and the catalog", () => {
  const current = existsSync(path) ? readFileSync(path, "utf8") : null;
  assert.deepEqual(staleness(current, expected), []);
});

check("every app language names every dictation language", () => {
  assert.ok(table, `${TABLE} is missing`);
  assert.deepEqual(Object.keys(table.names).sort(), appLanguages(ROOT));
  assert.ok(codes.length > 100, `${codes.length} dictation languages`);
  for (const [locale, pairs] of Object.entries(table.names)) {
    assert.deepEqual(
      pairs.map(([code]) => code).sort(),
      [...codes].sort(),
      locale,
    );
    for (const [code, name] of pairs) {
      assert.ok(name.trim().length > 0, `${locale} ${code}: empty`);
      assert.notEqual(name.toLowerCase(), code, `${locale}: a code`);
    }
  }
});

// The names the tray reads are the window's, name for name. Another ICU (the
// same Bun has the system's on macOS) names and orders a few differently.
const comparable = table !== null && sameIcu(table, expected);
if (!comparable)
  console.log(
    `     names and order not compared: ICU ${table?.icu} in the table, ${expected.icu} here`,
  );

check("the table's names are the window's", () => {
  assert.ok(table, `${TABLE} is missing`);
  if (!comparable) return;
  let compared = 0;
  for (const [locale, pairs] of Object.entries(table.names)) {
    for (const [code, name] of pairs) {
      assert.equal(name, languageName(code, locale), `${locale} ${code}`);
      compared++;
    }
  }
  assert.equal(compared, appLanguages(ROOT).length * codes.length);
});

check("each app language's names are in its collation's order", () => {
  assert.ok(table, `${TABLE} is missing`);
  if (!comparable) return;
  for (const [locale, pairs] of Object.entries(table.names)) {
    const collator = new Intl.Collator(locale);
    for (let i = 1; i < pairs.length; i++)
      assert.ok(
        collator.compare(pairs[i - 1][1], pairs[i][1]) <= 0,
        `${locale}: ${pairs[i - 1][1]} before ${pairs[i][1]}`,
      );
  }
  const fr = table.names.fr.map(([code]) => code);
  // French puts "écossais" among the e, not after the z.
  assert.ok(fr.indexOf("sco") < fr.indexOf("es"), "fr: écossais, espagnol");
});

check("a new app language without running the script fails", () => {
  const old = buildTable(["de", "en"], ["de", "en", "fr"], "78.3");
  const added = buildTable(["de", "en", "xx"], ["de", "en", "fr"], "78.3");
  const problems = staleness(render(old), added);
  assert.equal(problems.length, 1, problems.join("\n"));
  assert.match(problems[0], /app languages without names: xx/);
  assert.match(problems[0], /bun run language-names/);
  assert.deepEqual(staleness(render(added), added), []);
});

check("a new dictation language fails too, with any ICU", () => {
  const old = buildTable(["en"], ["de", "en"], "78.3");
  const more = buildTable(["en"], ["de", "en", "fr"], "78.3");
  assert.match(
    staleness(render(old), more).join("\n"),
    /dictation languages without names: fr/,
  );
  const moreOtherIcu = buildTable(["en"], ["de", "en", "fr"], "78.1");
  assert.match(
    staleness(render(old), moreOtherIcu).join("\n"),
    /dictation languages without names: fr/,
  );
  assert.match(staleness(null, old).join("\n"), /missing/);
});

check("a name that differs counts only with the same ICU", () => {
  const expected = buildTable(["en"], ["de", "en"], "78.3");
  const renamed = buildTable(["en"], ["de", "en"], "78.3");
  renamed.names.en[0][1] = "Ingles";
  assert.match(staleness(render(renamed), expected).join("\n"), /differ/);
  assert.deepEqual(
    staleness(render({ ...renamed, icu: "78.1" }), expected),
    [],
  );
});

if (failures > 0) {
  console.error(`${failures} failed`);
  process.exit(1);
}
console.log("all passed");
