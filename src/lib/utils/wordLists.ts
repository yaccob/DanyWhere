/** Helpers for the global word list and the additional word lists. */

export interface WordListLike {
  id: string;
  name: string;
  words?: string[];
}

/** Dropdown value for "no additional list, only the global one". Not empty:
 * the dropdown treats an empty value as "nothing selected". */
export const NO_WORD_LIST = "__none__";

/** Longest word or phrase the lists take. */
export const MAX_WORD_LENGTH = 50;

/** Strips characters that would break the model's prompt's tags and
 * quotes and collapses whitespace; an apostrophe (' and ’), a hyphen and a
 * dot stay ("O'Brien"), as `danywhere_core::first_terms::term` keeps them. */
export const normalizeWord = (word: string) =>
  word.replace(/[<>"]/g, "").replace(/\s+/g, " ").trim();

/** Whether `word` has a letter or digit: an apostrophe alone is no word. */
export const hasLetterOrDigit = (word: string) => /[\p{L}\p{N}]/u.test(word);

export type AddWordResult =
  | { kind: "added"; words: string[] }
  | { kind: "duplicate"; word: string }
  | { kind: "invalid" };

/** `words` with `input` appended, unless it's blank, too long or already in. */
export const addWord = (words: string[], input: string): AddWordResult => {
  const word = normalizeWord(input);
  if (!hasLetterOrDigit(word) || word.length > MAX_WORD_LENGTH)
    return { kind: "invalid" };
  if (words.includes(word)) return { kind: "duplicate", word };
  return { kind: "added", words: [...words, word] };
};

export const removeWord = (words: string[], word: string): string[] =>
  words.filter((existing) => existing !== word);

/** The active-list dropdown's value: the active list's id, or
 * {@link NO_WORD_LIST} when none is active or the id names no list. */
export const activeListOption = (
  lists: WordListLike[],
  activeId: string | null | undefined,
): string =>
  activeId && lists.some((list) => list.id === activeId)
    ? activeId
    : NO_WORD_LIST;

/** DanyWhere (strand E2): the id of a list made in the defaults or in a
 * profile, as the backend's `add_list` makes them, unique among `taken`
 * (the lists of every layer, so an added entry never meets another). */
export const newWordListId = (taken: readonly string[], now: number) => {
  const base = `word_list_${now}`;
  let id = base;
  let suffix = 1;
  while (taken.includes(id)) {
    suffix += 1;
    id = `${base}_${suffix}`;
  }
  return id;
};

/** A list's name as the backend keeps it; `null` for an empty one. */
export const cleanListName = (name: string): string | null => {
  const trimmed = name.trim();
  return trimmed ? trimmed : null;
};

/** A list's words as the backend keeps them: trimmed, no blanks, each once. */
export const cleanListWords = (words: readonly string[]): string[] => {
  const cleaned: string[] = [];
  for (const word of words) {
    const trimmed = word.trim();
    if (trimmed && !cleaned.includes(trimmed)) cleaned.push(trimmed);
  }
  return cleaned;
};
