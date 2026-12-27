// DanyWhere: elkjs with its slowest parts written anew, for the picture on
// the page "Workflow". With 25 start keys beside the factory's ELK took ten
// seconds, two thirds of them in two loops: its network simplex, which works
// out the whole tree's values again after each exchange, through Java's
// iterators and casts as GWT translated them, and the sorting of a column by
// the model's order, which keeps what it knows in hash maps.
//
// `faster-elk-parts.js` holds them written anew. They compute the same, to the
// last bit, so no picture changes (`faster-elk.test.ts` lays every picture
// out both ways). They are put into elkjs's own file as it is loaded: by
// `vite.config.ts` for the app, by `fasterElkInBun` for scripts and tests.
// Nothing in `node_modules` changes, and without this step (Vite's dev
// server bundles its dependencies by itself) the pictures are the same,
// later.
//
// Any other elkjs stops the build here: a function by the same name may be
// another one there, since the numbers behind the names are the translation's.
// For a new version compare the parts replaced with the ones they were written
// from, let `faster-elk.test.ts` lay out every picture, then set `WRITTEN_FOR`.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import type { Plugin } from "vite";

/** elkjs's file that lays out, whose functions keep their names. */
const WORKER = /[\\/]elkjs[\\/]lib[\\/]elk-worker\.js$/;

/** The file the parts were written for (elkjs 0.12.2), by its SHA-256. */
const WRITTEN_FOR =
  "73717d37780766964182b5366b7fa71bc6087abbe72e811cd1b0d0c959bfbeb3";

const PARTS = new URL("./faster-elk-parts.js", import.meta.url);

/** The functions of elkjs that `faster-elk-parts.js` replaces; the others it
 * holds are new. */
const REPLACED = [
  "castTo",
  "$getEntry_0",
  "$execute_0",
  "$updateBiggerAndSmallerAssociations",
];

/** Where the new functions go: before elkjs starts. */
const START = "// --------------    RUN GWT INITIALIZATION CODE";

/** What a comparison knows already, asked for at its beginning. The last of
 * its four questions was never reached. */
const KNOWN = {
  from: "  if ($containsKey_3(this$static.biggerThan, n1)) {\n",
  to: "  if (this$static.orderingStrategy == ",
  now: `  if (dwKnown(this$static, "dwBigger", n1).has(n2)) return 1;
  if (dwKnown(this$static, "dwBigger", n2).has(n1)) return -1;
  if (dwKnown(this$static, "dwSmaller", n1).has(n2)) return -1;
`,
};
const FORGET = `  comparator.biggerThan = new HashMap;
  comparator.smallerThan = new HashMap;
`;

/** Where `text` stands in `source`; it has to stand there once. */
function once(source: string, text: string): number {
  const at = source.indexOf(text);
  if (at < 0 || source.indexOf(text, at + 1) >= 0)
    throw new Error(
      `elkjs reads otherwise than scripts/faster-elk.ts expects: ` +
        `${JSON.stringify(text.trim())} stands there ${at < 0 ? "no" : "more than one"} time`,
    );
  return at;
}

/** Where the function `name` begins and ends in `source`. */
function functionAt(source: string, name: string): [number, number] {
  const begin = once(source, `\nfunction ${name}(`) + 1;
  return [begin, source.indexOf("\n}\n", begin) + 3];
}

const replaced = (source: string, [from, to]: [number, number], by: string) =>
  source.slice(0, from) + by + source.slice(to);

/** `source`, the text of elkjs's `lib/elk-worker.js`, with the faster
 * parts. */
export function fasterElk(source: string): string {
  const sum = createHash("sha256").update(source).digest("hex");
  if (sum !== WRITTEN_FOR)
    throw new Error(
      `elkjs reads otherwise than scripts/faster-elk.ts expects: ${sum}`,
    );
  let elk = source;
  for (const name of REPLACED) elk = replaced(elk, functionAt(elk, name), "");
  const [begin, end] = functionAt(elk, "$compare_17");
  let compare = elk.slice(begin, end);
  compare = replaced(
    compare,
    [once(compare, KNOWN.from), once(compare, KNOWN.to)],
    KNOWN.now,
  );
  elk = replaced(elk, [begin, end], compare);
  const forget = once(elk, FORGET);
  elk = replaced(
    elk,
    [forget, forget + FORGET.length],
    "  dwForget(comparator);\n",
  );
  const start = once(elk, START);
  return replaced(elk, [start, start], `${readFileSync(PARTS, "utf8")}\n`);
}

/** Vite's step that builds the faster parts into the app. */
export const fasterElkPlugin = (): Plugin => ({
  name: "faster-elk",
  enforce: "pre",
  transform(code, id) {
    // Rollup asks for the same file with a query too, for what it adds.
    if (!WORKER.test(id)) return null;
    return { code: fasterElk(code), map: null };
  },
});

/** The same for this process of bun: elkjs loaded from here on has the
 * faster parts. A file a plugin gives is a module of ES, so what elkjs sets as
 * `module.exports` is exported. */
export const fasterElkInBun = (): void => {
  Bun.plugin({
    name: "faster-elk",
    setup(build) {
      build.onLoad({ filter: WORKER }, ({ path }) => ({
        contents: `const module = { exports: {} }, exports = module.exports;
${fasterElk(readFileSync(path, "utf8"))}
export const Worker = module.exports.Worker;
`,
        loader: "js",
      }));
    },
  });
};
