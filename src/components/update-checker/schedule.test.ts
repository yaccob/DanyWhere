// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/update-checker/schedule.test.ts
// DanyWhere: a running DanyWhere looks for updates again a day after its
// last answer, and an hour after a failed look (sidecar qa
// 2026-12-05_0450_updatesuche-regelmaessig.md, review finding 18).
import assert from "node:assert";
import { CHECK_EVERY_MS, RETRY_AFTER_FAILURE_MS, isCheckDue } from "./schedule";

const HOUR = 60 * 60 * 1000;
const T0 = Date.UTC(2026, 11, 5, 4, 0);

const cases: [string, () => void][] = [
  [
    "never looked: due",
    () =>
      assert.equal(
        isCheckDue(T0, { lastSuccessAt: null, lastFailureAt: null }),
        true,
      ),
  ],
  [
    "an answer an hour ago: not due",
    () =>
      assert.equal(
        isCheckDue(T0 + HOUR, { lastSuccessAt: T0, lastFailureAt: null }),
        false,
      ),
  ],
  [
    "an answer just under a day ago: not due",
    () =>
      assert.equal(
        isCheckDue(T0 + CHECK_EVERY_MS - 1, {
          lastSuccessAt: T0,
          lastFailureAt: null,
        }),
        false,
      ),
  ],
  [
    "an answer a day ago: due",
    () =>
      assert.equal(
        isCheckDue(T0 + CHECK_EVERY_MS, {
          lastSuccessAt: T0,
          lastFailureAt: null,
        }),
        true,
      ),
  ],
  [
    "the Mac slept three days after an answer: due on waking",
    () =>
      assert.equal(
        isCheckDue(T0 + 72 * HOUR, { lastSuccessAt: T0, lastFailureAt: null }),
        true,
      ),
  ],
  [
    "a failure ten minutes ago, never an answer: not due yet",
    () =>
      assert.equal(
        isCheckDue(T0 + HOUR / 6, { lastSuccessAt: null, lastFailureAt: T0 }),
        false,
      ),
  ],
  [
    "a failure an hour ago: due again",
    () =>
      assert.equal(
        isCheckDue(T0 + RETRY_AFTER_FAILURE_MS, {
          lastSuccessAt: null,
          lastFailureAt: T0,
        }),
        true,
      ),
  ],
  [
    "a failure after a day-old answer waits its hour",
    () =>
      assert.equal(
        isCheckDue(T0 + CHECK_EVERY_MS + HOUR / 2, {
          lastSuccessAt: T0,
          lastFailureAt: T0 + CHECK_EVERY_MS,
        }),
        false,
      ),
  ],
  [
    "an old failure before a fresh answer: the answer counts",
    () =>
      assert.equal(
        isCheckDue(T0 + 3 * HOUR, {
          lastSuccessAt: T0 + 2 * HOUR,
          lastFailureAt: T0,
        }),
        false,
      ),
  ],
  [
    "the clock was set back before the last answer: due",
    () =>
      assert.equal(
        isCheckDue(T0 - HOUR, { lastSuccessAt: T0, lastFailureAt: null }),
        true,
      ),
  ],
  [
    "only at the start: no look once one got its answer, however long ago",
    () =>
      assert.equal(
        isCheckDue(
          T0 + 30 * CHECK_EVERY_MS,
          { lastSuccessAt: T0, lastFailureAt: null },
          "start",
        ),
        false,
      ),
  ],
  [
    "only at the start: the first look, and a failed one after an hour",
    () => {
      assert.equal(
        isCheckDue(T0, { lastSuccessAt: null, lastFailureAt: null }, "start"),
        true,
      );
      assert.equal(
        isCheckDue(
          T0 + RETRY_AFTER_FAILURE_MS,
          { lastSuccessAt: null, lastFailureAt: T0 },
          "start",
        ),
        true,
      );
    },
  ],
  [
    "never: never due by itself",
    () =>
      assert.equal(
        isCheckDue(T0, { lastSuccessAt: null, lastFailureAt: null }, "never"),
        false,
      ),
  ],
];

let failed = 0;
for (const [name, run] of cases) {
  try {
    run();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}: ${(error as Error).message}`);
  }
}
console.log(`schedule: ${cases.length - failed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
