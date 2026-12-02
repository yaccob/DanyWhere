// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/history/historyDays.test.ts
// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): History by
// days. Entries are grouped by their local calendar day under a heading:
// "Today", "Yesterday", else the weekday and date, with the year only when
// it isn't this year. A heading counts the day's entries only once the day
// is known to be complete; a row shows only the time.
import assert from "node:assert/strict";
import {
  dayCountKnown,
  dayKey,
  dayLabel,
  groupByDay,
  timeOfDay,
} from "./historyDays";

let checks = 0;
let failures = 0;
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

/** Unix seconds of a local time. */
const local = (year: number, month: number, day: number, hour = 12, min = 0) =>
  Math.floor(new Date(year, month - 1, day, hour, min).getTime() / 1000);

// Wednesday, December 2, 2026, 21:30 local time.
const NOW = new Date(2026, 11, 2, 21, 30);

check("a day is the local calendar day", () => {
  assert.equal(dayKey(local(2026, 12, 2, 0, 0)), "2026-12-02");
  assert.equal(dayKey(local(2026, 12, 2, 23, 59)), "2026-12-02");
  assert.equal(dayKey(local(2026, 12, 1, 23, 59)), "2026-12-01");
  assert.equal(dayKey(local(2026, 3, 9, 8, 0)), "2026-03-09");
});

check("entries are grouped by day in the order of the list", () => {
  const entries = [
    { id: 7, timestamp: local(2026, 12, 2, 21, 27) },
    { id: 6, timestamp: local(2026, 12, 2, 21, 5) },
    { id: 2, timestamp: local(2026, 12, 1, 22, 0) },
    { id: 1, timestamp: local(2026, 11, 29, 19, 10) },
  ];
  const groups = groupByDay(entries);
  assert.deepEqual(
    groups.map((group) => group.key),
    ["2026-12-02", "2026-12-01", "2026-11-29"],
  );
  assert.deepEqual(
    groups.map((group) => group.entries.map((entry) => entry.id)),
    [[7, 6], [2], [1]],
  );
  assert.equal(groups[0].timestamp, local(2026, 12, 2, 21, 27));
});

check("an entry out of order joins its day instead of repeating it", () => {
  // The backend pages by id; an entry whose time is out of step with its
  // id still goes under its own day, once.
  const groups = groupByDay([
    { id: 7, timestamp: local(2026, 12, 2, 21, 27) },
    { id: 1, timestamp: local(2026, 11, 29, 19, 10) },
    { id: 3, timestamp: local(2026, 12, 2, 18, 30) },
  ]);
  assert.deepEqual(
    groups.map((group) => group.entries.map((entry) => entry.id)),
    [[7, 3], [1]],
  );
});

check("no entries, no groups", () => {
  assert.deepEqual(groupByDay([]), []);
});

check("today and yesterday by name, other days by weekday and date", () => {
  assert.equal(dayLabel(local(2026, 12, 2, 8), NOW, "en"), "Today");
  assert.equal(dayLabel(local(2026, 12, 1, 8), NOW, "en"), "Yesterday");
  assert.equal(
    dayLabel(local(2026, 11, 30, 8), NOW, "en"),
    "Monday, November 30",
  );
  assert.equal(dayLabel(local(2026, 12, 2, 8), NOW, "de"), "Heute");
  assert.equal(dayLabel(local(2026, 12, 1, 8), NOW, "de"), "Gestern");
  assert.equal(
    dayLabel(local(2026, 11, 30, 8), NOW, "de"),
    "Montag, 30. November",
  );
});

check("a day of another year shows its year", () => {
  assert.equal(
    dayLabel(local(2025, 3, 14, 8), NOW, "en"),
    "Friday, March 14, 2025",
  );
  assert.equal(
    dayLabel(local(2025, 3, 14, 8), NOW, "de"),
    "Freitag, 14. März 2025",
  );
});

check("a heading starts with a capital where the language has them", () => {
  // French and Spanish write the weekday and "today" in lower case.
  assert.equal(
    dayLabel(local(2026, 11, 30, 8), NOW, "fr"),
    "Lundi 30 novembre",
  );
  assert.equal(dayLabel(local(2026, 12, 2, 8), NOW, "es"), "Hoy");
  // Languages without capitals are left as they are.
  assert.equal(dayLabel(local(2026, 12, 2, 8), NOW, "ja"), "今日");
});

check("yesterday across a month's and a year's end", () => {
  const newYear = new Date(2027, 0, 1, 0, 10);
  assert.equal(
    dayLabel(local(2026, 12, 31, 23, 50), newYear, "en"),
    "Yesterday",
  );
  assert.equal(
    dayLabel(local(2026, 12, 30, 12), newYear, "en"),
    "Wednesday, December 30, 2026",
  );
  const march = new Date(2026, 2, 1, 9, 0);
  assert.equal(dayLabel(local(2026, 2, 28, 23, 0), march, "en"), "Yesterday");
});

check("yesterday across a change of daylight saving time", () => {
  // Days of 23 and 25 hours: counted by the calendar, not by 24 hours.
  const afterSpring = new Date(2026, 2, 30, 0, 30);
  assert.equal(
    dayLabel(local(2026, 3, 29, 0, 10), afterSpring, "en"),
    "Yesterday",
  );
  const afterAutumn = new Date(2026, 9, 26, 23, 30);
  assert.equal(
    dayLabel(local(2026, 10, 25, 0, 10), afterAutumn, "en"),
    "Yesterday",
  );
});

check("a day's count only once the day is known to be complete", () => {
  // An older day loaded after it: complete.
  assert.equal(dayCountKnown(0, 3, true), true);
  assert.equal(dayCountKnown(1, 3, true), true);
  // The last loaded day may go on on the next page.
  assert.equal(dayCountKnown(2, 3, true), false);
  assert.equal(dayCountKnown(0, 1, true), false);
  // No more pages: every day is complete.
  assert.equal(dayCountKnown(2, 3, false), true);
  assert.equal(dayCountKnown(0, 1, false), true);
});

check("a row shows only the time of day", () => {
  const at = local(2026, 12, 2, 9, 5);
  assert.equal(timeOfDay(at, "de"), "09:05");
  // ICU puts a (narrow) space before AM.
  assert.match(timeOfDay(at, "en"), /^09:05\sAM$/u);
  assert.doesNotMatch(timeOfDay(at, "en"), /2026|December/u);
});

if (failures > 0) {
  console.error(
    `historyDays: ${failures} of ${checks} checks failed, ${checks - failures} passed`,
  );
  process.exit(1);
}
console.log(`historyDays: all ${checks} checks passed`);
