// scripts/eslint/element-comparisons.test.ts — the lint rule
// `danywhere/element-comparisons` (scripts/eslint/element-comparisons.js),
// run through the repository's own eslint.config.js: comparisons of elements
// planted into a component test are found with their line and the helper to
// use, the comparisons whose failure prints little are not, and the
// component tests as they are pass.
//
// Run with: bun scripts/eslint/element-comparisons.test.ts

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { ESLint } from "eslint";

const ROOT = resolve(import.meta.dir, "../..");
const RULE = "danywhere/element-comparisons";
/** A component test the planted lines are linted as, so that they get the
 * project's types: its own text stays as it is, the lines go at its end. */
const HOST = "src/test/environment.test.tsx";

const eslint = new ESLint({ cwd: ROOT });
const host = readFileSync(resolve(ROOT, HOST), "utf8");
const hostLines = host.split("\n").length;

// typescript-eslint gives the rule the project's types only on the first
// parse of a path in a process when it runs in single-run mode, which it
// infers from `CI=true` (GitHub, and wherever CI is set) or from the eslint
// binary: a second parse of the same path counts as an `eslint --fix` pass
// and gets a program of that file alone, in which every import is `any`.
// So every path is linted once here, the planted lines all in one text, and
// the last check shows that the rule says so where the types are missing.

type Found = { line: number; message: string };

/** The rule's findings for `text` linted as the file `path`. */
async function lintAs(path: string, text: string): Promise<Found[]> {
  const [result] = await eslint.lintText(text, {
    filePath: resolve(ROOT, path),
  });
  const fatal = result.messages.filter((m) => m.fatal);
  assert.deepEqual(fatal, [], "the planted text parses");
  return result.messages
    .filter((m) => m.ruleId === RULE)
    .map((m) => ({ line: m.line, message: m.message }));
}

let failures = 0;
async function check(name: string, run: () => Promise<void>) {
  try {
    await run();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.log(`FAIL ${name}\n${(error as Error).message}`);
  }
}

const SETUP = [
  `import { within } from "@testing-library/react";`,
  `test("planted", () => {`,
  `  const button = screen.getByRole("button");`,
  `  const maybe = screen.queryByRole("button");`,
  `  const rows = screen.queryAllByRole("row");`,
];

const FOCUS = ["  expect(document.activeElement).toBe(button);"];

const HARMFUL = [
  "  expect(maybe).toBe(button);",
  "  expect(button).toEqual(maybe);",
  "  expect(button).toStrictEqual(maybe);",
  "  expect(maybe).toBeNull();",
  "  expect(maybe ?? undefined).toBeUndefined();",
  "  expect(maybe).not.toBe(document.body);",
  "  expect(rows).toEqual([]);",
  "  expect(button.parentElement).toBe(button.closest('div'));",
  "  expect(within(button).getByRole('img')).toBe(button);",
];

const HARMLESS = [
  "  expect(maybe).not.toBeNull();",
  "  expect(button).toBeTruthy();",
  "  expect(button).toBeDefined();",
  "  expect(rows).toHaveLength(2);",
  "  expect(document.activeElement === button).toBe(true);",
  "  expect(button.textContent).toBe('Save');",
  "  expect(rows.length).toBe(0);",
  "  expect(button.getAttribute('aria-pressed')).toBeNull();",
];

/** The host file with every planted line after its own text, linted once:
 * the finding of each planted line (or none), and those on the host's own
 * lines. */
const planted = [...SETUP, ...FOCUS, ...HARMFUL, ...HARMLESS, "});"];
const all = await lintAs(HOST, `${host}\n${planted.join("\n")}\n`);
const hostFindings = all.filter((f) => f.line <= hostLines);
function verdicts(lines: string[]): (string | undefined)[] {
  const first = hostLines + planted.indexOf(lines[0]) + 1;
  return lines.map((_, i) => all.find((f) => f.line === first + i)?.message);
}

await check(
  "the planted focus comparison is found, with its line and helper",
  async () => {
    const [message] = verdicts(FOCUS);
    assert.ok(message, "a finding on the planted line");
    assert.match(message, /expectSame\(actual, expected\)/);
    assert.match(message, /src\/test\/same\.ts/);
  },
);

await check("every kind that prints the window is found", async () => {
  const got = verdicts(HARMFUL);
  HARMFUL.forEach((line, i) => assert.ok(got[i], `found: ${line.trim()}`));
  assert.match(got[3]!, /expectSame\(actual, null\)/);
  assert.match(got[4]!, /expectSame\(actual, undefined\)/);
  assert.match(got[5]!, /expectNotSame\(actual, other\)/);
  assert.match(got[6]!, /expectSameList\(actual, expected\)/);
});

await check("what prints little is left alone", async () => {
  const got = verdicts(HARMLESS);
  HARMLESS.forEach((line, i) =>
    assert.equal(got[i], undefined, `not found: ${line.trim()}`),
  );
});

await check("the component tests as they are pass", async () => {
  assert.deepEqual(hostFindings, [], `${HOST} as it is`);
  // Every other one, each parsed once in this process (HOST was above).
  const results = await eslint.lintFiles(["src/**/*.test.tsx"]);
  const found = results
    .filter((r) => r.filePath !== resolve(ROOT, HOST))
    .flatMap((r) =>
      r.messages
        .filter((m) => m.ruleId === RULE || m.fatal)
        .map(
          (m) => `${r.filePath.slice(ROOT.length + 1)}:${m.line} ${m.message}`,
        ),
    );
  assert.ok(results.length > 50, `linted ${results.length} files`);
  assert.deepEqual(found.slice(0, 20), [], `${found.length} findings`);
});

await check(
  "a file parsed without the project's types is an error, not a pass",
  async () => {
    // Single-run mode, as with CI=true: the second parse of a path in this
    // process gets a program of that file alone.
    const before = process.env.TSESTREE_SINGLE_RUN;
    process.env.TSESTREE_SINGLE_RUN = "true";
    try {
      const path = "src/test/same.test.tsx";
      const text = `${readFileSync(resolve(ROOT, path), "utf8")}\n${[...SETUP, ...FOCUS, ...HARMFUL, "});"].join("\n")}\n`;
      await lintAs(path, text);
      const second = await lintAs(path, text);
      // One error for the file, and no planted comparison taken for none.
      assert.equal(second.length, 1, `${second.length} findings`);
      assert.match(second[0].message, /got no project types/);
    } finally {
      if (before === undefined) delete process.env.TSESTREE_SINGLE_RUN;
      else process.env.TSESTREE_SINGLE_RUN = before;
    }
  },
);

if (failures > 0) {
  console.log(`\n${failures} failed`);
  process.exit(1);
}
console.log("\nall passed");
