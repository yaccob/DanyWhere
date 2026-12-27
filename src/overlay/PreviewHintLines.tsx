// DanyWhere: what a recording's overlay says under its row while only the
// preview's model is missing on this computer (`danywhere_core::preview_hint`):
// that no words will show, and where the model is downloaded.
import React from "react";
import { CaptionsOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { PreviewHint } from "@/bindings";
import { areaLabelKey, pageLabelKey } from "@/lib/navigation";
import { PROFILE_FIELDS, pageOfValue } from "@/lib/profileFields";

/** The switch whose button downloads the model. */
const SWITCH = "live_preview_beside_model";

/** Nothing to press: it lies in a window that takes no focus. It names the
 * page and the switch as the settings do, without the button and the tab in
 * between (`settingPathInDefaults`): in 13 languages the whole way is a
 * line too long for the overlay's window. */
export const PreviewHintLines: React.FC<{ hint: PreviewHint }> = ({ hint }) => {
  const { t } = useTranslation();
  const place = [
    t(areaLabelKey("defaults")),
    t(pageLabelKey(pageOfValue(SWITCH))),
    t(PROFILE_FIELDS[SWITCH].label),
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
