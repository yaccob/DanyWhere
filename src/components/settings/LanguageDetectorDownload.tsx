import React from "react";
import { useTranslation } from "react-i18next";
import { DownloadMark } from "../shared/DownloadMark";
import { ProgressRing } from "../shared/ProgressRing";
import { StopDownloadButton } from "../shared/StopDownloadButton";
import { Tooltip } from "../ui/Tooltip";
import { useLanguageDetectorSize } from "../../hooks/useLanguageDetector";

interface LanguageDetectorDownloadProps {
  downloading: boolean;
  percent: number;
  /** Explains the size or the progress on hover. */
  hint?: string;
  /** Offers a stop button while downloading, where nothing else can stop it. */
  onCancel?: () => void;
}

/** The end of a row whose choice downloads the language detector: its size, then its progress. */
export const LanguageDetectorDownload: React.FC<
  LanguageDetectorDownloadProps
> = ({ downloading, percent, hint, onCancel }) => {
  const { t } = useTranslation();
  const size = useLanguageDetectorSize();
  const state = downloading ? (
    <span
      role="status"
      aria-label={t("modelSelector.downloading", { percentage: percent })}
      className="flex items-center gap-1.5 text-xs tabular-nums whitespace-nowrap text-ink-3"
    >
      <ProgressRing size={14} value={percent / 100} />
      {percent}%
    </span>
  ) : (
    <span className="flex items-center gap-1.5 text-xs whitespace-nowrap text-ink-3">
      {size}
      <DownloadMark accent />
    </span>
  );
  const stop = t("settings.general.language.stopDetectorDownload");

  return (
    <span className="flex items-center gap-1">
      {hint ? <Tooltip text={hint}>{state}</Tooltip> : state}
      {downloading && onCancel && (
        <StopDownloadButton label={stop} onClick={onCancel} />
      )}
    </span>
  );
};
