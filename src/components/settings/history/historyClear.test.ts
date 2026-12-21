// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/historyClear.test.ts
// DanyWhere: the values behind "Clear …" and the line how long entries stay.
import assert from "node:assert/strict";
import {
  AGES,
  beforeFor,
  goingOf,
  isShorter,
  KEEP_OPTIONS,
  keepKey,
  requestFor,
  type Choices,
} from "./historyClear";

const NOW = 1_800_000_000;
const choices = (rest: Partial<Choices> = {}): Choices => ({
  extent: "all",
  age: "days90",
  shownIds: [],
  includeSaved: false,
  recordingsOnly: false,
  ...rest,
});

// The request a question makes: all entries.
assert.deepEqual(requestFor(choices(), NOW, 77), {
  scope: { kind: "all" },
  include_saved: false,
  recordings_only: false,
  counted_up_to: 77,
});

// Older than: the cut lies that many days before now.
{
  const request = requestFor(
    choices({ extent: "older", age: "day1" }),
    NOW,
    null,
  );
  assert.deepEqual(request.scope, {
    kind: "older_than",
    before: NOW - 86_400,
  });
  assert.equal(beforeFor("year1", NOW), NOW - 365 * 86_400);
  assert.equal(AGES[0], "day1");
  assert.equal(AGES[AGES.length - 1], "year1");
}

// The ones shown: exactly their ids.
{
  const request = requestFor(
    choices({ extent: "shown", shownIds: [9, 4, 2] }),
    NOW,
    9,
  );
  assert.deepEqual(request.scope, { kind: "entries", ids: [9, 4, 2] });
}

// The boxes go along.
{
  const request = requestFor(
    choices({ includeSaved: true, recordingsOnly: true }),
    NOW,
    null,
  );
  assert.equal(request.include_saved, true);
  assert.equal(request.recordings_only, true);
}

// How many go: the entries with ★ stay unless asked for, never below zero.
{
  const count = { entries: 10, saved: 3, newest: 10, set_aside: 0 };
  assert.equal(goingOf(count, false), 7);
  assert.equal(goingOf(count, true), 10);
  assert.equal(
    goingOf({ entries: 2, saved: 5, newest: 2, set_aside: 0 }, false),
    0,
  );
}

// The limits run from the longest to the shortest.
assert.equal(isShorter("days_30", "days_90"), true);
assert.equal(isShorter("days_90", "days_30"), false);
assert.equal(isShorter("days_90", "days_90"), false);
assert.equal(isShorter("year_1", "forever"), true);
assert.equal(isShorter("forever", "days_7"), false);

// Each limit has a key for its words.
assert.deepEqual(KEEP_OPTIONS.map(keepKey), [
  "forever",
  "year1",
  "days90",
  "days30",
  "days7",
]);

console.log("historyClear: ok");
