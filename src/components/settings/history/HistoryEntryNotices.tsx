// DanyWhere: the notices after an entry was deleted with its trash can, the
// one a clearing has (`UndoNotice.tsx`), one for each entry within its ten
// seconds.
import React from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { restoreEntry } from "./entryDeletion";
import type { EntryWorks } from "./entryWork";
import { UndoNotice } from "./UndoNotice";
import { nameOf } from "./undoName";

const TEXT = "settings.history.deleted";

export const HistoryEntryNotices: React.FC<{
  works: EntryWorks;
  /** The entry is back. */
  onBack: (id: number) => void;
}> = ({ works, onBack }) => {
  const { t } = useTranslation();
  const notices = useHistoryEntryStore((state) => state.notices);
  const hide = useHistoryEntryStore((state) => state.hide);

  return (
    <>
      {notices.map((notice) => {
        const name = nameOf(notice.text);
        return (
          <UndoNotice
            key={notice.batch}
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
      })}
    </>
  );
};
