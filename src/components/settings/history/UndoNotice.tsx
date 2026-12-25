// DanyWhere: what the notices that offer "Undo" for a while share, those
// above History's list and those after a deleted word list
// (`../SettingsUndoNotices.tsx`): a status the screen reader reads once, the button, and the
// countdown, one bar that shrinks by a CSS animation (no text changes every
// second, so nothing flickers or is read again); the notice ends by one
// timer (`onOver`).
import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { useNoticeEnd } from "./useNoticeEnd";

/** One whose entry is deleted and may come back: nothing shows, its time goes
 * on. */
export const HiddenNotice: React.FC<{
  expiresAt: number;
  onOver: () => void;
}> = ({ expiresAt, onOver }) => {
  useNoticeEnd(expiresAt, onOver);
  return null;
};

export const UndoNotice: React.FC<{
  text: string;
  /** When it ends, in the window's clock. */
  expiresAt: number;
  onUndo: () => void;
  onOver: () => void;
  /** Among those above History's list (`HistoryNotices.tsx`), which all have
   * the height of the place that is kept for them: a text too long for it
   * ends in "…" and says the rest when pointed at. */
  oneSize?: boolean;
}> = ({ text, expiresAt, onUndo, onOver, oneSize = false }) => {
  const { t } = useTranslation();

  useNoticeEnd(expiresAt, onOver);

  const left = Math.max(0, expiresAt - Date.now());

  return (
    <div
      role="status"
      className={`relative overflow-hidden rounded-lg border border-line bg-wash px-3 text-sm text-text ${
        oneSize ? "flex h-11 flex-col justify-center narrow:h-14" : "py-2"
      }`}
    >
      <div className="flex items-center justify-between gap-3">
        <span
          className={`min-w-0 break-words ${oneSize ? "line-clamp-1 narrow:line-clamp-2" : ""}`}
          title={oneSize ? text : undefined}
        >
          {text}
        </span>
        <Button
          variant="secondary"
          size="sm"
          onClick={onUndo}
          className="shrink-0"
        >
          {t("settings.history.clear.undo")}
        </Button>
      </div>
      <style>{`@keyframes history-undo-countdown { from { width: 100%; } to { width: 0%; } }
@media (prefers-reduced-motion: reduce) { [data-testid="undo-countdown"] { animation-duration: 0s !important; } }`}</style>
      <div
        // Each notice begins its own countdown.
        key={expiresAt}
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
