// DanyWhere: the page History's clearing and its limit by age, as values
// without a component: how the question's choices become the backend's
// request, what the buttons and notices name, and how the limits compare.
// The backend decides what goes (`history_clear.rs`, `history_keep.rs`);
// this file only builds what it is asked with and reads what it answers.
import type {
  ClearCount,
  ClearRequest,
  HistoryKeepFor,
} from "@/bindings";

/** The ages "Older than" offers, from one day to a year. */
export const AGES = [
  "day1",
  "days7",
  "days30",
  "days90",
  "months6",
  "year1",
] as const;
export type Age = (typeof AGES)[number];

const DAY_SECONDS = 24 * 60 * 60;
const AGE_DAYS: Record<Age, number> = {
  day1: 1,
  days7: 7,
  days30: 30,
  days90: 90,
  months6: 182,
  year1: 365,
};

/** The Unix second an entry has to be older than to count as "older than age". */
export const beforeFor = (age: Age, nowSeconds: number): number =>
  nowSeconds - AGE_DAYS[age] * DAY_SECONDS;

export type Extent = "all" | "older" | "shown";

export interface Choices {
  extent: Extent;
  age: Age;
  /** The ids the filter showed when the question opened (never asked again). */
  shownIds: readonly number[];
  includeSaved: boolean;
  recordingsOnly: boolean;
}

/** The request for what the choices say; `countedUpTo` is held in the confirm. */
export const requestFor = (
  choices: Choices,
  nowSeconds: number,
  countedUpTo: number | null,
): ClearRequest => ({
  scope:
    choices.extent === "all"
      ? { kind: "all" }
      : choices.extent === "older"
        ? { kind: "older_than", before: beforeFor(choices.age, nowSeconds) }
        : { kind: "entries", ids: [...choices.shownIds] },
  include_saved: choices.includeSaved,
  recordings_only: choices.recordingsOnly,
  counted_up_to: countedUpTo,
});

/** How many entries go: those in scope, less the ★ ones that stay. */
export const goingOf = (count: ClearCount, includeSaved: boolean): number =>
  includeSaved ? count.entries : Math.max(0, count.entries - count.saved);

/** The limits from the longest to the shortest. */
export const KEEP_OPTIONS: readonly HistoryKeepFor[] = [
  "forever",
  "year_1",
  "days_90",
  "days_30",
  "days_7",
];

/** The label's key of a limit under `settings.history.keep`. */
export const keepKey = (keep: HistoryKeepFor): string =>
  ({
    forever: "forever",
    year_1: "year1",
    days_90: "days90",
    days_30: "days30",
    days_7: "days7",
  })[keep];

/** Whether `next` keeps entries for less time than `current`. */
export const isShorter = (
  next: HistoryKeepFor,
  current: HistoryKeepFor,
): boolean => KEEP_OPTIONS.indexOf(next) > KEEP_OPTIONS.indexOf(current);

/** How long the notice with "Undo" stays, as the backend holds a clearing. */
export const UNDO_MS = 10_000;
