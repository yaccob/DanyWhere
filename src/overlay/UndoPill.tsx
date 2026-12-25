import React from "react";
import { useTranslation } from "react-i18next";
import { Undo2 } from "lucide-react";

/**
 * DanyWhere: the compact pill with the dot and what a shortcut or the tray
 * removed of the collected pieces, with "Undo" beside it. The overlay's
 * window never takes the focus, so a click leaves the keyboard with the
 * application in front. Its window is as tall as a key hint's (`overlay.rs`,
 * `COLLECTED_UNDO_STATE`), for a sentence on up to three lines.
 */
export const UndoPill: React.FC<{
  label: string;
  /** `null` once it was pressed. */
  onUndo: (() => void) | null;
}> = ({ label, onUndo }) => {
  const { t } = useTranslation();
  return (
    <div className="scard compact sundo">
      <div className="sbase">
        <span className="sdot ready" />
        <span className="swork-label" role="status">
          {label}
        </span>
        <button
          type="button"
          className="sinsert"
          disabled={onUndo === null}
          onClick={onUndo ?? undefined}
        >
          <Undo2 aria-hidden="true" />
          {t("settings.history.clear.undo")}
        </button>
      </div>
    </div>
  );
};
