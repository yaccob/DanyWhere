// DanyWhere: the notice after an entry was given another app or window: what
// it belongs to now, and "Undo", which gives it exactly what it had
// (`UndoNotice.tsx`).
import React from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { notify } from "@/stores/noticeStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { windowLabel } from "../dictation-context/dictationContext";
import { HiddenNotice, UndoNotice } from "./UndoNotice";

const KEYS = "settings.history.place";

export const HistoryPlaceNotice: React.FC = () => {
  const { t } = useTranslation();
  const notice = useHistoryPlaceStore((state) => state.notice);
  const hide = useHistoryPlaceStore((state) => state.hide);

  if (!notice) return null;
  if (notice.away) {
    return <HiddenNotice expiresAt={notice.expiresAt} onOver={hide} />;
  }

  const undo = async () => {
    const { id, before } = notice;
    hide();
    // The button is gone: the keyboard goes on from the entry.
    document.querySelector<HTMLElement>(`[data-history-row="${id}"]`)?.focus();
    try {
      // An entry deleted meanwhile has nothing to give back to.
      const result = await commands.restoreHistoryEntryPlace(id, before);
      if (result.status !== "ok") throw new Error(result.error);
    } catch (error) {
      console.error("Failed to undo the change of the entry's app:", error);
      notify({
        cause: { app: "HistoryNotChanged" },
        title: t(`${KEYS}.failed`),
      });
    }
  };

  const { app_id, app_name, title } = notice.after;
  const place =
    windowLabel({
      window_app_id: app_id,
      window_app_name: app_name,
      window_title: title,
    }) ?? "";

  return (
    <UndoNotice
      text={t(`${KEYS}.moved`, {
        place: ownRunIn(t(`${KEYS}.moved`), place),
      })}
      expiresAt={notice.expiresAt}
      onUndo={() => void undo()}
      onOver={hide}
    />
  );
};
