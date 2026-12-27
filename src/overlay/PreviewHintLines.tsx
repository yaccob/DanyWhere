// DanyWhere: what a recording's overlay says under its row while only the
// preview's model is missing on this computer (`danywhere_core::preview_hint`):
// that no words will show, and where the model is downloaded.
import React from "react";
import { CaptionsOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { PreviewHint } from "@/bindings";

/** Nothing to press: it lies in a window that takes no focus. The page, the
 * section and the switch go by their names in the settings. */
export const PreviewHintLines: React.FC<{ hint: PreviewHint }> = ({ hint }) => {
  const { t } = useTranslation();
  const place = [
    t("sidebar.advanced"),
    t("settings.advanced.groups.output"),
    t("settings.advanced.overlay.livePreview.title"),
  ].join(" › ");
  return (
    <div className="slock spreview" role="status">
      <CaptionsOff className="slock-glyph" aria-hidden="true" />
      <div>
        <p className="slock-line slock-what">
          {t("overlay.previewHint.missing", { model: hint.model })}
        </p>
        <p className="slock-line">
          {t("overlay.previewHint.download", { place })}
        </p>
      </div>
    </div>
  );
};
