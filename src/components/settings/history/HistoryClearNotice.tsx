// DanyWhere: the notice after a clearing: "1,234 entries deleted. Undo", for
// the ten seconds the backend holds the clearing back (`UndoNotice.tsx`).
import React from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { UndoNotice } from "./UndoNotice";

export const HistoryClearNotice: React.FC = () => {
  const { t } = useTranslation();
  const notice = useHistoryClearStore((state) => state.notice);
  const hide = useHistoryClearStore((state) => state.hide);

  if (!notice) return null;

  const undo = async () => {
    const batch = notice.batch;
    hide();
    try {
      const result = await commands.undoHistoryClear(batch);
      if (result.status === "ok" && result.data > 0) {
        notify({
          cause: "person",
          title: t("settings.history.clear.undone", {
            entries: t("settings.history.entriesCount", {
              count: result.data,
            }),
          }),
        });
        return;
      }
      // It failed, and can be asked for again until the time is over.
      if (result.status === "error" && Date.now() < notice.expiresAt) {
        console.error("Failed to undo the clearing:", result.error);
        useHistoryClearStore.setState({ notice });
        notify({ cause: "person", title: t("settings.history.clear.failed") });
        return;
      }
    } catch (error) {
      console.error("Failed to undo the clearing of History:", error);
    }
    notify({
      cause: "person",
      title: t("settings.history.clear.tooLate"),
    });
  };

  const entries = t("settings.history.entriesCount", { count: notice.count });

  return (
    <UndoNotice
      text={
        notice.recordingsOnly
          ? t("settings.history.clear.doneRecordings", { entries })
          : t("settings.history.clear.done", { entries })
      }
      expiresAt={notice.expiresAt}
      onUndo={() => void undo()}
      onOver={hide}
    />
  );
};
