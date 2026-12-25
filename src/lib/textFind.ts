// DanyWhere: the search in the editor window's sheet: where the sought words
// stand in its title and its text, whatever their case, and which of these
// places comes next. The page shows and marks them (`useEditorFind`).
import type { Place, Written } from "./editorUndo";

export type FindWay = "next" | "previous";

/** What a line break and the spaces that don't break count as: a field of
 * one line holds no line break, and a selection over two lines can be sought
 * all the same. */
const SPACES = /[\n  ]/g;

/** `text` without the difference between large and small letters, each
 * character where it was: "İ" is the only one whose small form is longer.
 * Turkish "ı" and "i" count as one, as "I" is the large form of both, and so
 * do the two small sigmas of Greek. */
const withoutCase = (text: string): string =>
  text
    .replace(SPACES, " ")
    .replace(/İ/g, "i")
    .toLowerCase()
    .replace(/ı/g, "i")
    .replace(/ς/g, "σ");

/** A character with the accents that follow it, or a Korean syllable in its
 * parts, as names of files on macOS and some PDF files have them. */
const CHARACTERS = /(?:[ᄀ-ᄒ][ᅡ-ᅵ][ᆨ-ᇂ]?|[^])\p{M}*/gu;

interface Folded {
  text: string;
  /** Where in the text as it is the character at `at` begins and ends. */
  begin: (at: number) => number;
  end: (at: number) => number;
}

const folded = (text: string): Folded => {
  if (text.normalize("NFC") === text)
    return {
      text: withoutCase(text),
      begin: (at) => at,
      end: (at) => at + 1,
    };
  const parts: string[] = [];
  const begins: number[] = [];
  const ends: number[] = [];
  for (const { 0: part, index } of text.matchAll(CHARACTERS)) {
    const composed = part.normalize("NFC");
    parts.push(composed);
    for (let at = 0; at < composed.length; at++) {
      begins.push(composed === part ? index + at : index);
      ends.push(composed === part ? index + at + 1 : index + part.length);
    }
  }
  return {
    text: withoutCase(parts.join("")),
    begin: (at) => begins[at],
    end: (at) => ends[at],
  };
};

/** What is one character with what stands before it: an accent or another
 * mark, what joins two emoji, the tone of their skin, the second unit. */
const JOINED = /^[\p{M}\u200d\udc00-\udfff\u{1f3fb}-\u{1f3ff}]/u;
const PICTURE = /^\p{Extended_Pictographic}/u;

/** Whether `at` lies between two characters as one sees them. A place that
 * ends within one would leave the rest of it behind, written over. */
const isBetween = (text: string, at: number): boolean => {
  if (at <= 0 || at >= text.length || text.charCodeAt(at) < 0x300) return true;
  const rest = String.fromCodePoint(text.codePointAt(at) ?? 0);
  return !(
    JOINED.test(rest) ||
    (text[at - 1] === "\u200d" && PICTURE.test(rest))
  );
};

/** The place's end, where what comes next leaves it as it is. */
export const behind = (place: Place): Place => ({ ...place, from: place.to });

/** Every place where `query` stands, the title's first, none within another. */
export const placesOf = (sheet: Written, query: string): Place[] => {
  const sought = withoutCase(query.normalize("NFC"));
  const places: Place[] = [];
  if (!sought) return places;
  for (const field of ["title", "text"] as const) {
    const whole = sheet[field];
    const { text, begin, end } = folded(whole);
    let last = 0;
    for (
      let at = text.indexOf(sought);
      at >= 0;
      at = text.indexOf(sought, at + sought.length)
    ) {
      let from = begin(at);
      let to = end(at + sought.length - 1);
      while (!isBetween(whole, from)) from--;
      while (!isBetween(whole, to)) to++;
      if (from < last) continue;
      places.push({ field, from, to });
      last = to;
    }
  }
  return places;
};

/** Which of `places` is the very part `selected`, or -1. */
export const placeAt = (places: Place[], selected: Place): number =>
  places.findIndex(
    ({ field, from, to }) =>
      field === selected.field && from === selected.from && to === selected.to,
  );

/** Whether `at` in `field` lies at `other` in its field or behind it. */
const reaches = (
  field: Place["field"],
  at: number,
  otherField: Place["field"],
  other: number,
): boolean => (field === otherField ? at >= other : field === "text");

/** The place a search that begins at `from` comes to first, going round at
 * the end: also one that begins right there. */
export const firstPlace = (
  places: Place[],
  from: Pick<Place, "field" | "from">,
): Place | null =>
  places.find((place) =>
    reaches(place.field, place.from, from.field, from.from),
  ) ??
  places[0] ??
  null;

/** The place behind what is selected, or before it, going round at either
 * end. */
export const nextPlace = (
  places: Place[],
  selected: Place,
  way: FindWay,
): Place | null => {
  if (way === "next")
    return firstPlace(places, { field: selected.field, from: selected.to });
  for (let at = places.length - 1; at >= 0; at--)
    if (reaches(selected.field, selected.from, places[at].field, places[at].to))
      return places[at];
  return places[places.length - 1] ?? null;
};
