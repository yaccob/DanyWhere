// DanyWhere: the notices after a version of an entry was deleted, the one a
// clearing has (`UndoNotice.tsx`), one for each version within its ten
// seconds.
import React from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import type { EntryWorks } from "./entryWork";
import type { TextMatcher } from "./historySearch";
import { HiddenNotice, UndoNotice } from "./UndoNotice";
import { nameOf } from "./undoName";
import { restoreVersion } from "./versionDeletion";

const TEXT = "settings.history.versions.deleted";

export const HistoryVersionNotices: React.FC<{
  works: EntryWorks;
  /** The search's text, if History is searched. */
  matcher: TextMatcher | null;
}> = ({ works, matcher }) => {
  const { t } = useTranslation();
  const notices = useHistoryVersionStore((state) => state.notices);
  const hide = useHistoryVersionStore((state) => state.hide);

  return (
    <>
      {notices.map((notice) => {
        if (notice.away) {
          return (
            <HiddenNotice
              key={notice.key}
              expiresAt={notice.expiresAt}
              onOver={() => hide(notice.key)}
            />
          );
        }
        const { index, stack } = notice.deleted;
        const text = nameOf(stack[index]?.text ?? "");
        return (
          <UndoNotice
            key={notice.key}
            text={t(TEXT, { text: ownRunIn(t(TEXT), text) })}
            expiresAt={notice.expiresAt}
            onUndo={() => void restoreVersion(notice, works, matcher)}
            onOver={() => hide(notice.key)}
          />
        );
      })}
    </>
  );
};
