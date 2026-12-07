import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PreviewUnavailable } from "@/bindings";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface LivePreviewBesideModelProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again while the preview is being prepared. */
  recheckMs?: number;
}

/** Why the preview can't run, as the text key of its reason. A computer
 * or a build without a helper, and a helper that keeps failing, read the
 * same to a user: not here. */
const REASON_TEXT: Record<PreviewUnavailable, string> = {
  not_this_computer: "settings.advanced.overlay.livePreview.unavailable",
  no_helper: "settings.advanced.overlay.livePreview.unavailable",
  failing: "settings.advanced.overlay.livePreview.unavailable",
  other_language: "settings.advanced.overlay.livePreview.otherLanguage",
  no_model: "settings.advanced.overlay.livePreview.needsModel",
  not_prepared: "settings.advanced.overlay.livePreview.preparing",
};

/** The reasons nothing on this page changes: the switch then can't go on. */
const NOT_HERE: PreviewUnavailable[] = [
  "not_this_computer",
  "no_helper",
  "failing",
];

/** DanyWhere: the switch `live_preview_beside_model`. With the Live
 * overlay, a streaming model of its own shows a dictation's words beside
 * whatever speech model writes the text. The row belongs to the Live
 * overlay, where its words are seen, and says why the preview shows none
 * when it can't: the model missing, the page's language not one it has
 * words for, the computer. */
export const LivePreviewBesideModel: React.FC<LivePreviewBesideModelProps> =
  React.memo(
    ({ descriptionMode = "tooltip", grouped = false, recheckMs = 2000 }) => {
      const { t } = useTranslation();
      const { getSetting, updateSetting, isUpdating } = useSettings();
      const live = (getSetting("overlay_style") || "live") === "live";
      const language = getSetting("selected_language") ?? "auto";
      // As one string: the list is a new array on every render.
      const spoken = (getSetting("spoken_languages") ?? []).join(",");
      const enabled = getSetting("live_preview_beside_model") ?? false;
      const [answer, setAnswer] = useState<PreviewUnavailable | null>(null);
      const [asked, setAsked] = useState(0);

      useEffect(() => {
        if (!live) return;
        let current = true;
        let again: ReturnType<typeof setTimeout> | undefined;
        commands
          .getLivePreviewUnavailable(language, spoken ? spoken.split(",") : [])
          .then((now) => {
            if (!current) return;
            setAnswer(now);
            // The preparation runs in the background once the switch is on:
            // ask until it is done.
            if (now === "not_prepared" && enabled) {
              again = setTimeout(
                () => setAsked((count) => count + 1),
                recheckMs,
              );
            }
          })
          .catch(() => {
            // Without an answer the row shows its description.
          });
        return () => {
          current = false;
          clearTimeout(again);
        };
      }, [live, language, spoken, enabled, asked, recheckMs]);

      if (!live) return null;
      // Nothing is prepared for a preview that is off: the row then says what
      // the switch does, not that it waits.
      const reason = answer === "not_prepared" && !enabled ? null : answer;

      return (
        <ToggleSwitch
          checked={enabled}
          onChange={(next) => updateSetting("live_preview_beside_model", next)}
          isUpdating={isUpdating("live_preview_beside_model")}
          // A switch that is on can always be turned off.
          disabled={reason !== null && NOT_HERE.includes(reason) && !enabled}
          label={t("settings.advanced.overlay.livePreview.title")}
          description={t(
            reason
              ? REASON_TEXT[reason]
              : "settings.advanced.overlay.livePreview.description",
          )}
          // A reason is said in the row: a tooltip would hide it.
          descriptionMode={reason ? "inline" : descriptionMode}
          grouped={grouped}
        />
      );
    },
  );
