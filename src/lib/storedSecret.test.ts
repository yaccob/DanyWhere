// DanyWhere: `bun src/lib/storedSecret.test.ts`
import { expect, test } from "bun:test";
import { STORED_SECRET, enteredKey, isStoredMark } from "./storedSecret";

const MARK = `${STORED_SECRET}0123456789abcdef`;

test("a mark is known by its start", () => {
  expect(isStoredMark(MARK)).toBe(true);
  expect(isStoredMark("sk-ant-0001")).toBe(false);
  expect(isStoredMark("")).toBe(false);
});

test("the mark left alone is the stored key", () => {
  expect(enteredKey(MARK, MARK)).toBe(MARK);
  expect(enteredKey(MARK, ` ${MARK} `)).toBe(MARK);
});

test("a key typed after the mark is that key", () => {
  expect(enteredKey(MARK, `${MARK}sk-new`)).toBe("sk-new");
  expect(enteredKey(MARK, `${MARK} sk-new `)).toBe("sk-new");
});

test("an emptied field is no key, a new one is that key", () => {
  expect(enteredKey(MARK, "")).toBe("");
  expect(enteredKey(MARK, " sk-new ")).toBe("sk-new");
  expect(enteredKey("", " sk-new ")).toBe("sk-new");
});
