// DanyWhere: the notices after a profile was deleted
// (`../SettingsUndoNotices.tsx`).
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ownRunIn } from "@/lib/bidi";
import { useProfileUndoStore } from "@/stores/profileUndoStore";
import type { UndoLine } from "../undoLine";
import { restoreProfile } from "./profileDeletion";

const TEXT = "settings.profiles.undo.deleted";

/** The keyboard goes on from the profile that is back, in the sidebar: the
 * button that brought it back is gone. */
const focusProfile = (id: string) => {
  if (document.activeElement !== document.body) return;
  document
    .querySelector<HTMLElement>(`[data-profile-row="${CSS.escape(id)}"]`)
    ?.focus();
};

export const useProfileUndoLines = (): UndoLine[] => {
  const { t } = useTranslation();
  const notices = useProfileUndoStore((state) => state.notices);
  const hide = useProfileUndoStore((state) => state.hide);

  // Once the sidebar shows it again.
  const [back, setBack] = useState<{ id: string } | null>(null);
  useEffect(() => {
    if (back) focusProfile(back.id);
  }, [back]);

  // One on its way is over when its answer says so.
  return notices
    .filter(({ undoing }) => !undoing)
    .map((notice) => {
      const { id, name } = notice.deleted.profile;
      return {
        key: `profile ${notice.id}`,
        text: t(TEXT, { name: ownRunIn(t(TEXT), name) }),
        expiresAt: notice.expiresAt,
        onUndo: () =>
          void restoreProfile(notice).then((done) => done && setBack({ id })),
        onOver: () => hide(notice.id),
      };
    });
};
