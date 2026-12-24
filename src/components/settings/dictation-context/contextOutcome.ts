// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): what the
// line "Context" of a History entry says of the entry's context outcome
// (`EntryContextOutcome`, `dictation_context.rs`): how many earlier
// dictations went along and from where, or why none did. Which text and
// which values is decided here; `EntryContextInfo` shows them.
import type { ContextScope, EntryContextOutcome } from "@/bindings";

const KEYS = "settings.history.context";

/** A span of time as the line says it: a whole number and its unit, which
 * `Intl.NumberFormat` names in the user's language. */
export interface Duration {
  value: number;
  unit: "minute" | "hour" | "day";
}

const HOUR = 60;
const DAY = 24 * HOUR;

/** How old the newest earlier dictation was, from its age in minutes: in
 * minutes below ten hours, in whole hours below four days, in whole days
 * from there on, each rounded down. */
export const ageDuration = (minutes: number): Duration => {
  if (minutes < 10 * HOUR) return { value: minutes, unit: "minute" };
  if (minutes < 4 * DAY) {
    return { value: Math.floor(minutes / HOUR), unit: "hour" };
  }
  return { value: Math.floor(minutes / DAY), unit: "day" };
};

/** The age limit, which the settings keep in minutes, in the unit it is a
 * whole number of: days, or hours from two hours on, else minutes (an hour
 * is "60 minutes", as the settings say it). */
export const limitDuration = (minutes: number): Duration => {
  if (minutes % DAY === 0) return { value: minutes / DAY, unit: "day" };
  if (minutes % HOUR === 0 && minutes >= 2 * HOUR) {
    return { value: minutes / HOUR, unit: "hour" };
  }
  return { value: minutes, unit: "minute" };
};

/** `duration` in `language`, the unit written out: "125 minutes",
 * „2 Stunden“. In English for a language `Intl` doesn't know. */
export const formatDuration = (
  language: string,
  { value, unit }: Duration,
): string => {
  const format = (locale: string) =>
    new Intl.NumberFormat(locale, {
      style: "unit",
      unit,
      unitDisplay: "long",
    }).format(value);
  try {
    return format(language);
  } catch {
    return format("en");
  }
};

/** What the line says: the key of its text and the values the text takes.
 * With earlier dictations (`sent`) the text is counted, and `oldestAt` is
 * when the oldest of them was made (Unix seconds), where that is known.
 * Without, the text is the reason's sentence; one that speaks of an age
 * takes `age` and `limit`. */
export type ContextLine =
  | { sent: true; key: string; count: number; oldestAt: number | null }
  | {
      sent: false;
      key: string;
      age: Duration | null;
      limit: Duration | null;
    };

/** The key of the text `name` for the place context went by: `<name>App`
 * for the app, `<name>Window` for the window. */
const placed = (name: string, scope: ContextScope): string =>
  `${KEYS}.${name}${scope === "app" ? "App" : "Window"}`;

/** A reason's sentence, which takes no values. */
const reason = (key: string): ContextLine => ({
  sent: false,
  key,
  age: null,
  limit: null,
});

/** What the line "Context" says of `outcome`. `linux`: the app runs on
 * Linux, where only DanyWhere's own windows are captured yet, and "no app"
 * says so. */
export const contextLine = (
  outcome: EntryContextOutcome,
  linux: boolean,
): ContextLine => {
  switch (outcome.kind) {
    case "sent":
      return {
        sent: true,
        key: placed("from", outcome.scope),
        count: outcome.count,
        oldestAt: outcome.oldest_at,
      };
    case "not_asked":
      return reason(`${KEYS}.notAsked`);
    case "app_excluded":
      return reason(`${KEYS}.appExcluded`);
    case "no_app":
      return reason(`${KEYS}.${linux ? "noAppLinux" : "noApp"}`);
    case "no_title":
      return reason(`${KEYS}.noTitle`);
    case "none_earlier":
      return reason(placed("noneEarlier", outcome.scope));
    case "too_old":
      return {
        sent: false,
        key: placed("tooOld", outcome.scope),
        age: ageDuration(outcome.age_minutes),
        limit: limitDuration(outcome.limit_minutes),
      };
    case "rework":
      return reason(`${KEYS}.rework`);
  }
};
