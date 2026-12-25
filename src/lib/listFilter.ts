// DanyWhere: narrowing a list by what is typed, for a field with a list of
// its values (`components/ui/Combobox.tsx`). A word typed matches at the
// beginning of a label and at the beginning of each of its words, ignoring
// case; of several words typed each has to occur, in any order. A label
// matched at its very beginning goes before the others; apart from that
// the list keeps its order.
//
// The labels are folded once per list, so each key typed only looks through
// them; where a label matches, for highlighting, is asked for the rows on
// the screen alone.

/** A label as it is compared, and where each of its characters came from. */
type Folded = {
  text: string;
  /** For each UTF-16 unit of `text` the offset in the label its character
   * starts at, and the label's length at the end; `null` where both have
   * the same offsets. */
  from: number[] | null;
};

const ASCII = /^[\x00-\x7f]*$/;
/** What belongs to the letter before it: a mark, or a Korean syllable's
 * vowel and last consonant, written apart as a Mac writes a file's name. */
const MARK = /^[\p{M}\u1160-\u11ff]$/u;

/** Accents, and the vowel signs Arabic mostly leaves out: "acceleration" is to
 * find "Accélération", and "iptal" "İptal". Another script's own signs, such
 * as Hindi's vowels, stay. */
const ACCENTS = /[\u0300-\u036f\u064b-\u0652]/g;

/** `text` in the one case and without the accents it is compared in, also
 * where a letter's two cases have a different number of characters ("ß" and
 * "SS") or a form for a word's end ("ς"). */
export const fold = (text: string): string =>
  ASCII.test(text)
    ? text.toLowerCase()
    : text
        .normalize("NFD")
        .replace(ACCENTS, "")
        .normalize("NFC")
        .toUpperCase()
        .toLowerCase()
        .replace(/ς/g, "σ");

/** `label` folded letter by letter (the text `fold` gives), a letter with the marks after it as one:
 * a file's name from a Mac writes "ü" as "u" and its dots. */
const foldLabel = (label: string): Folded => {
  if (ASCII.test(label)) return { text: fold(label), from: null };
  let text = "";
  const from: number[] = [];
  let letter = "";
  let start = 0;
  const take = () => {
    const folded = fold(letter);
    for (let i = 0; i < folded.length; i++) from.push(start);
    text += folded;
  };
  let at = 0;
  for (const char of label) {
    if (letter !== "" && !MARK.test(char)) {
      take();
      letter = "";
      start = at;
    }
    letter += char;
    at += char.length;
  }
  if (letter !== "") take();
  from.push(label.length);
  return { text, from };
};

const LETTER = /^[\p{L}\p{M}\p{N}]$/u;
/** Scripts that put no space between words: a word may begin anywhere. */
const UNSPACED =
  /^[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]$/u;

const charFrom = (text: string, at: number): string =>
  String.fromCodePoint(text.codePointAt(at) ?? 0);

const charBefore = (text: string, at: number): string => {
  const low = text.charCodeAt(at - 1);
  const pair = at > 1 && low >= 0xdc00 && low <= 0xdfff;
  return text.slice(at - (pair ? 2 : 1), at);
};

/** Whether a word may begin at `at`; anything but a letter or a digit is
 * one of its own (".m4a", "#general", "–"). */
const beginsWord = (text: string, at: number): boolean => {
  if (at === 0) return true;
  const first = charFrom(text, at);
  return (
    !LETTER.test(first) ||
    UNSPACED.test(first) ||
    !LETTER.test(charBefore(text, at))
  );
};

/** Where `word` stands at the beginning of a word of `text`, from `from` on;
 * -1 where it doesn't. */
export const findWord = (text: string, word: string, from = 0): number => {
  let at = text.indexOf(word, from);
  while (at >= 0 && !beginsWord(text, at)) at = text.indexOf(word, at + 1);
  return at;
};

export const wordsOf = (typed: string): string[] =>
  typed
    .split(/\s+/u)
    .map(fold)
    // Also what is an accent alone.
    .filter((word) => word !== "");

export type ListFilter<T> = {
  /** Folds the labels ahead, so the first key typed waits for none of it. */
  prepare: () => void;
  /** The items what is typed leaves, in the order to show them; all of them
   * where nothing but white space is typed. */
  narrow: (typed: string) => readonly T[];
  /** Where what is typed matches in a label: offsets, start and end, in
   * order and without overlaps. */
  ranges: (label: string, typed: string) => [number, number][];
};

/** Where `typed` matches in `label`, each word where `find` finds it: offsets,
 * start and end, in order and without overlaps. */
export const rangesIn = (
  label: string,
  typed: string,
  find: (text: string, word: string, from?: number) => number,
): [number, number][] => {
  const { text, from } = foldLabel(label);
  const found: [number, number][] = [];
  for (const word of wordsOf(typed)) {
    let at = find(text, word);
    while (at >= 0) {
      let end = at + word.length;
      const start = from ? from[at] : at;
      // A letter that folds to two is highlighted whole.
      while (from && end < text.length && from[end] === from[end - 1]) end++;
      found.push([start, from ? from[end] : end]);
      at = find(text, word, end);
    }
  }
  found.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const joined: [number, number][] = [];
  for (const [start, end] of found) {
    const last = joined[joined.length - 1];
    if (last && start <= last[1]) last[1] = Math.max(last[1], end);
    else joined.push([start, end]);
  }
  return joined;
};

export const listFilter = <T>(
  items: readonly T[],
  labelOf: (item: T) => string,
): ListFilter<T> => {
  let folded: string[] | null = null;
  const foldedLabels = (): string[] =>
    (folded ??= items.map((item) => fold(labelOf(item))));
  return {
    prepare: () => void foldedLabels(),
    narrow: (typed) => {
      const words = wordsOf(typed);
      if (words.length === 0) return items;
      const labels = foldedLabels();
      const first: T[] = [];
      const others: T[] = [];
      items.forEach((item, index) => {
        const text = labels[index];
        const found = words.map((word) => findWord(text, word));
        if (found.includes(-1)) return;
        (found.includes(0) ? first : others).push(item);
      });
      return [...first, ...others];
    },
    ranges: (label, typed) => rangesIn(label, typed, findWord),
  };
};
