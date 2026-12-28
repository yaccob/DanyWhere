// Standalone assert check. Run with:
//   bun src/i18n/workflowStates.test.ts
//
// The page Workflow says "state" where it means a state, in every language,
// and the word for the circle only where the shape in the picture is meant,
// clicked, pointed at or described. A state's name stands in the case the
// words before it ask for, and no text about the way back reads like the key
// ⌫.
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const dir = fileURLToPath(new URL("locales/", import.meta.url));
const locales = readdirSync(dir).map((locale) => ({
  locale,
  tree: JSON.parse(
    readFileSync(`${dir}${locale}/translation.json`, "utf8"),
  ) as Tree,
}));
assert.equal(locales.length, 28);

const valueAt = (tree: Tree, path: string): string => {
  let node: unknown = tree;
  for (const part of path.split(".")) node = (node as Tree | undefined)?.[part];
  assert.equal(typeof node, "string", `${path} is a text`);
  return node as string;
};

/** Every text below `tree` with its path. */
const textsOf = (tree: Tree, above = ""): [string, string][] =>
  Object.entries(tree).flatMap(([key, value]) =>
    typeof value === "string"
      ? [[`${above}${key}`, value] as [string, string]]
      : textsOf(value as Tree, `${above}${key}.`),
  );

/** The word for the shape, with its forms. */
const CIRCLE: Record<string, RegExp> = {
  ar: /دائر|دوائر/,
  bg: /кръг/i,
  ca: /cercle/i,
  cs: /(?<!\p{L})kru[hz]/iu,
  da: /cirk/i,
  de: /kreis/i,
  en: /circle/i,
  es: /círculo/i,
  fr: /cercle/i,
  he: /עיגול|מעגל/,
  hi: /वृत्त/,
  hu: /(?<!\p{L})kör(?!ny|ü)/iu,
  id: /lingkaran/i,
  it: /cerchi/i,
  ja: /丸|円/,
  ko: /(?<!\p{L})원(?=[\s을이은에의으]|$)/u,
  ne: /गोल|वृत्त/,
  nl: /cirkel/i,
  pl: /(?<!\p{L})k(?:oło|oła|ole|ół|ołach)(?!\p{L})/iu,
  pt: /círculo/i,
  ru: /(?<!\p{L})круг/iu,
  sl: /(?<!\p{L})krog/iu,
  sv: /cirkel|cirkl/i,
  tr: /daire/i,
  uk: /(?<!\p{L})(?:кол[оаіу]|колах|кіл)(?!\p{L})/iu,
  vi: /vòng/i,
  zh: /圆/,
  "zh-TW": /圓/,
};

/** Where the shape itself is meant: described, clicked, pointed at, or as the
 * place at which something stands. */
const THE_SHAPE = [
  "description",
  "edit.clickHint",
  "edit.picking",
  "edit.newStateWhy",
  "edit.circleNameShown",
  "edit.circleNameInPicture",
  "addHere.hint",
  "possible.newState",
];

/** What says something about the way back from a new state. */
const WAY_BACK = [
  "backKey",
  "backKeyTo",
  "noBackKeyYet",
  "chooseOtherKey",
  "newStateWhy",
  "newCircleWaits",
  "backDoes",
  "thenBackTo",
];

for (const { locale, tree } of locales) {
  const workflow = (tree.settings as Tree).workflow as Tree;
  for (const [path, text] of textsOf(workflow))
    assert.equal(
      CIRCLE[locale].test(text.replace(/{{\w+}}/g, "")),
      THE_SHAPE.includes(path),
      `${locale} ${path}: ${text}`,
    );
  // The key ⌫ by this language's name for it, and by its usual one.
  const names = [valueAt(tree, "keyNames.backspace"), "Backspace", "⌫"];
  for (const key of WAY_BACK) {
    const text = valueAt(workflow, `edit.${key}`).toLowerCase();
    for (const name of names)
      assert.ok(
        !text.includes(name.toLowerCase()),
        `${locale} edit.${key} reads like the key ${name}: ${text}`,
      );
  }
}

/** The state's names after "leads to", "from" and "in", where a language
 * bends them. */
const CASES: Record<string, [to: string, from: string, within: string]> = {
  cs: ["stavu {{n}}|klidu", "ze stavu {{n}}|z klidu", "ve stavu {{n}}|v klidu"],
  de: [
    "Zustand {{n}}|der Ruhe",
    "Zustand {{n}}|der Ruhe",
    "Zustand {{n}}|der Ruhe",
  ],
  es: [
    "al estado {{n}}|al reposo",
    "el estado {{n}}|el reposo",
    "el estado {{n}}|el reposo",
  ],
  hu: [
    "{{n}}. állapotba|nyugalomba",
    "{{n}}. állapotból|nyugalomból",
    "{{n}}. állapotban|nyugalomban",
  ],
  it: [
    "allo stato {{n}}|a riposo",
    "dallo stato {{n}}|dal riposo",
    "nello stato {{n}}|a riposo",
  ],
  pl: [
    "stanu {{n}}|spoczynku",
    "stanu {{n}}|spoczynku",
    "stanie {{n}}|spoczynku",
  ],
  pt: [
    "ao estado {{n}}|ao repouso",
    "do estado {{n}}|do repouso",
    "no estado {{n}}|no repouso",
  ],
  ru: [
    "состояние {{n}}|покой",
    "состояния {{n}}|покоя",
    "состоянии {{n}}|покое",
  ],
  sl: [
    "stanje {{n}}|mirovanje",
    "stanja {{n}}|mirovanja",
    "stanju {{n}}|mirovanju",
  ],
  tr: [
    "{{n}}. duruma|beklemeye",
    "{{n}}. durumdan|beklemeden",
    "{{n}}. durumda|beklemede",
  ],
  uk: ["стану {{n}}|спокою", "стану {{n}}|спокою", "стані {{n}}|спокої"],
};
for (const [locale, forms] of Object.entries(CASES)) {
  const { tree } = locales.find((one) => one.locale === locale)!;
  const said = ["To", "From", "In"].map((after) =>
    ["state", "rest"]
      .map((name) => valueAt(tree, `settings.workflow.edit.${name}${after}`))
      .join("|"),
  );
  assert.deepEqual(said, forms, locale);
}

console.log(`workflowStates.test.ts: ${locales.length} languages`);
