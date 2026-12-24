// DanyWhere: the notices after a version of an entry was deleted, the one a
// clearing has (`UndoNotice.tsx`), one for each version within its ten
// seconds.
import React from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import type { EntryWorks } from "./entryWork";
import type { TextMatcher } from "./historySearch";
import { UndoNotice } from "./UndoNotice";
import { restoreVersion } from "./versionDeletion";

const TEXT = "settings.history.versions.deleted";

/** How many characters of a version's text name it. */
const NAMED_BY = 40;

/** The beginning of a version's text on one line. */
const nameOf = (text: string): string => {
  const line = text.replace(/\s+/gu, " ").trim();
  const characters = Array.from(line.slice(0, 4 * NAMED_BY));
  return characters.length > NAMED_BY
    ? `${characters.slice(0, NAMED_BY).join("").trimEnd()}…`
    : line;
};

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
