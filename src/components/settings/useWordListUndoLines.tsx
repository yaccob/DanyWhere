// DanyWhere: the notices after a named word list was deleted
// (`SettingsUndoNotices.tsx`).
import React from "react";
import { useTranslation } from "react-i18next";
import { useProfiles } from "@/hooks/useProfiles";
import { ownRunIn } from "@/lib/bidi";
import { listWaitsFor, type ValueNotice } from "@/stores/valueUndoStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { HiddenNotice } from "./history/UndoNotice";
import type { UndoLine } from "./undoLine";
import { restoreWordList } from "./wordListDeletion";

const TEXT = "settings.advanced.wordLists.deleted";

/** Those that can come back now, and the others, whose time goes on: `values`
 * are the notices of values taken that still can be taken back. */
export const useWordListUndoLines = (
  values: readonly ValueNotice[],
): { lines: UndoLine[]; waiting: React.ReactNode } => {
  const { t } = useTranslation();
  const { profiles } = useProfiles();
  const notices = useWordListUndoStore((state) => state.notices);
  const hide = useWordListUndoStore((state) => state.hide);

  // A list of a profile that is gone has nowhere to come back to.
  const shown = notices.filter(({ deleted: { scope } }) =>
    scope.kind === "profile"
      ? profiles.some((profile) => profile.id === scope.id)
      : true,
  );
  const waits = shown.filter((notice) => listWaitsFor(notice, values));
  const free = shown.filter((notice) => !waits.includes(notice));
  const lines = free.map(({ id, deleted, drafts, expiresAt }) => ({
    key: `word list ${id}`,
    text: t(TEXT, { name: ownRunIn(t(TEXT), deleted.list.name) }),
    expiresAt,
    onUndo: () => {
      hide(id);
      // The button is gone: the keyboard goes on from the lists, where they
      // are on the page.
      document
        .querySelector<HTMLElement>("[data-word-lists] [role=combobox]")
        ?.focus();
      void restoreWordList(deleted, drafts);
    },
    onOver: () => hide(id),
  }));
  return {
    lines,
    waiting: waits.map(({ id, expiresAt }) => (
      <HiddenNotice key={id} expiresAt={expiresAt} onOver={() => hide(id)} />
    )),
  };
};
