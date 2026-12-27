// DanyWhere: removing a single word from a word list, and taking it back for
// ten seconds (`src/stores/removedWordsStore.ts`, shown by
// `SettingsUndoNotices.tsx`).
import { commands, type RemovedWords, type WordsOf } from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import {
  DEFAULTS_SCOPE,
  becomesOwn,
  placeOfScope,
  sameScope,
  sameValue,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { useRemovedWordsStore } from "@/stores/removedWordsStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useValueUndoStore, wordsWaitFor } from "@/stores/valueUndoStore";
import {
  inTurnOf,
  runCoupling,
  writeWith,
} from "./profiles/scope/profileWriter";

/** The list as the settings name it: its field, and its id in there. */
const pathOf = (of: WordsOf): [string, string?] =>
  of.kind === "list" ? ["word_lists", of.id] : [of.kind];

/** A list of a scope as one name, for the chips of its words. */
export const placeOfWords = (scope: Scope, of: WordsOf): string =>
  [placeOfScope(scope), ...pathOf(of)].join("/");

/** The words the list holds in `settings`; `null` where it is gone, or the
 * profile. */
export const wordsIn = (
  settings: unknown,
  scope: Scope,
  of: WordsOf,
): string[] | null => {
  const values = scopeValues((settings ?? {}) as LayeredSettings, scope);
  if (!values) return null;
  if (of.kind !== "list") return (values[of.kind] ?? []) as string[];
  const lists = (values.word_lists ?? []) as { id: string; words?: string[] }[];
  const list = lists.find(({ id }) => id === of.id);
  return list ? (list.words ?? []) : null;
};

/** The words of `removed` its "Undo" would bring back now: none where the
 * profile or the list is gone, nor those that are there again, since the
 * profile follows the defaults once more or somebody added them. */
export const missingIn = (
  settings: unknown,
  { scope, of, words }: RemovedWords,
): string[] => {
  const now = wordsIn(settings, scope, of);
  return words
    .map(({ word }) => word)
    .filter((word) => now && !now.includes(word));
};

/** `removed` with what `settings` tell of it since, or `null` where that is
 * nothing new. Noted as soon as the settings show it, since a profile may
 * change the list for itself before "Undo" is pressed:
 * - "Change the Default Instead" made it a removal in the defaults: the
 *   profile followed them in the list until then, and does again without
 *   the words.
 * - A profile that follows the defaults only by now loses the words with
 *   them, as one that did when they were removed. */
export const noted = (
  settings: unknown,
  removed: RemovedWords,
): RemovedWords | null => {
  const { scope, of, words } = removed;
  const [field, entry] = pathOf(of);
  /** The profiles that follow the defaults in the list, without `word`. */
  const without = (word: string): string[] =>
    (((settings ?? {}) as LayeredSettings).profiles ?? [])
      .filter(
        (one) =>
          becomesOwn(one, field, { kind: "value" }, entry) &&
          wordsIn(settings, { kind: "profile", id: one.id }, of)?.includes(
            word,
          ) === false,
      )
      .map(({ id }) => id);
  if (scope.kind === "profile") {
    if (!removed.followed) return null;
    if (!words.some(({ word }) => without(word).includes(scope.id)))
      return null;
    return {
      scope: DEFAULTS_SCOPE,
      of,
      words: words.map((one) => ({ ...one, followers: without(one.word) })),
      followed: null,
    };
  }
  const all = words.map((one) => ({
    ...one,
    followers: [...new Set([...one.followers, ...without(one.word)])],
  }));
  return all.some(
    (one, at) => one.followers.length > words[at].followers.length,
  )
    ? { ...removed, words: all }
    : null;
};

/** Whether every word is there again, taken back or not: then there is
 * nothing left to undo, also once somebody removes one anew. */
export const allThere = (
  settings: unknown,
  { scope, of, words }: RemovedWords,
): boolean => {
  const now = wordsIn(settings, scope, of);
  return now !== null && words.every(({ word }) => now.includes(word));
};

/** The profile `id` got words back that the defaults lack by now, so it has
 * the defaults' list with them as its own (`follow_again` in
 * `word_lists/removed.rs`). What else the defaults lost meanwhile and it had
 * by following them comes back to it too when it does to them. */
const loseWithDefaults = (id: string, { of, followed }: RemovedWords) => {
  const { notices, replace } = useRemovedWordsStore.getState();
  for (const notice of notices) {
    const { removed } = notice;
    if (removed.scope.kind !== "defaults" || !sameValue(removed.of, of))
      continue;
    const words = removed.words.map((one) =>
      followed?.words.includes(one.word) && !one.followers.includes(id)
        ? { ...one, followers: [...one.followers, id] }
        : one,
    );
    replace(notice.id, { ...removed, words });
  }
};

const wordsNow = (scope: Scope, of: WordsOf) =>
  wordsIn(useSettingsStore.getState().settings, scope, of);

/** Removes `word` from the list, once the changes of it before this one are
 * over; a Quit waits for it. */
export const removeStoredWord = (
  scope: Scope,
  of: WordsOf,
  word: string,
): Promise<boolean> => {
  const [field, entry] = pathOf(of);
  return inTurnOf(scope, field, entry, async () => {
    if (!wordsNow(scope, of)?.includes(word)) return false;
    // What was removed there shortly before comes back with it, unless it
    // waits for a value of the list taken in between, which waits for this.
    const values = useValueUndoStore.getState().notices;
    const earlier = useRemovedWordsStore
      .getState()
      .notices.find(
        (notice) =>
          notice.expiresAt > Date.now() &&
          sameScope(notice.removed.scope, scope) &&
          sameValue(notice.removed.of, of) &&
          !wordsWaitFor(notice, values),
      );
    let removed: RemovedWords | null = null;
    const stored = await writeWith(scope, field, entry, async () => {
      const result = await commands.removeWord(
        scope,
        of,
        word,
        earlier?.removed ?? null,
      );
      if (result.status === "ok") removed = result.data;
      return result;
    });
    if (removed) useRemovedWordsStore.getState().show(removed, earlier?.id);
    return stored;
  });
};

/** Puts the words of the notice `id` back; the last one, or `null` where it
 * didn't work. Then they are offered again until their time is over: nothing
 * else holds them. */
export const restoreRemovedWords = (
  id: number,
  { scope, of }: RemovedWords,
): Promise<string | null> => {
  const { setUndoing, hide } = useRemovedWordsStore.getState();
  setUndoing(id, true);
  const [field, entry] = pathOf(of);
  return inTurnOf(scope, field, entry, async () => {
    // With a word whose removing was under way when "Undo" was pressed.
    const notice = useRemovedWordsStore
      .getState()
      .notices.find((one) => one.id === id);
    if (!notice) return null;
    const { removed } = notice;
    const back = await saving(
      runCoupling(() => commands.restoreWords(removed)),
    );
    if (!back) {
      setUndoing(id, false);
      return null;
    }
    hide(id);
    if (removed.scope.kind === "profile")
      loseWithDefaults(removed.scope.id, removed);
    return removed.words[removed.words.length - 1]?.word ?? null;
  });
};
