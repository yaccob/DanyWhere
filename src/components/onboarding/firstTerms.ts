/**
 * DanyWhere: the names exercise of the step "Try it out!" (decided by the
 * user on 2026-12-15): after holding and
 * tapping, the person says their name, sees what the speech model wrote,
 * and corrects it; more terms can be typed as chips. What it may promise
 * is the backend's one answer (`get_first_terms_way`,
 * `danywhere_core::first_terms::way`), and the terms go into the defaults'
 * word list through `save_first_terms`.
 */
import type { TermsHelp, TermsWay } from "@/bindings";
import {
  hasLetterOrDigit,
  MAX_WORD_LENGTH,
  normalizeWord,
} from "@/lib/utils/wordLists";

/** At most this many terms in the setup (`first_terms::MAX_TERMS`). */
export const MAX_SETUP_TERMS = 10;

/**
 * Where the exercise is:
 * - `say`: "Say your name."
 * - `check`: what the model wrote is in the note: right or not?
 * - `fix`: the field for the right spelling is open
 * - `terms`: the promise, more terms, and Done
 * - `again`: the second take of the name, where it shows success
 * - `done`, `skipped`: over, and it never comes back
 */
export type NameStage =
  | "say"
  | "check"
  | "fix"
  | "terms"
  | "again"
  | "done"
  | "skipped";

export const NAME_STAGES: readonly NameStage[] = [
  "say",
  "check",
  "fix",
  "terms",
  "again",
  "done",
  "skipped",
];

/** What the setup remembers of the exercise, across a relaunch. */
export interface NamesProgress {
  stage: NameStage;
  /** What the model wrote for the name, last take. */
  heard: string | null;
  /** The spelling the person gave; null where the name came out right. */
  fixed: string | null;
  /** The second take wrote the name as given. */
  rightAgain: boolean;
}

export const freshNames = (): NamesProgress => ({
  stage: "say",
  heard: null,
  fixed: null,
  rightAgain: false,
});

/** Whether the exercise is over (done or skipped): it isn't shown again. */
export const namesOver = (names: NamesProgress) =>
  names.stage === "done" || names.stage === "skipped";

/** Whether the exercise shows now: the way helps a term, both takes of the
 * step are done, and it isn't over. Unknown way (`null`): not shown. */
export const namesDue = (
  way: TermsWay | null,
  lessonsDone: boolean,
  names: NamesProgress,
): boolean =>
  !!way && way.help !== "nothing" && lessonsDone && !namesOver(names);

/** A take's text: what came into `after` that `before` didn't have, at
 * the place it was put (the longest common start and end left out). */
export const insertedText = (before: string, after: string): string => {
  let start = 0;
  while (
    start < before.length &&
    start < after.length &&
    before[start] === after[start]
  )
    start++;
  let end = 0;
  while (
    end < before.length - start &&
    end < after.length - start &&
    before[before.length - 1 - end] === after[after.length - 1 - end]
  )
    end++;
  return after.slice(start, after.length - end).trim();
};

/** The terms in a typed or pasted text: divided at commas and lines, each
 * as the word lists keep it (`normalizeWord`), blank and overlong ones
 * left out. */
export const termsIn = (text: string): string[] =>
  text
    .split(/[,\n\r]+/)
    .map(normalizeWord)
    .filter((term) => hasLetterOrDigit(term) && term.length <= MAX_WORD_LENGTH);

/** `terms` with those of `text` appended, each once, at most
 * {@link MAX_SETUP_TERMS}. */
export const withTerms = (terms: readonly string[], text: string): string[] => {
  const next = [...terms];
  for (const term of termsIn(text)) {
    if (next.length >= MAX_SETUP_TERMS) break;
    if (!next.includes(term)) next.push(term);
  }
  return next;
};

/** Whether `heard` has the name spelled as `name`. */
export const spelledRight = (heard: string | null, name: string) =>
  !!heard && heard.includes(name);

/** The sentence that says what DanyWhere does with the terms, by the way
 * the backend acts by. */
export const PROMISE_KEYS: Record<Exclude<TermsHelp, "nothing">, string> = {
  recognition: "onboarding.names.promiseRecognition",
  check: "onboarding.names.promiseCheck",
};

/** The exercise after the take of the name, whose text is `heard`: the
 * first take asks whether it's right; the second take, after a
 * correction, shows it right or asks again. */
export const afterTake = (
  names: NamesProgress,
  heard: string,
): NamesProgress => {
  if (names.stage === "again" && names.fixed !== null) {
    return spelledRight(heard, names.fixed)
      ? { ...names, stage: "terms", heard, rightAgain: true }
      : { ...names, stage: "check", heard, rightAgain: false };
  }
  return { ...names, stage: "check", heard };
};

/** The exercise's line once the name is settled: the promise only where
 * there is a term to promise it for; after a name that came out right and
 * nothing else entered, the question for more. */
export const termsLineKey = (
  help: Exclude<TermsHelp, "nothing">,
  names: NamesProgress,
  terms: readonly string[],
): string =>
  names.rightAgain
    ? "onboarding.names.rightAgain"
    : terms.length === 0
      ? "onboarding.names.nameRight"
      : PROMISE_KEYS[help];

/** "Yes, that's right": nothing to add; on to the other terms. */
export const nameRight = (names: NamesProgress): NamesProgress => ({
  ...names,
  stage: "terms",
});

/** The right spelling given: it becomes the first term. */
export const nameFixed = (
  names: NamesProgress,
  terms: readonly string[],
  spelling: string,
): { names: NamesProgress; terms: string[] } | null => {
  const [name] = termsIn(spelling);
  if (!name) return null;
  return {
    names: { ...names, stage: "terms", fixed: name, rightAgain: false },
    terms: withTerms(terms, name),
  };
};

/** "Say it again" is offered only where the way shows success and there
 * is a correction to show. */
export const offersAgain = (way: TermsWay | null, names: NamesProgress) =>
  !!way?.second_try && names.fixed !== null && !names.rightAgain;
