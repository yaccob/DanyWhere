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

type Found = { line: number; message: string };

/** The rule's findings for `lines`, put after the host file's own text;
 * the line is counted from the first planted line, 1. */
async function findings(lines: string[]): Promise<Found[]> {
  const text = `${host}\n${lines.join("\n")}\n`;
  const [result] = await eslint.lintText(text, {
    filePath: resolve(ROOT, HOST),
  });
  const fatal = result.messages.filter((m) => m.fatal);
  assert.deepEqual(fatal, [], "the planted text parses");
  return result.messages
    .filter((m) => m.ruleId === RULE)
    .map((m) => ({ line: m.line - hostLines, message: m.message }));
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

/** The finding for each planted line after SETUP, or none. */
async function verdicts(lines: string[]): Promise<(string | undefined)[]> {
  const found = await findings([...SETUP, ...lines, "});"]);
  return lines.map(
    (_, i) => found.find((f) => f.line === SETUP.length + i + 1)?.message,
  );
}

await check(
  "the planted focus comparison is found, with its line and helper",
  async () => {
    const [message] = await verdicts([
      "  expect(document.activeElement).toBe(button);",
    ]);
    assert.ok(message, "a finding on the planted line");
    assert.match(message, /expectSame\(actual, expected\)/);
    assert.match(message, /src\/test\/same\.ts/);
  },
);

await check("every kind that prints the window is found", async () => {
  const lines = [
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
  const got = await verdicts(lines);
  lines.forEach((line, i) => assert.ok(got[i], `found: ${line.trim()}`));
  assert.match(got[3]!, /expectSame\(actual, null\)/);
  assert.match(got[4]!, /expectSame\(actual, undefined\)/);
  assert.match(got[5]!, /expectNotSame\(actual, other\)/);
  assert.match(got[6]!, /expectSameList\(actual, expected\)/);
});

await check("what prints little is left alone", async () => {
  const lines = [
    "  expect(maybe).not.toBeNull();",
    "  expect(button).toBeTruthy();",
    "  expect(button).toBeDefined();",
    "  expect(rows).toHaveLength(2);",
    "  expect(document.activeElement === button).toBe(true);",
    "  expect(button.textContent).toBe('Save');",
    "  expect(rows.length).toBe(0);",
    "  expect(button.getAttribute('aria-pressed')).toBeNull();",
  ];
  const got = await verdicts(lines);
  lines.forEach((line, i) =>
    assert.equal(got[i], undefined, `not found: ${line.trim()}`),
  );
});

await check("the component tests as they are pass", async () => {
  const results = await eslint.lintFiles(["src/**/*.test.tsx"]);
  const found = results.flatMap((r) =>
    r.messages
      .filter((m) => m.ruleId === RULE || m.fatal)
      .map(
        (m) => `${r.filePath.slice(ROOT.length + 1)}:${m.line} ${m.message}`,
      ),
  );
  assert.ok(results.length > 50, `linted ${results.length} files`);
  assert.deepEqual(found.slice(0, 20), [], `${found.length} findings`);
});

if (failures > 0) {
  console.log(`\n${failures} failed`);
  process.exit(1);
}
console.log("\nall passed");
