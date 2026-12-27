// DanyWhere: what a recording's overlay says under its row while only the
// preview's model is missing on this computer (`danywhere_core::preview_hint`):
// that no words will show, and where the model is downloaded.
import React from "react";
import { CaptionsOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { PreviewHint } from "@/bindings";
import { settingPathInDefaults } from "@/lib/settingPath";

/** Nothing to press: it lies in a window that takes no focus. It names
 * every click up to the tab with the preview's switch, whose button downloads
 * the model, by the way the app names everywhere (`settingPathInDefaults`),
 * without the switch: with it the line is too long for the overlay's window
 * in 13 languages. */
export const PreviewHintLines: React.FC<{ hint: PreviewHint }> = ({ hint }) => {
  const { t } = useTranslation();
  const place = settingPathInDefaults("live_preview_beside_model", t)
    .split(" › ")
    .slice(0, -1)
    .join(" › ")
    // A no-break space: the dots of a button's name never begin a line.
    .replace(/ …/g, "\u00a0…");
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
