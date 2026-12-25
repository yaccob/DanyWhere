// DanyWhere: the notices after a named word list was deleted
// (`SettingsUndoNotices.tsx`).
import { useTranslation } from "react-i18next";
import { useProfiles } from "@/hooks/useProfiles";
import { ownRunIn } from "@/lib/bidi";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import type { UndoLine } from "./undoLine";
import { restoreWordList } from "./wordListDeletion";

const TEXT = "settings.advanced.wordLists.deleted";

export const useWordListUndoLines = (): UndoLine[] => {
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
  return shown.map(({ id, deleted, expiresAt }) => ({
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
      void restoreWordList(deleted);
    },
    onOver: () => hide(id),
  }));
};
