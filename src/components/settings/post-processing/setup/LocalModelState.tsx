import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import { ProgressLine } from "../../../shared/ProgressLine";
import {
  bytesLabel,
  downloadProblem,
  percentLabel,
  spaceNeeded,
  speedLabel,
} from "@/lib/postProcessSetup/localModel";
import {
  durationLabel,
  localModelShown,
  shortStateKey,
  type LocalModelShown,
} from "@/lib/postProcessSetup/localModelState";
import type { Translate } from "@/lib/displayNames";
import {
  useLocalModelDownload,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { CardLine } from "./SetupCard";

const KEY = "settings.postProcessing.setup.local";

/** A download's error as the card says it: what went wrong, in plain words. */
export const downloadFailureText = (t: Translate, error: string): string => {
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

/** Keeps the local model's status and its changes coming while a place
 * that shows it is on screen (`active`: the place shows the local model). */
const useWatchLocalModel = (active: boolean) => {
  const load = useLocalModelStore((s) => s.load);
  const listen = useLocalModelStore((s) => s.listen);
  useEffect(() => {
    if (!active) return;
    void listen();
    void load();
  }, [active, listen, load]);
};

/** What the local model is doing now, as every place derives it. */
export const useLocalModelShown = (active = true): LocalModelShown | null => {
  useWatchLocalModel(active);
  const status = useLocalModelStore((s) => s.status);
  const error = useLocalModelStore((s) => s.error);
  const download = useLocalModelDownload();
  if (!active || !status) return null;
  return localModelShown(status, download, error);
};

/** The short form after a title or a provider's name ("ready",
 * "downloading, 42%"); null where there is nothing to say. */
export const useLocalModelShortState = (active = true): string | null => {
  const { t, i18n } = useTranslation();
  const shown = useLocalModelShown(active);
  if (!shown) return null;
  const short = shortStateKey(shown);
  if (!short) return null;
  return t(short.key, {
    percent: percentLabel(short.percent ?? 0, i18n.language),
  });
};

/** The running download: its progress line, percent, speed and the time
 * left, Cancel. */
export const LocalModelDownloading: React.FC<{
  total: number;
  inert: boolean;
}> = ({ total, inert }) => {
  const { t, i18n } = useTranslation();
  const { progress, verifying } = useLocalModelDownload();
  const status = useLocalModelStore((s) => s.status);
  const error = useLocalModelStore((s) => s.error);
  const cancel = useLocalModelStore((s) => s.cancel);
  const language = i18n.language;
  const percent = progress?.percentage ?? 0;
  const shown = status
    ? localModelShown(status, { downloading: true, progress, verifying }, error)
    : null;
  const left = shown?.kind === "downloading" ? shown.secondsLeft : null;
  const values = {
    percent: percentLabel(percent, language),
    total: bytesLabel(total, language),
    speed: progress?.bytes_per_sec
      ? speedLabel(progress.bytes_per_sec, language)
      : "",
    time: left === null ? "" : durationLabel(left, language),
  };
  const line = verifying
    ? t(`${KEY}.verifying`)
    : progress
      ? t(
          !progress.bytes_per_sec
            ? `${KEY}.progressNoSpeed`
            : left === null
              ? `${KEY}.progress`
              : `${KEY}.progressRemaining`,
          values,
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
 * DanyWhere: what the model on this computer is doing, in full, where it
 * is chosen (sidecar qa 2026-12-04_0825): not downloaded with its size and
 * a button that downloads it (or why there isn't room), its download with
 * the time left and Cancel, then prepared, loading, ready or why it
 * couldn't be loaded. Nothing where it can't run here.
 */
export const LocalModelStateLine: React.FC<{ inert?: boolean }> = ({
  inert = false,
}) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const shown = useLocalModelShown();
  const status = useLocalModelStore((s) => s.status);
  const download = useLocalModelStore((s) => s.download);
  if (!shown || !status) return null;
  const size = bytesLabel(status.size_bytes, language);
  const noRoom = (
    <CardLine tone="warning">
      {t(`${KEY}.noRoom`, {
        needed: bytesLabel(spaceNeeded(status), language),
        free:
          status.free_disk_bytes === null
            ? ""
            : bytesLabel(status.free_disk_bytes, language),
      })}
    </CardLine>
  );
  const downloadButton = (label: string, room: boolean) => (
    <div>
      <Button
        variant="secondary"
        size="sm"
        disabled={inert || !room}
        onClick={() => void download()}
      >
        {label}
      </Button>
    </div>
  );
  const quiet = (text: string, busy = false) => (
    <div className="space-y-2" aria-live="polite">
      <CardLine>{text}</CardLine>
      {busy && <ProgressLine value={1} busy />}
    </div>
  );

  switch (shown.kind) {
    case "unavailable":
      return null;
    case "not_downloaded":
      return (
        <div className="space-y-2">
          <CardLine>
            {shown.partialBytes > 0
              ? t(`${KEY}.partial`, {
                  done: bytesLabel(shown.partialBytes, language),
                  total: size,
                })
              : t(`${KEY}.state.notDownloaded`, { size })}
          </CardLine>
          {!shown.room && noRoom}
          {downloadButton(
            shown.partialBytes > 0
              ? t(`${KEY}.continue`)
              : t(`${KEY}.state.download`),
            shown.room,
          )}
        </div>
      );
    case "download_failed":
      return (
        <div className="space-y-2">
          <CardLine tone="error">
            {downloadFailureText(t, shown.error)}
          </CardLine>
          {!shown.room && noRoom}
          {downloadButton(t(`${KEY}.tryAgain`), shown.room)}
        </div>
      );
    case "downloading":
    case "verifying":
      return <LocalModelDownloading total={status.size_bytes} inert={inert} />;
    case "preparing":
      return quiet(t(`${KEY}.state.preparing`), true);
    case "idle":
      return quiet(t(`${KEY}.state.idle`));
    case "loading":
      return quiet(t(`${KEY}.state.loading`), true);
    case "ready":
      return quiet(t(`${KEY}.state.ready`));
    case "failed":
      return (
        <CardLine tone="error">
          {t(`${KEY}.state.failed`, { reason: shown.reason })}
        </CardLine>
      );
  }
};
