// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/manual-dashes.test.ts
//
// A switch of the command line stands in the manual as code: in prose, bold
// included, building the manual turns the two hyphens of "--toggle-…" into a
// dash, and what a person copies from there starts nothing.
import assert from "node:assert/strict";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const DOCS = join(import.meta.dir, "..", "docs/manual/src/content/docs");

/** What isn't prose: the head, code, comments and where a link leads. */
const NOT_PROSE = [
  /^---\n[\s\S]*?\n---\n/,
  /^[ \t]*(```+|~~~+)[\s\S]*?^[ \t]*\1/gm,
  /\{\/\*[\s\S]*?\*\/\}|<!--[\s\S]*?-->/g,
  /(?<!`)(`+)(?!`)[\s\S]*?(?<!`)\1(?!`)/g,
  /\]\([^)\n]*\)/g,
  /https?:\/\/[^\s)>"]+/g,
  /^[ \t]*[-|: ]+$/gm,
];

/** The lines of `text` whose prose has two hyphens in a row. */
export const dashesInProse = (text: string): number[] => {
  const blank = (found: string) => found.replace(/[^\n]/g, " ");
  const prose = NOT_PROSE.reduce((left, not) => left.replace(not, blank), text);
  return prose
    .split("\n")
    .flatMap((line, index) => (line.includes("--") ? [index + 1] : []));
};

const HEAD = "---\ntitle: a -- b\n---\n";
assert.deepEqual(dashesInProse(`${HEAD}choose **--toggle** here`), [4]);
assert.deepEqual(dashesInProse("one -- two\n\nthree --four"), [1, 3]);
assert.deepEqual(dashesInProse(`${HEAD}choose \`--toggle\` here`), []);
assert.deepEqual(dashesInProse("```bash\ndanywhere --toggle\n```\n--x"), [4]);
assert.deepEqual(dashesInProse("[a](b/#c--d) https://e.f/g--h"), []);
assert.deepEqual(dashesInProse("| a | b |\n| --- | :-- |\n| 1 | 2 |"), []);

const files = [...new Glob("**/*.{md,mdx}").scanSync(DOCS)].sort();
assert.ok(files.length > 40, `only ${files.length} pages found in ${DOCS}`);
const found = files.flatMap((file) =>
  dashesInProse(readFileSync(join(DOCS, file), "utf8")).map(
    (line) => `${file}:${line}`,
  ),
);
assert.deepEqual(found, [], "two hyphens outside code: write them as `code`");

console.log(`manual-dashes: ${files.length} pages, none with "--" in prose`);
