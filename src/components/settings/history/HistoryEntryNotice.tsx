// DanyWhere: the notice after an entry was deleted with its trash can, the
// one a clearing has (`UndoNotice.tsx`); each entry has its own for its ten
// seconds (`HistoryNotices.tsx`).
import React from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import {
  useHistoryEntryStore,
  type EntryNotice,
} from "@/stores/historyEntryStore";
import { restoreEntry } from "./entryDeletion";
import type { EntryWorks } from "./entryWork";
import { UndoNotice } from "./UndoNotice";
import { nameOf } from "./undoName";

const TEXT = "settings.history.deleted";

export const HistoryEntryNotice: React.FC<{
  notice: EntryNotice;
  works: EntryWorks;
  /** The entry is back. */
  onBack: (id: number) => void;
}> = ({ notice, works, onBack }) => {
  const { t } = useTranslation();
  const hide = useHistoryEntryStore((state) => state.hide);
  const name = nameOf(notice.text);

  return (
    <UndoNotice
      oneSize
      text={
        name
          ? t(TEXT, { text: ownRunIn(t(TEXT), name) })
          : t("settings.history.clear.done", {
              entries: t("settings.history.entriesCount", { count: 1 }),
            })
      }
      expiresAt={notice.expiresAt}
      onUndo={() =>
        void restoreEntry(notice, works).then((back) => {
          if (back) onBack(notice.entryId);
        })
      }
      onOver={() => hide(notice.batch)}
    />
  );
};
