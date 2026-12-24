// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/check-agents-md.test.ts
//
// The rules of scripts/check-agents-md.ts on made-up documents, so each one
// is seen to fail without a real document breaking it; at the end the real
// ones.
import assert from "node:assert/strict";
import { resolve } from "path";
import {
  findProblems,
  MAX_AREA_BYTES,
  MAX_CORE_BYTES,
  readDocs,
} from "./check-agents-md";

const KEYS = "docs/architecture/keys.md";
const HISTORY = "docs/architecture/history.md";

const CORE = [
  "# AGENTS.md",
  "",
  "## Where to Read First",
  "",
  `- \`${KEYS}\` - before you touch a key`,
  `- \`${HISTORY}\` - History`,
  "",
  "## Code Style",
  "",
  "- Path aliases: `@/` → `./src/`",
  "",
].join("\n");

/** The problems of a core text, with the area files and tracked paths. */
const problems = (
  core: string = CORE,
  areas: Record<string, number> = { [KEYS]: 100, [HISTORY]: 100 },
  paths: string[] = [],
): string[] =>
  findProblems({
    core,
    areas: new Map(Object.entries(areas)),
    paths: ["AGENTS.md", "CLAUDE.md", ...Object.keys(areas), ...paths],
  });

/** Exactly one problem, which names every one of these. */
const only = (found: string[], ...named: string[]) => {
  assert.equal(found.length, 1, JSON.stringify(found));
  for (const name of named) {
    assert.ok(found[0].includes(name), `"${found[0]}" doesn't name ${name}`);
  }
};

// documents that keep every rule
assert.deepEqual(problems(), []);

// the core up to its limit, counted in bytes and not in characters
{
  const room = MAX_CORE_BYTES - Buffer.byteLength(CORE);
  assert.deepEqual(problems(CORE + "x".repeat(room)), []);
  only(problems(CORE + "x".repeat(room + 1)), "AGENTS.md", "40001");
  only(problems(CORE + "x".repeat(room - 1) + "→"), "AGENTS.md", "40002");
}

// an area's file up to its limit
{
  assert.deepEqual(
    problems(CORE, { [KEYS]: MAX_AREA_BYTES, [HISTORY]: 1 }),
    [],
  );
  only(problems(CORE, { [KEYS]: MAX_AREA_BYTES + 1, [HISTORY]: 1 }), KEYS);
}

// a line for a file that isn't there
only(problems(CORE, { [KEYS]: 100 }), HISTORY, "isn't there");

// a file without a line, also in a folder below
{
  const areas = { [KEYS]: 100, [HISTORY]: 100 };
  const lost = "docs/architecture/lost.md";
  only(problems(CORE, { ...areas, [lost]: 1 }), lost, "Where to Read First");
  const deep = "docs/architecture/deep/lost.md";
  only(problems(CORE, { ...areas, [deep]: 1 }), deep);
  // Named elsewhere in the core, or in another line's words, is no line.
  only(
    problems(`${CORE}\nSee \`${lost}\`.\n\n- \`${lost}\` - x\n`, {
      ...areas,
      [lost]: 1,
    }),
    lost,
  );
  only(
    problems(CORE.replace("a key", `a key, not \`${lost}\``), {
      ...areas,
      [lost]: 1,
    }),
    lost,
  );
}

// no signpost at all
only(
  problems(CORE.replace("Where to Read First", "Files"), {}),
  "Where to Read First",
);

// files assistants load by themselves from the folder they work in
for (const path of [
  "docs/architecture/AGENTS.md",
  "src-tauri/CLAUDE.md",
  "src/CLAUDE.local.md",
  "src/gemini.md",
  ".claude/AGENTS.md",
  "src-tauri/crates/danywhere-core/AGENTS.override.md",
]) {
  const areas = { [KEYS]: 100, [HISTORY]: 100 };
  only(problems(CORE, areas, [path]), path, "subfolder");
}
assert.deepEqual(
  problems(CORE, { [KEYS]: 1, [HISTORY]: 1 }, ["docs/MY_AGENTS.md"]),
  [],
);

// references that pull a file's content in
{
  only(problems(CORE + `\nRead @${KEYS} first.\n`), `@${KEYS}`, ":12");
  only(problems(CORE + "\n@README.md\n"), "@README.md");
  only(problems(CORE + "\n(see @README.md)\n"), "@README.md");
  // This form counts inside code too: not every assistant leaves it alone.
  only(problems(CORE + "\n`@[keys](keys.md)`\n"), "@[keys](keys.md)");
  // Code spans, fenced blocks and addresses are no references.
  assert.deepEqual(
    problems(
      CORE +
        "\nTested with `@testing-library/react`, by someone@example.com.\n" +
        "\n```ts\nimport x from \n@decorated\n```\n",
    ),
    [],
  );
}

// the repository's own documents
assert.deepEqual(findProblems(readDocs(resolve(import.meta.dir, ".."))), []);

console.log("check-agents-md: all checks passed");
