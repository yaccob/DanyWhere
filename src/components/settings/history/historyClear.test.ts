// DanyWhere: the values behind "Clear …" and the line how long entries stay.
import { describe, expect, test } from "bun:test";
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

describe("the request a question makes", () => {
  test("all entries", () => {
    expect(requestFor(choices(), NOW, 77)).toEqual({
      scope: { kind: "all" },
      include_saved: false,
      recordings_only: false,
      counted_up_to: 77,
    });
  });

  test("older than: the cut lies that many days before now", () => {
    const request = requestFor(
      choices({ extent: "older", age: "day1" }),
      NOW,
      null,
    );
    expect(request.scope).toEqual({ kind: "older_than", before: NOW - 86_400 });
    expect(beforeFor("year1", NOW)).toBe(NOW - 365 * 86_400);
    expect(AGES[0]).toBe("day1");
    expect(AGES[AGES.length - 1]).toBe("year1");
  });

  test("the ones shown: exactly their ids", () => {
    const ids = [9, 4, 2];
    const request = requestFor(
      choices({ extent: "shown", shownIds: ids }),
      NOW,
      9,
    );
    expect(request.scope).toEqual({ kind: "entries", ids: [9, 4, 2] });
  });

  test("the boxes go along", () => {
    const request = requestFor(
      choices({ includeSaved: true, recordingsOnly: true }),
      NOW,
      null,
    );
    expect(request.include_saved).toBe(true);
    expect(request.recordings_only).toBe(true);
  });
});

describe("how many go", () => {
  test("the entries with ★ stay unless asked for", () => {
    const count = { entries: 10, saved: 3, newest: 10, set_aside: 0 };
    expect(goingOf(count, false)).toBe(7);
    expect(goingOf(count, true)).toBe(10);
  });
  test("never below zero", () => {
    expect(
      goingOf({ entries: 2, saved: 5, newest: 2, set_aside: 0 }, false),
    ).toBe(0);
  });
});

describe("the limits", () => {
  test("run from the longest to the shortest", () => {
    expect(isShorter("days_30", "days_90")).toBe(true);
    expect(isShorter("days_90", "days_30")).toBe(false);
    expect(isShorter("days_90", "days_90")).toBe(false);
    expect(isShorter("year_1", "forever")).toBe(true);
    expect(isShorter("forever", "days_7")).toBe(false);
  });
  test("each has a key for its words", () => {
    expect(KEEP_OPTIONS.map(keepKey)).toEqual([
      "forever",
      "year1",
      "days90",
      "days30",
      "days7",
    ]);
  });
});
