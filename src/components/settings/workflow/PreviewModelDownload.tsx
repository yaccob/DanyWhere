/**
 * DanyWhere: what the live preview beside any speech model still needs, under
 * its switch (`live_preview_beside_model`) on the page "Workflow", in the
 * defaults, in a profile and at a step with a value of its own. The preview
 * runs on this computer whenever the speech model does, with a model of its
 * own; while that is missing, this offers its download, which leaves the
 * chosen speech model as it is (the Models page downloads a model to use
 * it). Else it says why the preview shows no words, or nothing. Nothing
 * downloads by itself. Shown only where the switch is on and the overlay
 * shows words.
 */
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PreviewUnavailable } from "@/bindings";
import { useDictationPlace } from "@/hooks/useDictationPlace";
import { useModelSize } from "@/hooks/useModelSize";
import {
  downloadStateOf,
  type DownloadState,
} from "@/lib/models/downloadState";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { DownloadRing } from "../../shared/DownloadRing";
import { StopDownloadButton } from "../../shared/StopDownloadButton";
import { Button } from "../../ui/Button";
import { cancelDownload } from "../models/modelEntries";

const T = "settings.advanced.overlay.livePreview";

/** The setting this stands under. */
export const PREVIEW_FIELD = "live_preview_beside_model";

/** The reasons no download changes, as the text that says each. A computer
 * or a build without a helper, and a helper that keeps failing, read the
 * same to a person: not here. */
const RULED_OUT: Partial<Record<PreviewUnavailable, string>> = {
  not_this_computer: `${T}.unavailable`,
  no_helper: `${T}.unavailable`,
  failing: `${T}.unavailable`,
  other_language: `${T}.otherLanguage`,
};

/** The backend's answer, and where the model's download was when asked. */
interface Answer {
  reason: PreviewUnavailable | null;
  during: DownloadState["state"];
}

/** How often it asks again while the preview is being prepared. */
const RECHECK_MS = 2000;

/** What is known of the preview's model for `values`, those of the layer the
 * switch is in: its languages count, not the ones in use. Nothing is asked
 * while the preview isn't `on`. */
export const usePreviewModel = (
  values: Record<string, unknown>,
  on: boolean,
) => {
  const language = (values.selected_language as string | undefined) ?? "auto";
  // As one string: the list may be a new array on every render.
  const spoken = (
    (values.spoken_languages as string[] | null | undefined) ?? []
  ).join(",");
  const place = useDictationPlace()?.kind;
  const byServer = place === "danywhere_server" || place === "server";

  const [id, setId] = useState("");
  const model = useModelStore((s) => s.models.find((m) => m.id === id));
  const download = useModelStore((s) => downloadStateOf(s, id).state);
  const percent = useModelStore((s) => s.downloadProgress[id]?.percentage ?? 0);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [asked, setAsked] = useState(0);

  useEffect(() => {
    if (!on) return;
    let current = true;
    commands
      .getLivePreviewModelId()
      .then((named) => {
        if (current) setId(named ?? "");
      })
      // Without the id there is no download to offer.
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [on]);

  // Every step of the download and a server taking over change the answer.
  useEffect(() => {
    if (!on) return;
    let current = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    commands
      .getLivePreviewUnavailable(language, spoken ? spoken.split(",") : [])
      .then((reason) => {
        if (!current) return;
        setAnswer({ reason: reason ?? null, during: download });
        // It is prepared in the background: ask until it is done.
        if (reason === "not_prepared")
          again = setTimeout(() => setAsked((n) => n + 1), RECHECK_MS);
      })
      // Without an answer nothing is said.
      .catch(() => undefined);
    return () => {
      current = false;
      clearTimeout(again);
    };
  }, [on, language, spoken, byServer, asked, download]);

  const ruledOut = answer?.reason ? RULED_OUT[answer.reason] : undefined;
  const loading =
    !!model && (download === "downloading" || download === "checking");
  // After a download ended, the offer waits for the answer that knows how:
  // the model may be there now.
  const offered =
    !!model && download === "none" && answer?.during === "none";
  return {
    id,
    model,
    download,
    percent,
    answer,
    language,
    byServer,
    ruledOut,
    offered,
    /** The preview is on and lacks only its model on this computer, which a
     * download brings or is bringing. */
    missing: on && !!answer && !ruledOut && (loading || offered),
  };
};

/** What stands under the switch, for one that knows the model's state. */
export const PreviewModelLines: React.FC<{
  of: ReturnType<typeof usePreviewModel>;
}> = ({ of }) => {
  const { t } = useTranslation();
  const modelSize = useModelSize();
  const { id, model, download, percent, answer, language, byServer } = of;
  if (!answer) return null;
  const { reason } = answer;
  const size = modelSize(model?.size_mb);
  const { ruledOut } = of;
  if (ruledOut)
    return (
      <p className="text-ink-2">
        {t(
          reason === "other_language" && language === "auto"
            ? `${T}.otherLanguageAuto`
            : ruledOut,
        )}
      </p>
    );

  if (model && (download === "downloading" || download === "checking")) {
    const checking = download === "checking";
    return (
      <div className="flex flex-wrap items-center gap-2">
        <p className="text-ink-2 tabular-nums">
          {checking
            ? t("onboarding.download.checking")
            : t("modelTable.downloadingLine", {
                percent: Math.round(percent),
                total: size,
              })}
        </p>
        <span className="flex shrink-0 items-center gap-1">
          <DownloadRing checking={checking} percent={percent} size={14} />
          <StopDownloadButton
            label={t("settings.models.cancelDownload", {
              name: getTranslatedModelName(model, t),
            })}
            onClick={() => cancelDownload(id)}
          />
        </span>
      </div>
    );
  }

  if (of.offered)
    return (
      <div className="flex flex-wrap items-center gap-2">
        <p className="min-w-0 grow basis-56 text-ink-2">
          {/* While a server transcribes, its preview needs no model here. */}
          {t(
            reason === "no_model" && !byServer
              ? `${T}.needsModel`
              : `${T}.needsModelHere`,
          )}
        </p>
        <Button
          variant="secondary"
          size="sm"
          // Only the download: choosing a speech model is another setting.
          onClick={() => void useModelStore.getState().downloadModel(id)}
        >
          {t(`${T}.download`, { size })}
        </Button>
      </div>
    );

  return reason === "not_prepared" ? (
    <p className="text-ink-2">{t(`${T}.preparing`)}</p>
  ) : null;
};

/** The same for a switch that stands by itself. */
export const PreviewModelDownload: React.FC<{
  values: Record<string, unknown>;
}> = ({ values }) => <PreviewModelLines of={usePreviewModel(values, true)} />;
