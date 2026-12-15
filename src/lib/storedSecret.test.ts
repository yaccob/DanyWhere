// DanyWhere: `bun src/lib/storedSecret.test.ts`
import assert from "node:assert/strict";
import { STORED_SECRET, enteredKey, isStoredMark } from "./storedSecret";

let failed = 0;
const test = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error).split("\n").join("\n  ")}`);
  }
};

const MARK = `${STORED_SECRET}0123456789abcdef`;

test("a mark is known by its start", () => {
  assert.equal(isStoredMark(MARK), true);
  assert.equal(isStoredMark("sk-ant-0001"), false);
  assert.equal(isStoredMark(""), false);
});

test("the mark left alone is the stored key", () => {
  assert.equal(enteredKey(MARK, MARK), MARK);
  assert.equal(enteredKey(MARK, ` ${MARK} `), MARK);
});

test("a key typed after the mark is that key", () => {
  assert.equal(enteredKey(MARK, `${MARK}sk-new`), "sk-new");
  assert.equal(enteredKey(MARK, `${MARK} sk-new `), "sk-new");
});

test("an emptied field is no key, a new one is that key", () => {
  assert.equal(enteredKey(MARK, ""), "");
  assert.equal(enteredKey(MARK, " sk-new "), "sk-new");
  assert.equal(enteredKey("", " sk-new "), "sk-new");
});

if (failed > 0) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("ok");
