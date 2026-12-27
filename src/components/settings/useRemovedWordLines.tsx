// DanyWhere: the notices after single words were removed from a word list
// (`SettingsUndoNotices.tsx`).
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import { providerInSentence } from "@/lib/displayNames";
import { useRemovedWordsStore } from "@/stores/removedWordsStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  useValueUndoStore,
  wordsWaitFor,
  type ValueNotice,
} from "@/stores/valueUndoStore";
import { HiddenNotice } from "./history/UndoNotice";
import { nameOf } from "./history/undoName";
import type { UndoLine } from "./undoLine";
import {
  allThere,
  noted,
  placeOfWords,
  restoreRemovedWords,
  wordsIn,
} from "./wordRemoval";

const TEXT = "settings.advanced.customWords.removed";

/** How many words a notice names, the last ones removed. */
const NAMED = 5;

/** The keyboard goes on from the word that is back, where it is on the page:
 * the button that brought it back is gone. */
const focusWord = (place: string, word: string) => {
  if (document.activeElement !== document.body) return;
  document
    .querySelector<HTMLElement>(
      `[data-words-of="${CSS.escape(place)}"] [data-word="${CSS.escape(word)}"]`,
    )
    ?.focus();
};

/** Those that can come back now, and the others, whose time goes on: `values`
 * are the notices of values taken that still can be taken back. */
export const useRemovedWordLines = (
  values: readonly ValueNotice[],
): { lines: UndoLine[]; waiting: React.ReactNode } => {
  const { t, i18n } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const notices = useRemovedWordsStore((state) => state.notices);
  const hide = useRemovedWordsStore((state) => state.hide);

  const replace = useRemovedWordsStore((state) => state.replace);
  const taking = useValueUndoStore((state) => state.taking);
  useEffect(() => {
    // Its answer says whether the words wait for it.
    if (taking) return;
    for (const notice of notices) {
      const { id, removed } = notice;
      if (!wordsWaitFor(notice, values) && allThere(settings, removed)) {
        hide(id);
        continue;
      }
      const now = noted(settings, removed);
      if (now) replace(id, now);
    }
  }, [settings, notices, values, taking, hide, replace]);

  // Once the page shows it again.
  const [back, setBack] = useState<{ place: string; word: string } | null>(
    null,
  );
  useEffect(() => {
    if (back) focusWord(back.place, back.word);
  }, [back]);

  const waits = notices.filter((notice) => wordsWaitFor(notice, values));
  const free = notices.filter((notice) => !waits.includes(notice));
  const lines = free.flatMap(({ id, removed, expiresAt, undoing }) => {
    if (undoing) return [];
    const { scope, of } = removed;
    // A profile or a list that is gone has no place for them for now; a word
    // that is there again, since the profile follows the defaults once more
    // or somebody added it, needs no "Undo".
    const now = wordsIn(settings, scope, of);
    const missing = removed.words
      .map(({ word }) => word)
      .filter((word) => now && !now.includes(word));
    if (missing.length === 0) return [];
    // In the language's quotation marks, as any name in a sentence.
    const named = missing
      .slice(-NAMED)
      .map((word) => ownRunIn(t(TEXT), providerInSentence(nameOf(word), t)));
    const words = new Intl.ListFormat(i18n.language, {
      type: "conjunction",
    }).format(named);
    return [
      {
        key: `words ${id}`,
        text: t(TEXT, {
          words: missing.length > NAMED ? `… ${words}` : words,
        }),
        expiresAt,
        onUndo: () =>
          void restoreRemovedWords(id, removed).then(
            (word) =>
              word !== null &&
              setBack({ place: placeOfWords(scope, of), word }),
          ),
        onOver: () => hide(id),
      },
    ];
  });
  return {
    lines,
    waiting: waits.map(({ id, expiresAt }) => (
      <HiddenNotice key={id} expiresAt={expiresAt} onOver={() => hide(id)} />
    )),
  };
};
