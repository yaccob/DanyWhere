// DanyWhere: the notice after a version of an entry was deleted, the one a
// clearing has (`UndoNotice.tsx`); each version has its own for its ten
// seconds (`HistoryNotices.tsx`).
import React from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import {
  useHistoryVersionStore,
  type VersionNotice,
} from "@/stores/historyVersionStore";
import type { EntryWorks } from "./entryWork";
import type { TextMatcher } from "./historySearch";
import { UndoNotice } from "./UndoNotice";
import { nameOf } from "./undoName";
import { restoreVersion } from "./versionDeletion";

const TEXT = "settings.history.versions.deleted";

export const HistoryVersionNotice: React.FC<{
  notice: VersionNotice;
  works: EntryWorks;
  /** The search's text, if History is searched. */
  matcher: TextMatcher | null;
}> = ({ notice, works, matcher }) => {
  const { t } = useTranslation();
  const hide = useHistoryVersionStore((state) => state.hide);
  const { index, stack } = notice.deleted;
  const text = nameOf(stack[index]?.text ?? "");

  return (
    <UndoNotice
      oneSize
      text={t(TEXT, { text: ownRunIn(t(TEXT), text) })}
      expiresAt={notice.expiresAt}
      onUndo={() => void restoreVersion(notice, works, matcher)}
      onOver={() => hide(notice.key)}
    />
  );
};
