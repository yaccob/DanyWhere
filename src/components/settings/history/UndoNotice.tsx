// DanyWhere: what the notices above History's list share that offer "Undo"
// for a while: a status the screen reader reads once, the button, and the
// countdown, one bar that shrinks by a CSS animation (no text changes every
// second, so nothing flickers or is read again); the notice ends by one
// timer (`onOver`).
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";

export const UndoNotice: React.FC<{
  text: string;
  /** When it ends, in the window's clock. */
  expiresAt: number;
  onUndo: () => void;
  onOver: () => void;
}> = ({ text, expiresAt, onUndo, onOver }) => {
  const { t } = useTranslation();

  useEffect(() => {
    const timer = setTimeout(onOver, Math.max(0, expiresAt - Date.now()));
    return () => clearTimeout(timer);
  }, [expiresAt, onOver]);

  const left = Math.max(0, expiresAt - Date.now());

  return (
    <div
      role="status"
      className="relative mx-4 overflow-hidden rounded-lg border border-line bg-wash px-3 py-2 text-sm text-text"
    >
      <div className="flex items-center justify-between gap-3">
        <span className="min-w-0 break-words">{text}</span>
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
