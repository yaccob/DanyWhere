// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/i18n/wordLists.test.ts
//
// The person may keep several word lists: the one of the defaults and of each
// profile, a profile's additional words and any number of additional lists.
// Wherever a text names the word lists as a whole (the tray's submenu, the
// field of the defaults, the step after the setup, the check of the names,
// the check of the names), it says "word lists" in the plural, in every
// language that marks a plural. Only a text about exactly one list keeps the
// singular: the field "Word List" of the defaults and of each profile
// (`custom_words`, one list per layer by its design) and the sentences that
// name that one field (`SINGULAR`).
import assert from "node:assert";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const dir = fileURLToPath(new URL("locales/", import.meta.url));

const valueAt = (tree: Tree, path: string): string => {
  let node: unknown = tree;
  for (const part of path.split(".")) node = (node as Tree)[part];
  assert.equal(typeof node, "string", `${path} is a text`);
  return node as string;
};

/** Each key with how often its text names the word lists. */
const KEYS: [string, number][] = [
  ["tray.wordList", 1],
  ["onboarding.done.panel.openTermsRecognition", 1],
  ["onboarding.done.panel.openTermsCheck", 1],
  ["onboarding.done.panel.openTermsNothing", 1],
  ["settings.advanced.wordLists.llmCheckDescription", 1],
  ["settings.advanced.wordLists.llmCheckDescriptionServer", 1],
  ["settings.advanced.wordLists.llmCheckDescriptionOwnServer", 1],
  ["settings.advanced.wordLists.llmCheckDescriptionServerForward", 1],
  ["settings.advanced.wordLists.llmCheckDescriptionServerForwardInDefaults", 1],
  ["errors.wordListCheckFailed.provider", 1],
  ["errors.wordListCheckFailed.timeout", 1],
  ["errors.wordListCheckFailed.unreadable", 1],
  ["errors.wordListCheckFailed.server", 1],
];

/** Texts about the one field `custom_words`, which is exactly one list in
 * the defaults and in each profile, and about one list of several (the one
 * a step of the workflow names): they keep the singular. */
const ONE_LIST = [
  "settings.profileView.fields.customWords",
  "settings.advanced.wordLists.groupDescription",
  "settings.advanced.wordLists.profileDescription",
  "settings.advanced.wordLists.activeDescription",
  "settings.workflow.previous.parts.word_list",
];

/** The plural of "word list" in each language, in the forms its sentences
 * take. */
const PLURAL: Record<string, RegExp> = {
  ar: /قوائم/g,
  bg: /списъци/gi,
  ca: /llistes de paraules/gi,
  cs: /seznam(?:y|ů) slov/gi,
  da: /ordlister/gi,
  de: /Wortlisten/g,
  en: /word lists/gi,
  es: /listas de palabras/gi,
  fr: /listes de mots/gi,
  he: /רשימות/g,
  hi: /सूचियाँ|सूचियों/g,
  hu: /szólisták|szólistái/gi,
  it: /elenchi di parole/gi,
  ne: /सूचीहरू/g,
  nl: /woordenlijsten/gi,
  pl: /(?:listy|list|listami|listach) słów/gi,
  pt: /listas de palavras/gi,
  ru: /списк(?:и|ов|ами|ам) слов/gi,
  sl: /seznam(?:i|e|ih|ov) besed/gi,
  sv: /ordlistor/gi,
  tr: /listeler/gi,
  uk: /списк(?:и|ів|ами) слів/gi,
  vi: /các danh sách từ/gi,
};

/** Languages whose nouns mark no plural: the one word stands for one list
 * and for several. */
const NO_PLURAL = new Set(["id", "ja", "ko", "zh", "zh-TW"]);

/** Texts whose form of "word list" stands for several lists as well in
 * that language: English names the check by a compound noun, whose first
 * part stays singular, and Vietnamese marks a plural with "các" in a
 * sentence but not in a bare label. */
const UNMARKED: Record<string, Set<string>> = {
  en: new Set([
    "errors.wordListCheckFailed.provider",
    "errors.wordListCheckFailed.timeout",
    "errors.wordListCheckFailed.unreadable",
    "errors.wordListCheckFailed.server",
  ]),
  vi: new Set(["tray.wordList", "settings.profileView.fields.customWords"]),
};

const failures: string[] = [];
const languages = readdirSync(dir).sort();
for (const language of languages) {
  if (NO_PLURAL.has(language)) continue;
  const plural = PLURAL[language];
  if (!plural) {
    failures.push(`${language}: no plural of "word list" known to this test`);
    continue;
  }
  const tree = JSON.parse(
    readFileSync(`${dir}${language}/translation.json`, "utf8"),
  ) as Tree;
  for (const [key, times] of KEYS) {
    if (UNMARKED[language]?.has(key)) continue;
    const text = valueAt(tree, key);
    const found = text.match(plural)?.length ?? 0;
    if (found < times) {
      failures.push(
        `${language} ${key}: names the word lists ${found} of ${times} times in the plural: ${text}`,
      );
    }
  }
}

// German and English: the singular stays only where a text speaks of exactly
// one list.
const SINGULAR: Record<string, RegExp> = {
  de: /Wortliste(?!n)/,
  en: /word list(?!s)/i,
};
for (const [language, one] of Object.entries(SINGULAR)) {
  const tree = JSON.parse(
    readFileSync(`${dir}${language}/translation.json`, "utf8"),
  ) as Tree;
  for (const key of ONE_LIST) {
    if (!one.test(valueAt(tree, key))) {
      failures.push(`${language} ${key}: names its one list in the plural`);
    }
  }
}
const german = readFileSync(`${dir}de/translation.json`, "utf8");
const singular = german.match(/^.*Wortliste(?!n).*$/gm) ?? [];
const oneListKeys = new Set(ONE_LIST.map((key) => key.split(".").pop()));
for (const line of singular) {
  const key = line.trim().match(/^"([^"]+)"/)?.[1];
  if (!key || !oneListKeys.has(key)) {
    failures.push(`de, singular: ${line.trim()}`);
  }
}

assert.deepEqual(failures, [], `\n${failures.join("\n")}`);
console.log(
  `word lists in the plural: ${KEYS.length} texts in ${
    languages.length - NO_PLURAL.size
  } languages`,
);
