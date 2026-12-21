// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/workflow-words.test.ts
//
// Since the page Workflow alone sets what an end does, an end has steps
// ("post-process", "append a text", "press a key"), no boxes to tick and
// no field "Append" or "Send Pieces". Neither the app's texts (English and
// German, which the others are translated from) nor the manual, its
// diagrams and its style guide may speak of them again.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "fs";
import { join, relative, resolve } from "path";

const root = resolve(import.meta.dir, "..");

/** What an end no longer has, as words of each language. */
const FIELD_APPEND =
  /[“"]Append[”"]|\*\*Append\*\*|„Anhängen“|\*\*Anhängen\*\*|«Añadir al final»|\*\*Añadir al final\*\*|«\s?Ajouter à la fin\s?»|\*\*Ajouter à la fin\*\*/;
const FIELD_POST_PROCESS =
  /[“"]Post-process[”"]|\*\*Post-process\*\*(?! with)|„Nachbearbeiten“|«Posprocesar»|«\s?Post-traiter\s?»/;
const FIELD_PIECES =
  /Send Pieces|Bausteine mitsenden|Enviar piezas|Envoyer les morceaux/;
const TICKED = /\bticked\b|angehakt/;
const EN_TICKED = /\bticked\b/;
const DE_TICKED = /angehakt/;
const NAMES = new Map<RegExp, string>([
  [FIELD_APPEND, "the field Append"],
  [FIELD_POST_PROCESS, "the box Post-process"],
  [FIELD_PIECES, "the box Send Pieces"],
  [EN_TICKED, "ticked"],
  [DE_TICKED, "angehakt"],
]);

/** A box ticked that isn't DanyWhere's end: each with its reason. */
const TICKED_ELSEWHERE: Array<[string, RegExp]> = [
  // macOS's own menu item in Terminal and iTerm2.
  [
    "troubleshooting/secure-input.mdx",
    /Secure Keyboard Entry|Sichere Tastatureingabe/,
  ],
  // History's menu of prompts marks the active ones.
  ["how-it-works/history.mdx", /\*\*Post-process with\*\*/],
];

const problems: string[] = [];

// The app's texts.
const LOCALE_RULES: Record<string, RegExp[]> = {
  en: [EN_TICKED, FIELD_APPEND, FIELD_POST_PROCESS, FIELD_PIECES],
  de: [DE_TICKED, FIELD_APPEND, FIELD_POST_PROCESS, FIELD_PIECES],
};
type Tree = { [key: string]: Tree | string };
const leaves = (tree: Tree, path: string[] = []): Array<[string, string]> =>
  Object.entries(tree).flatMap(([key, value]) =>
    typeof value === "string"
      ? [[[...path, key].join("."), value] as [string, string]]
      : leaves(value, [...path, key]),
  );
for (const [locale, rules] of Object.entries(LOCALE_RULES)) {
  const file = join(root, "src/i18n/locales", locale, "translation.json");
  const tree = JSON.parse(readFileSync(file, "utf8")) as Tree;
  for (const [key, text] of leaves(tree)) {
    for (const rule of rules) {
      if (rule.test(text))
        problems.push(`${locale} ${key}: ${NAMES.get(rule)}`);
    }
  }
}

// The manual, its diagrams' sources and its style guide.
const manual = join(root, "docs/manual");
const filesIn = (dir: string, ending: RegExp): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return filesIn(path, ending);
    return ending.test(name) ? [path] : [];
  });
const manualFiles = [
  ...filesIn(join(manual, "src/content/docs"), /\.mdx?$/),
  ...filesIn(join(manual, "diagrams"), /\.(puml|iuml)$/),
  join(manual, "STYLE.md"),
];
for (const file of manualFiles) {
  const name = relative(manual, file);
  readFileSync(file, "utf8")
    .split("\n")
    .forEach((line, index) => {
      const at = `${name}:${index + 1}`;
      for (const rule of [FIELD_APPEND, FIELD_POST_PROCESS, FIELD_PIECES]) {
        if (rule.test(line)) problems.push(`${at}: ${NAMES.get(rule)}`);
      }
      if (
        TICKED.test(line) &&
        !TICKED_ELSEWHERE.some(
          ([ending, what]) => file.endsWith(ending) && what.test(line),
        )
      ) {
        problems.push(`${at}: ticked`);
      }
    });
}

assert.deepEqual(
  problems,
  [],
  `${problems.length} places still speak of a ticked box or an end's field`,
);
console.log(
  `workflow-words: all checks passed (${manualFiles.length} manual files, ${Object.keys(LOCALE_RULES).length} locales)`,
);
