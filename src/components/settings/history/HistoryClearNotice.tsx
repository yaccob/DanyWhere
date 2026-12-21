// DanyWhere: the notice after a clearing: "1,234 entries deleted. Undo", for
// the ten seconds the backend holds the clearing back. It is a status the
// screen reader reads once; the countdown is one bar that shrinks by a CSS
// transition (no text changes every second, so nothing flickers or is read
// again), and the notice ends by one timer at the end of the ten seconds.
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { Button } from "../../ui/Button";

export const HistoryClearNotice: React.FC = () => {
  const { t } = useTranslation();
  const notice = useHistoryClearStore((state) => state.notice);
  const hide = useHistoryClearStore((state) => state.hide);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(hide, Math.max(0, notice.expiresAt - Date.now()));
    return () => clearTimeout(timer);
  }, [notice, hide]);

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
    } catch (error) {
      console.error("Failed to undo the clearing of History:", error);
    }
    notify({
      cause: "person",
      title: t("settings.history.clear.tooLate"),
    });
  };

  const entries = t("settings.history.entriesCount", { count: notice.count });
  const left = Math.max(0, notice.expiresAt - Date.now());

  return (
    <div
      role="status"
      className="relative mx-4 overflow-hidden rounded-lg border border-line bg-wash px-3 py-2 text-sm text-text"
    >
      <div className="flex items-center justify-between gap-3">
        <span>
          {notice.recordingsOnly
            ? t("settings.history.clear.doneRecordings", { entries })
            : t("settings.history.clear.done", { entries })}
        </span>
        <Button variant="secondary" size="sm" onClick={undo}>
          {t("settings.history.clear.undo")}
        </Button>
      </div>
      <style>{`@keyframes history-undo-countdown { from { width: 100%; } to { width: 0%; } }
@media (prefers-reduced-motion: reduce) { [data-testid="undo-countdown"] { animation-duration: 0s !important; } }`}</style>
      <div
        aria-hidden="true"
        data-testid="undo-countdown"
        className="absolute bottom-0 start-0 h-0.5 bg-logo-primary"
        style={{
          animation: `history-undo-countdown ${left}ms linear forwards`,
        }}
      />
    </div>
  );
};
