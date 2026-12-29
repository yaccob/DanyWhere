// DanyWhere: how many names a list on the page "Workflow" says, one rule for
// all of them (`listNamed.ts`).
import { expect, test } from "bun:test";
import type { T } from "@/lib/workflowDiagram/fromView";
import { listNamed } from "./listNamed";

const t = ((key: string, values: { n: number }) =>
  `${values.n} ${key.split(".").pop()}`) as unknown as T;
const list = (n: number) =>
  listNamed(
    Array.from({ length: n }, (_, at) => `a${at}`),
    t,
    "en",
  );

test("up to five are named, of more four with how many are left, never one alone", () => {
  expect(list(1)).toBe("a0");
  expect(list(5)).toBe("a0, a1, a2, a3, and a4");
  expect(list(6)).toBe("a0, a1, a2, a3, and 2 sharedMore");
  expect(list(12)).toBe("a0, a1, a2, a3, and 8 sharedMore");
});
