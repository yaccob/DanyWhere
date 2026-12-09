// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/components/settings/dictation-context/contextOutcome.test.ts
// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): the line
// "Context" of a History entry says how many earlier dictations went along
// and from where, or why none did. Which text it takes and with which
// values is decided here; `EntryContextInfo` shows it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { EntryContextOutcome } from "@/bindings";
import {
  ageDuration,
  contextLine,
  formatDuration,
  limitDuration,
} from "./contextOutcome";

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

const KEYS = "settings.history.context";

// ---- how long ------------------------------------------------------------------

check("an age below ten hours is said in minutes", () => {
  assert.deepEqual(ageDuration(0), { value: 0, unit: "minute" });
  assert.deepEqual(ageDuration(1), { value: 1, unit: "minute" });
  assert.deepEqual(ageDuration(125), { value: 125, unit: "minute" });
  assert.deepEqual(ageDuration(599), { value: 599, unit: "minute" });
});

check("from ten hours on in whole hours, rounded down", () => {
  assert.deepEqual(ageDuration(600), { value: 10, unit: "hour" });
  assert.deepEqual(ageDuration(659), { value: 10, unit: "hour" });
  assert.deepEqual(ageDuration(660), { value: 11, unit: "hour" });
  assert.deepEqual(ageDuration(5759), { value: 95, unit: "hour" });
});

check("from four days on in whole days, rounded down", () => {
  assert.deepEqual(ageDuration(5760), { value: 4, unit: "day" });
  assert.deepEqual(ageDuration(7199), { value: 4, unit: "day" });
  assert.deepEqual(ageDuration(7200), { value: 5, unit: "day" });
  assert.deepEqual(ageDuration(100_000), { value: 69, unit: "day" });
});

check("a limit of whole days is said in days", () => {
  assert.deepEqual(limitDuration(1440), { value: 1, unit: "day" });
  assert.deepEqual(limitDuration(2880), { value: 2, unit: "day" });
  assert.deepEqual(limitDuration(10_080), { value: 7, unit: "day" });
});

check("a limit of two whole hours or more is said in hours", () => {
  assert.deepEqual(limitDuration(120), { value: 2, unit: "hour" });
  assert.deepEqual(limitDuration(180), { value: 3, unit: "hour" });
  assert.deepEqual(limitDuration(600), { value: 10, unit: "hour" });
  assert.deepEqual(limitDuration(1500), { value: 25, unit: "hour" });
});

check("any other limit is said in minutes, one hour too", () => {
  assert.deepEqual(limitDuration(1), { value: 1, unit: "minute" });
  assert.deepEqual(limitDuration(60), { value: 60, unit: "minute" });
  assert.deepEqual(limitDuration(61), { value: 61, unit: "minute" });
  assert.deepEqual(limitDuration(90), { value: 90, unit: "minute" });
  assert.deepEqual(limitDuration(150), { value: 150, unit: "minute" });
  assert.deepEqual(limitDuration(1441), { value: 1441, unit: "minute" });
});

check("the unit's word comes from the language, not from a text", () => {
  assert.equal(
    formatDuration("en", { value: 125, unit: "minute" }),
    "125 minutes",
  );
  assert.equal(formatDuration("en", { value: 1, unit: "minute" }), "1 minute");
  assert.equal(formatDuration("en", { value: 2, unit: "hour" }), "2 hours");
  assert.equal(formatDuration("en", { value: 1, unit: "day" }), "1 day");
  assert.equal(
    formatDuration("de", { value: 125, unit: "minute" }),
    "125 Minuten",
  );
  assert.equal(formatDuration("de", { value: 2, unit: "hour" }), "2 Stunden");
  assert.equal(formatDuration("de", { value: 1, unit: "day" }), "1 Tag");
});

check("a language Intl doesn't know still gets a number and a unit", () => {
  assert.equal(
    formatDuration("no such language", { value: 5, unit: "minute" }),
    "5 minutes",
  );
});

// ---- which text ------------------------------------------------------------------

const OLDEST = 1_795_300_000;

check("context that went along: how many, from where, since when", () => {
  assert.deepEqual(
    contextLine(
      { kind: "sent", scope: "window", count: 3, oldest_at: OLDEST },
      false,
    ),
    { sent: true, key: `${KEYS}.fromWindow`, count: 3, oldestAt: OLDEST },
  );
  assert.deepEqual(
    contextLine(
      { kind: "sent", scope: "app", count: 1, oldest_at: null },
      false,
    ),
    { sent: true, key: `${KEYS}.fromApp`, count: 1, oldestAt: null },
  );
});

