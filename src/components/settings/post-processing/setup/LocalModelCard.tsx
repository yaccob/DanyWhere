import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import { ProgressLine } from "../../../shared/ProgressLine";
import {
  bytesLabel,
  downloadProblem,
  hasRoom,
  percentLabel,
  spaceNeeded,
  speedLabel,
} from "@/lib/postProcessSetup/localModel";
import type { Translate } from "@/lib/displayNames";
import {
  useLocalModelDownload,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { CardLine, SetupCard } from "./SetupCard";

const KEY = "settings.postProcessing.setup.local";

/** A download's error as the card says it: what went wrong, in plain words. */
const failureText = (t: Translate, error: string): string => {
  const problem = downloadProblem(error);
  const reason = (() => {
    switch (problem.kind) {
      case "corrupt":
        return t(`${KEY}.failedCorrupt`);
      case "connection":
        return t(`${KEY}.failedConnection`);
      case "server":
        return t(`${KEY}.failedServer`, { status: problem.status });
      case "disk_full":
        return t(`${KEY}.failedDiskFull`);
      case "other":
        return t(`${KEY}.failedOther`, { error: problem.error });
    }
  })();
  return `${t(`${KEY}.failed`)} ${reason}`;
};

/** The running download: its progress line, percent and speed, Cancel. */
const Downloading: React.FC<{ total: number; inert: boolean }> = ({
  total,
  inert,
}) => {
  const { t, i18n } = useTranslation();
  const { progress, verifying } = useLocalModelDownload();
  const cancel = useLocalModelStore((s) => s.cancel);
  const language = i18n.language;
  const percent = progress?.percentage ?? 0;
  const line = verifying
    ? t(`${KEY}.verifying`)
    : progress
      ? t(
          progress.bytes_per_sec ? `${KEY}.progress` : `${KEY}.progressNoSpeed`,
          {
            percent: percentLabel(percent, language),
            total: bytesLabel(total, language),
            speed: progress.bytes_per_sec
              ? speedLabel(progress.bytes_per_sec, language)
              : "",
          },
        )
      : t(`${KEY}.starting`);
  return (
    <div className="space-y-2">
      <ProgressLine
        value={verifying ? 1 : percent / 100}
        busy={verifying || !progress}
      />
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-sm tabular-nums text-ink-2" aria-live="polite">
          {line}
        </span>
        <Button
          variant="secondary"
          size="sm"
          disabled={inert}
          onClick={() => void cancel()}
        >
          {t(`${KEY}.cancel`)}
        </Button>
      </div>
    </div>
  );
};

/**
 * DanyWhere: the suggestion of DanyWhere's own model on this computer
 * (sidecar qa 2026-11-28_1346), where it can run: its name and size, the
 * free space, that the texts stay here, what it needs; one button
 * downloads and sets it up. While it downloads, the progress and Cancel;
 * an interrupted download goes on or is deleted, a failed one says why.
 */
export const LocalModelCard: React.FC<{
  prominent: boolean;
  inert?: boolean;
}> = ({ prominent, inert = false }) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const status = useLocalModelStore((s) => s.status);
  const error = useLocalModelStore((s) => s.error);
  const { downloading } = useLocalModelDownload();
  const setUp = usePostProcessSetupStore((s) => s.setUpLocalModel);
  const deletePartial = usePostProcessSetupStore((s) => s.deleteLocalModel);
  const setUpError = usePostProcessSetupStore((s) => s.localSetUpError);
  const [confirming, setConfirming] = useState(false);
  if (!status) return null;

  const size = bytesLabel(status.size_bytes, language);
  const free =
    status.free_disk_bytes === null
      ? null
      : bytesLabel(status.free_disk_bytes, language);
  const partial = !status.downloaded && status.partial_bytes > 0;
  const room = status.downloaded || hasRoom(status);

  const action = (() => {
    if (downloading) {
      return <Downloading total={status.size_bytes} inert={inert} />;
    }
    const label = status.downloaded
      ? t(`${KEY}.setUp`)
      : error
        ? t(`${KEY}.tryAgain`)
        : partial
          ? t(`${KEY}.continue`)
          : t(`${KEY}.download`);
    return (
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant={prominent ? "primary" : "outline"}
          size="md"
          disabled={inert || !room}
          onClick={() => void setUp()}
        >
          {label}
        </Button>
        {partial && (
          <Button
            variant="danger-ghost"
            size="sm"
            disabled={inert}
            onClick={() => {
              if (!confirming) {
                setConfirming(true);
                return;
              }
              setConfirming(false);
              void deletePartial();
            }}
            onBlur={() => setConfirming(false)}
          >
            {confirming
              ? t(`${KEY}.deletePartialConfirm`, {
                  size: bytesLabel(status.partial_bytes, language),
                })
              : t(`${KEY}.deletePartial`)}
          </Button>
        )}
      </div>
    );
  })();

  return (
    <SetupCard title={t(`${KEY}.title`, { name: status.name })}>
      <CardLine>{t(`${KEY}.body`)}</CardLine>
      <CardLine>
        {free === null
          ? t(`${KEY}.sizeOnly`, { size })
          : t(`${KEY}.size`, { size, free })}
      </CardLine>
      <CardLine tone="quiet">
        {t(`${KEY}.strong`)} {t(`${KEY}.firstAnswer`)}
      </CardLine>
      {status.downloaded && !downloading && (
        <CardLine>{t(`${KEY}.alreadyDownloaded`)}</CardLine>
      )}
      {partial && !downloading && (
        <CardLine>
          {t(`${KEY}.partial`, {
            done: bytesLabel(status.partial_bytes, language),
            total: size,
          })}
        </CardLine>
      )}
      {!room && !downloading && (
        <CardLine tone="warning">
          {t(`${KEY}.noRoom`, {
            needed: bytesLabel(spaceNeeded(status), language),
            free: free ?? "",
          })}
        </CardLine>
      )}
      {error && !downloading && (
        <CardLine tone="error">{failureText(t, error)}</CardLine>
      )}
      {setUpError && (
        <CardLine tone="error">
          {t(`${KEY}.setUpFailed`, { error: setUpError })}
        </CardLine>
      )}
      {action}
    </SetupCard>
  );
};
