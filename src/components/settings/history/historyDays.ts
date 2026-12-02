// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): History by
// days. Entries are grouped by their local calendar day under a heading:
// "Today", "Yesterday", else the weekday and date, with the year only when
// it isn't this year. The words come from `Intl`, so every locale has them
// without texts of its own. A heading counts the day's entries only once the
// day is known to be complete; a row shows only the time of day.

const formatters = new Map<string, Intl.DateTimeFormat>();

/** A date format of `locale`, made once; `en` when `locale` is no valid
 * language tag. */
const dateFormat = (
  locale: string,
  options: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat => {
  const key = `${locale}|${JSON.stringify(options)}`;
  let format = formatters.get(key);
  if (!format) {
    try {
      format = new Intl.DateTimeFormat(locale, options);
    } catch {
      format = new Intl.DateTimeFormat("en", options);
    }
    formatters.set(key, format);
  }
  return format;
};

const relativeDays = (locale: string, days: number): string => {
  try {
    return new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(
      days,
      "day",
    );
  } catch {
    return new Intl.RelativeTimeFormat("en", { numeric: "auto" }).format(
      days,
      "day",
    );
  }
};

/** `text` with its first letter in upper case, as a heading starts; text in
 * a script without capitals stays as it is. */
const capitalized = (text: string, locale: string): string => {
  const [first = "", ...rest] = Array.from(text);
  let upper: string;
  try {
    upper = first.toLocaleUpperCase(locale);
  } catch {
    upper = first.toUpperCase();
  }
  return upper + rest.join("");
};

const two = (value: number) => String(value).padStart(2, "0");

/** The local calendar day of `timestamp` (Unix seconds), as "YYYY-MM-DD". */
export const dayKey = (timestamp: number): string => {
  const date = new Date(timestamp * 1000);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
};

/** The entries of one day, in the order of the list; `timestamp` is the
 * first one's. */
export type DayGroup<T> = { key: string; timestamp: number; entries: T[] };

/** `entries` grouped by their local day. The groups follow the order in
 * which their days first appear, an entry out of step with its neighbours
 * joins its day's group, so no day shows twice. */
export const groupByDay = <T extends { timestamp: number }>(
  entries: T[],
): DayGroup<T>[] => {
  const groups = new Map<string, DayGroup<T>>();
  for (const entry of entries) {
    const key = dayKey(entry.timestamp);
    const group = groups.get(key);
    if (group) {
      group.entries.push(entry);
    } else {
      groups.set(key, { key, timestamp: entry.timestamp, entries: [entry] });
    }
  }
  return [...groups.values()];
};

/** Calendar days from `date` to `now` (1: yesterday), counted by the
 * calendar, so a day of 23 or 25 hours is one day as well. */
const daysBefore = (date: Date, now: Date): number =>
  Math.round(
    (Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) -
      Date.UTC(date.getFullYear(), date.getMonth(), date.getDate())) /
      86_400_000,
  );

/** The heading of the day of `timestamp` (Unix seconds), seen at `now`. */
export const dayLabel = (
  timestamp: number,
  now: Date,
  locale: string,
): string => {
  const date = new Date(timestamp * 1000);
  const before = daysBefore(date, now);
  if (before === 0 || before === 1) {
    return capitalized(relativeDays(locale, -before), locale);
  }
  const options: Intl.DateTimeFormatOptions = {
    weekday: "long",
    month: "long",
    day: "numeric",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  };
  return capitalized(dateFormat(locale, options).format(date), locale);
};

/** Whether the day at `index` of `groups` groups is complete: an older day
 * was loaded after it, or there are no more pages. The last day loaded may
 * go on on the next page, so its count would be too low. */
export const dayCountKnown = (
  index: number,
  groups: number,
  hasMore: boolean,
): boolean => index < groups - 1 || !hasMore;

/** The time of day of `timestamp` (Unix seconds), as a row shows it. */
export const timeOfDay = (timestamp: number, locale: string): string =>
  dateFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(
    new Date(timestamp * 1000),
  );

/** Milliseconds from `now` until the next local midnight, when "Today"
 * becomes "Yesterday". */
export const untilMidnight = (now: Date): number =>
  new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() -
  now.getTime();