/** The text and the values of an outcome without context. */
const none = (outcome: EntryContextOutcome, linux = false) => {
  const line = contextLine(outcome, linux);
  assert.equal(line.sent, false);
  return line;
};

const plain = (key: string) => ({
  sent: false,
  key: `${KEYS}.${key}`,
  age: null,
  limit: null,
});

check("no context: each reason has its sentence", () => {
  assert.deepEqual(none({ kind: "not_asked" }), plain("notAsked"));
  assert.deepEqual(none({ kind: "app_excluded" }), plain("appExcluded"));
  assert.deepEqual(none({ kind: "no_app" }), plain("noApp"));
  assert.deepEqual(none({ kind: "no_title" }), plain("noTitle"));
  assert.deepEqual(none({ kind: "rework" }), plain("rework"));
});

check("no earlier dictation: from the window, or from the app", () => {
  assert.deepEqual(
    none({ kind: "none_earlier", scope: "window" }),
    plain("noneEarlierWindow"),
  );
  assert.deepEqual(
    none({ kind: "none_earlier", scope: "app" }),
    plain("noneEarlierApp"),
  );
});

check("too old: the age and the limit of then, each in its unit", () => {
  assert.deepEqual(
    none({
      kind: "too_old",
      scope: "window",
      age_minutes: 125,
      limit_minutes: 60,
    }),
    {
      sent: false,
      key: `${KEYS}.tooOldWindow`,
      age: { value: 125, unit: "minute" },
      limit: { value: 60, unit: "minute" },
    },
  );
  assert.deepEqual(
    none({
      kind: "too_old",
      scope: "app",
      age_minutes: 4000,
      limit_minutes: 1440,
    }),
    {
      sent: false,
      key: `${KEYS}.tooOldApp`,
      age: { value: 66, unit: "hour" },
      limit: { value: 1, unit: "day" },
    },
  );
});

check("on Linux no app is captured yet, and the sentence says so", () => {
  assert.deepEqual(none({ kind: "no_app" }, true), plain("noAppLinux"));
});

check("Linux changes no other sentence", () => {
  const outcomes: EntryContextOutcome[] = [
    { kind: "sent", scope: "window", count: 2, oldest_at: OLDEST },
    { kind: "sent", scope: "app", count: 2, oldest_at: OLDEST },
    { kind: "not_asked" },
    { kind: "app_excluded" },
    { kind: "no_title" },
    { kind: "none_earlier", scope: "window" },
    { kind: "none_earlier", scope: "app" },
    { kind: "too_old", scope: "window", age_minutes: 90, limit_minutes: 60 },
    { kind: "too_old", scope: "app", age_minutes: 90, limit_minutes: 60 },
    { kind: "rework" },
  ];
  for (const outcome of outcomes) {
    assert.deepEqual(
      contextLine(outcome, true),
      contextLine(outcome, false),
      outcome.kind,
    );
  }
});

check("every sentence of the line has an English text", () => {
  const english = JSON.parse(
    readFileSync(
      new URL("../../../i18n/locales/en/translation.json", import.meta.url),
      "utf8",
    ),
  ) as { settings: { history: { context?: Record<string, unknown> } } };
  const texts = english.settings.history.context ?? {};
  const outcomes: [EntryContextOutcome, boolean][] = [
    [{ kind: "not_asked" }, false],
    [{ kind: "app_excluded" }, false],
    [{ kind: "no_app" }, false],
    [{ kind: "no_app" }, true],
    [{ kind: "no_title" }, false],
    [{ kind: "none_earlier", scope: "window" }, false],
    [{ kind: "none_earlier", scope: "app" }, false],
    [
      { kind: "too_old", scope: "window", age_minutes: 1, limit_minutes: 1 },
      false,
    ],
    [
      { kind: "too_old", scope: "app", age_minutes: 1, limit_minutes: 1 },
      false,
    ],
    [{ kind: "rework" }, false],
  ];
  for (const [outcome, linux] of outcomes) {
    const { key } = contextLine(outcome, linux);
    const name = key.replace(`${KEYS}.`, "");
    assert.equal(typeof texts[name], "string", `${outcome.kind}: ${key}`);
  }
  // The counted ones in every plural form.
  for (const scope of ["window", "app"] as const) {
    const { key } = contextLine(
      { kind: "sent", scope, count: 1, oldest_at: null },
      false,
    );
    const name = key.replace(`${KEYS}.`, "");
    for (const form of ["zero", "one", "two", "few", "many", "other"]) {
      assert.equal(typeof texts[`${name}_${form}`], "string", `${key}_${form}`);
    }
  }
});

console.log(`${checks - failures} of ${checks} checks passed`);
if (failures > 0) process.exit(1);
