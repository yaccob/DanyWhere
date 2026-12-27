// Standalone assert check. Run with:
//   bun src/i18n/postProcessingWords.test.ts
//
// Vietnamese and Indonesian have more than one word for post-processing. The
// app uses one of them, the name of its page in the sidebar, so that nobody
// takes a sentence for another thing than the page it speaks of. Every text
// whose English one speaks of post-processing has that word, and no text has
// another.
import assert from "node:assert";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

type Tree = { [key: string]: unknown };

const leaves = (node: Tree, prefix = ""): [string, string][] =>
  Object.entries(node).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return value && typeof value === "object"
      ? leaves(value as Tree, path)
      : [[path, String(value)] as [string, string]];
  });

const textsOf = (language: string): Map<string, string> =>
  new Map(
    leaves(
      JSON.parse(
        readFileSync(
          fileURLToPath(
            new URL(`locales/${language}/translation.json`, import.meta.url),
          ),
          "utf8",
        ),
      ),
    ),
  );

/** The word, in the forms the sentences take, and those it stands for. */
const WORDS: Record<string, { word: RegExp; others: RegExp }> = {
  vi: { word: /xử lý sau/i, others: /hậu xử lý|hậu kỳ/i },
  // "memascaproses" is the verb.
  id: { word: /[pm]ascaproses/i, others: /pascapemrosesan|proses lanjut/i },
};

const english = textsOf("en");
const wrong: string[] = [];
for (const [language, { word, others }] of Object.entries(WORDS)) {
  const texts = textsOf(language);
  assert.match(texts.get("sidebar.postProcessing") ?? "", word, language);
  for (const [key, text] of texts) {
    const meant = /post-?process/i.test(english.get(key) ?? "");
    if (others.test(text) || (meant && !word.test(text)))
      wrong.push(`${language}: ${key}`);
  }
}
assert.deepEqual(wrong, [], `${wrong.length} texts with another word`);

console.log("postProcessingWords: ok");
