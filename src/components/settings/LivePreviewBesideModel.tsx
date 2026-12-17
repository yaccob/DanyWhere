import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PreviewUnavailable } from "@/bindings";
import {
  downloadStateOf,
  type DownloadState,
} from "@/lib/models/downloadState";
import { useModelSize } from "@/hooks/useModelSize";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { DownloadRing } from "../shared/DownloadRing";
import { StopDownloadButton } from "../shared/StopDownloadButton";
import { Button } from "../ui/Button";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";
import { cancelDownload } from "./models/modelEntries";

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
  // Under Automatic the row says the languages spoken instead
  // (OTHER_LANGUAGE_AUTOMATIC).
  other_language: "settings.advanced.overlay.livePreview.otherLanguage",
  no_model: "settings.advanced.overlay.livePreview.needsModel",
  not_prepared: "settings.advanced.overlay.livePreview.preparing",
};

/** Why the preview shows no words under Automatic, in a language it doesn't
 * know: the chosen language is Automatic, so the reason is the languages the
 * profile speaks, none of which the preview's model knows. */
const OTHER_LANGUAGE_AUTOMATIC =
  "settings.advanced.overlay.livePreview.otherLanguageAuto";

/** The reasons nothing on this page changes: the switch then can't go on. */
const NOT_HERE: PreviewUnavailable[] = [
  "not_this_computer",
  "no_helper",
  "failing",
];

/** The backend's answer, and where the model's download was when the row
 * asked for it. */
interface Answer {
  reason: PreviewUnavailable | null;
  during: DownloadState["state"];
}

/** The preview's model as the app's model store has it: where its download
 * is, and the model once the app lists it. Which model it is, the backend
 * says. */
const usePreviewModel = () => {
  const [id, setId] = useState("");
  useEffect(() => {
    let current = true;
    commands
      .getLivePreviewModelId()
      .then((model) => {
        if (current) setId(model);
      })
      .catch(() => {
        // Without the id the row offers no download.
      });
    return () => {
      current = false;
    };
  }, []);
  const info = useModelStore((s) => s.models.find((model) => model.id === id));
  const download = useModelStore((s) => downloadStateOf(s, id).state);
  const percent = useModelStore((s) => s.downloadProgress[id]?.percentage ?? 0);
  return { id, info, download, percent };
};

/** DanyWhere: the switch `live_preview_beside_model`. With the Live
 * overlay, a streaming model of its own shows a dictation's words beside
 * whatever speech model writes the text. The row belongs to the Live
 * overlay, where its words are seen, and says why the preview shows none
 * when it can't: the model missing, the page's language not one it has
 * words for, the computer. While the model is missing, the row offers its
 * download, which leaves the chosen speech model as it is; nothing
 * downloads by itself. */
export const LivePreviewBesideModel: React.FC<LivePreviewBesideModelProps> =
  React.memo(
    ({ descriptionMode = "tooltip", grouped = false, recheckMs = 2000 }) => {
      const { t } = useTranslation();
      const modelSize = useModelSize();
      const { getSetting, updateSetting, isUpdating } = useSettings();
      const live = (getSetting("overlay_style") || "live") === "live";
      const language = getSetting("selected_language") ?? "auto";
      // As one string: the list is a new array on every render.
      const spoken = (getSetting("spoken_languages") ?? []).join(",");
      // Not read yet: the factory value, on.
      const enabled = getSetting("live_preview_beside_model") ?? true;
      const model = usePreviewModel();
      const { download } = model;
      const [answer, setAnswer] = useState<Answer | null>(null);
      const [asked, setAsked] = useState(0);

      useEffect(() => {
        if (!live) return;
        let current = true;
        let again: ReturnType<typeof setTimeout> | undefined;
        commands
          .getLivePreviewUnavailable(language, spoken ? spoken.split(",") : [])
          .then((now) => {
            if (!current) return;
            setAnswer({ reason: now, during: download });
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
        // The model arriving, or its download ending another way, changes
        // the answer: every step of the download asks again.
      }, [live, language, spoken, enabled, asked, recheckMs, download]);

      if (!live) return null;
      const said = answer?.reason ?? null;
      // Nothing is prepared for a preview that is off: the row then says what
      // the switch does, not that it waits.
      const reason = said === "not_prepared" && !enabled ? null : said;
      const missing = reason === "no_model";
      const loading =
        missing && (download === "downloading" || download === "checking");
      // After a download ended, the offer waits for the answer that knows
      // how: the model may be there now. A model the app doesn't list has
      // no size to name and nothing to download.
      const offered =
        missing &&
        download === "none" &&
        answer?.during === "none" &&
        model.info !== undefined;
      const size = modelSize(model.info?.size_mb);

      const description = !loading
        ? t(
            reason === "other_language" && language === "auto"
              ? OTHER_LANGUAGE_AUTOMATIC
              : reason
                ? REASON_TEXT[reason]
                : "settings.advanced.overlay.livePreview.description",
          )
        : download === "checking"
          ? t("onboarding.download.checking")
          : // The Models page's words for a download that is on its way.
            t("modelTable.downloadingLine", {
              percent: Math.round(model.percent),
              total: size,
            });

      const before = offered ? (
        <Button
          variant="secondary"
          size="sm"
          className="shrink-0 whitespace-nowrap"
          // Only the download: choosing the model is the Models page's.
          onClick={() => void useModelStore.getState().downloadModel(model.id)}
        >
          {t("settings.advanced.overlay.livePreview.download", { size })}
        </Button>
      ) : loading && model.info ? (
        <span className="flex shrink-0 items-center gap-1">
          <DownloadRing
            checking={download === "checking"}
            percent={model.percent}
            size={14}
          />
          <StopDownloadButton
            label={t("settings.models.cancelDownload", {
              name: getTranslatedModelName(model.info, t),
            })}
            onClick={() => cancelDownload(model.id)}
          />
        </span>
      ) : undefined;

      return (
        <ToggleSwitch
          checked={enabled}
          onChange={(next) => updateSetting("live_preview_beside_model", next)}
          isUpdating={isUpdating("live_preview_beside_model")}
          // A switch that is on can always be turned off.
          disabled={reason !== null && NOT_HERE.includes(reason) && !enabled}
          label={t("settings.advanced.overlay.livePreview.title")}
          description={description}
          // A reason is said in the row: a tooltip would hide it.
          descriptionMode={reason ? "inline" : descriptionMode}
          grouped={grouped}
          before={before}
        />
      );
    },
  );
