// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-translations.test.ts
//
// The placeholder rules of scripts/check-translations.ts on made-up
// translations, so each one is seen to fail without a real locale breaking
// it, and then on the real locales, which must pass.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  findPlaceholderProblems,
  findRetiredNames,
  placeholdersOf,
  type PlaceholderProblem,
  type TranslationData,
} from "./check-translations";

const failures: string[] = [];
let cases = 0;
const check = (name: string, run: () => void) => {
  cases += 1;
  try {
    run();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

// What counts as a placeholder
check("placeholders: interpolation, tags, literal tokens", () => {
  assert.deepEqual(
    [
      ...placeholdersOf(
        "Hi {{ name }}, <0>open</0> <keys/> or <keys /> ${output} " +
          "in <transcript> tags, $t(other.key), {{count}} and {{count}}",
      ),
    ].sort(),
    [
      "$t(other.key)",
      "${output}",
      "</0>",
      "<0>",
      "<keys/>",
      "<transcript>",
      "{{count}}",
      "{{name}}",
    ],
  );
});
check("placeholders: plain text has none", () => {
  assert.deepEqual([...placeholdersOf("5 < 7 and 9 > 8, {single}")], []);
});

const problems = (
  reference: TranslationData,
  translation: TranslationData,
  lang: string,
): PlaceholderProblem[] =>
  findPlaceholderProblems(reference, translation, lang);

const SIX = ["zero", "one", "two", "few", "many", "other"];
/** A counted text with all six forms, each the same text. */
const counted = (text: string): Record<string, string> =>
  Object.fromEntries(SIX.map((form) => [`n_${form}`, text]));

// Plain texts keep the placeholders of the English source
const reference = {
  greeting: "Hello {{name}}, you have {{count}} new {{kind}}",
  guide: "Read <guide>the guide</guide> and press <keys/>",
  prompt: "Use <code>${output}</code> or <transcript> tags",
  nested: { deep: "Model {{model}} ({{size}})" },
};
const good = {
  greeting: "Hallo {{name}}, du hast {{count}} neue {{kind}}",
  guide: "Lies <guide>die Anleitung</guide> und drück <keys/>",
  prompt: "Nimm <code>${output}</code> oder <transcript>-Tags",
  nested: { deep: "Modell {{model}} ({{size}})" },
};
check("a faithful translation passes", () => {
  assert.deepEqual(problems(reference, good, "de"), []);
});
check("a mistyped placeholder fails", () => {
  assert.deepEqual(
    problems(
      reference,
      { ...good, greeting: "Hallo {{name}}, du hast {{cout}} neue {{kind}}" },
      "de",
    ),
    [{ key: "greeting", missing: ["{{count}}"], extra: ["{{cout}}"] }],
  );
});
check("a forgotten placeholder fails", () => {
  assert.deepEqual(
    problems(
      reference,
      { ...good, nested: { deep: "Modell {{model}}" } },
      "de",
    ),
    [{ key: "nested.deep", missing: ["{{size}}"], extra: [] }],
  );
});
check("a translated placeholder fails", () => {
  assert.deepEqual(
    problems(
      reference,
      { ...good, greeting: "Hola {{nombre}}, tienes {{count}} {{kind}}" },
      "es",
    ),
    [{ key: "greeting", missing: ["{{name}}"], extra: ["{{nombre}}"] }],
  );
});
check("a lost or renamed tag fails", () => {
  assert.deepEqual(
    problems(
      reference,
      { ...good, guide: "Lies die Anleitung</guide> und drück <tasten/>" },
      "de",
    ),
    [
      {
        key: "guide",
        missing: ["<guide>", "<keys/>"],
        extra: ["<tasten/>"],
      },
    ],
  );
});
check("a translated literal token fails", () => {
  assert.deepEqual(
    problems(
      reference,
      { ...good, prompt: "Nimm <code>${ausgabe}</code> oder <transcript>" },
      "de",
    ),
    [{ key: "prompt", missing: ["${output}"], extra: ["${ausgabe}"] }],
  );
});
check("a missing key is left to the key check", () => {
  const { greeting: _dropped, ...rest } = good;
  assert.deepEqual(problems(reference, rest, "de"), []);
});

// Counted texts: a form may spell out the number only where it stands for
// one number alone in that language
const items = counted("{{count}} items");
const withForms = (forms: Record<string, string>) => ({ ...items, ...forms });
check("German may say 'one' and leave out unused forms' count", () => {
  assert.deepEqual(
    problems(
      items,
      withForms({
        n_zero: "keine Einträge",
        n_one: "ein Eintrag",
        n_few: "Einträge",
      }),
      "de",
    ),
    [],
  );
});
check("German must keep the count in the form for 2 and more", () => {
  assert.deepEqual(
    problems(items, withForms({ n_other: "viele Einträge" }), "de"),
    [{ key: "n_other", missing: ["{{count}}"], extra: [] }],
  );
});
check("Russian 'one' stands for 21 too and keeps the count", () => {
  assert.deepEqual(problems(items, withForms({ n_one: "одна запись" }), "ru"), [
    { key: "n_one", missing: ["{{count}}"], extra: [] },
  ]);
});
check("Slovenian 'two' stands for 102 too and keeps the count", () => {
  assert.deepEqual(problems(items, withForms({ n_two: "dva vnosa" }), "sl"), [
    { key: "n_two", missing: ["{{count}}"], extra: [] },
  ]);
});
check("Arabic 'two' is 2 alone and may spell it out", () => {
  assert.deepEqual(problems(items, withForms({ n_two: "إدخالان" }), "ar"), []);
});
check("French 'many' (a million) keeps the count", () => {
  assert.deepEqual(
    problems(items, withForms({ n_many: "des millions d’entrées" }), "fr"),
    [{ key: "n_many", missing: ["{{count}}"], extra: [] }],
  );
});
check("Japanese uses 'other' alone and keeps the count there", () => {
  assert.deepEqual(
    problems(
      items,
      withForms({ n_one: "項目", n_two: "項目", n_other: "項目" }),
      "ja",
    ),
    [{ key: "n_other", missing: ["{{count}}"], extra: [] }],
  );
});
check("an unused form may not bring a placeholder of its own", () => {
  assert.deepEqual(
    problems(items, withForms({ n_few: "{{count}} {{was}}" }), "de"),
    [{ key: "n_few", missing: [], extra: ["{{was}}"] }],
  );
});
check("a counted text whose English shows no count shows none", () => {
  const names = counted("{{languages}} are already added.");
  assert.deepEqual(
    problems(
      names,
      { ...names, n_other: "{{count}} Sprachen: {{languages}}" },
      "de",
    ),
    [{ key: "n_other", missing: [], extra: ["{{count}}"] }],
  );
});
check("a counted text keeps its other placeholders in every form", () => {
  const named = counted("{{languages}}: no model hears these well yet");
  assert.deepEqual(
    problems(named, { ...named, n_zero: "kein Modell versteht sie" }, "de"),
    [{ key: "n_zero", missing: ["{{languages}}"], extra: [] }],
  );
});

// Texts whose form the code picks (`_one` for 1, `_other` for the rest,
// as English gives only these two)
const picked = {
  p_one: "{{name}} may be blocking 1 shortcut",
  p_other: "{{name}} may be blocking {{count}} shortcuts",
};
check("a form the code picks for 1 alone may spell out the number", () => {
  assert.deepEqual(
    problems(
      picked,
      {
        p_one: "{{name}} может блокировать одно сочетание",
        p_other: "{{name}} может блокировать {{count}} сочетаний",
      },
      "ru",
    ),
    [],
  );
});
check("the form the code picks for the rest keeps the count", () => {
  assert.deepEqual(
    problems(
      picked,
      {
        p_one: "{{name}} blockiert vielleicht 1 Tastenkombination",
        p_other: "{{name}} blockiert vielleicht mehrere",
      },
      "de",
    ),
    [{ key: "p_other", missing: ["{{count}}"], extra: [] }],
  );
});

// Names the app gave up: "Collected Context" is "Pieces", "Kontextablage"
// is "Bausteine"
const retiredKeys = (data: TranslationData, lang: string) =>
  findRetiredNames(data, lang).map(({ key }) => key);
check("retired names: the old English name, however written", () => {
  assert.deepEqual(
    retiredKeys(
      {
        a: { title: "Collected Context" },
        b: "Remove all 3 pieces of collected context?",
        c: "Send Pieces",
        // The keys keep their old names; only texts count.
        collectedContext: { removeAll: "Remove All" },
      },
      "en",
    ),
    ["a.title", "b"],
  );
});
check("retired names: the old German name and its words", () => {
  assert.deepEqual(
    retiredKeys(
      {
        a: "Kontextablage senden",
        b: "Die Ablage ist leer",
        c: "Gesammelter Kontext",
        d: "Bausteine mitsenden",
        // Dropping a file is another "ablegen".
        e: "Zum Transkribieren ablegen",
      },
      "de",
    ),
    ["a", "b", "c"],
  );
});
check("retired names: a German key combination is no \"Kürzel\"", () => {
  assert.deepEqual(
    retiredKeys(
      {
        a: "„Senden“ verwendet dieses Kürzel schon",
        b: "Ausgelassene Kürzel",
        c: "„Senden“ verwendet diese Tastenkombination schon",
      },
      "de",
    ),
    ["a", "b"],
  );
});
check("retired names: another language's words are its own", () => {
  assert.deepEqual(retiredKeys({ a: "Collected Context" }, "fr"), []);
});

// The real locales pass
const localesDir = fileURLToPath(
  new URL("../src/i18n/locales", import.meta.url),
);
const load = (lang: string): TranslationData =>
  JSON.parse(readFileSync(join(localesDir, lang, "translation.json"), "utf8"));
const languages = readdirSync(localesDir).filter(
  (name) =>
    name !== "en" && existsSync(join(localesDir, name, "translation.json")),
);
check("the real locales pass", () => {
  const english = load("en");
  const found = Object.fromEntries(
    languages
      .map((lang) => [lang, findPlaceholderProblems(english, load(lang), lang)])
      .filter(([, list]) => (list as PlaceholderProblem[]).length > 0),
  );
  assert.deepEqual(found, {});
});
check("no real locale brings back a retired name", () => {
  const found = Object.fromEntries(
    ["en", ...languages]
      .map((lang) => [lang, findRetiredNames(load(lang), lang)])
      .filter(([, list]) => (list as unknown[]).length > 0),
  );
  assert.deepEqual(found, {});
});

if (failures.length > 0) {
  console.error(`check-translations: ${failures.length} of ${cases} failed`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(
  `check-translations: ${cases} cases passed, ${languages.length} locales checked`,
);
