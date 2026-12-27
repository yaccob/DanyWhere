import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import { ProgressLine } from "../../../shared/ProgressLine";
import {
  bytesLabel,
  downloadProblem,
  freeForDownload,
  hasRoom,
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
import { localModelTooLarge } from "@/lib/postProcessSetup/localModelOffer";
import {
  useLocalModel,
  useLocalModelDownload,
  useLocalModelOffer,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { CardLine } from "./SetupCard";
import { LocalModelTooLarge } from "./LocalModelTooLarge";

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

/** Keeps the local models' status and their changes coming while a place
 * that shows one is on screen (`active`: the place shows a local model). */
export const useWatchLocalModel = (active: boolean) => {
  const load = useLocalModelStore((s) => s.load);
  const listen = useLocalModelStore((s) => s.listen);
  useEffect(() => {
    if (!active) return;
    void listen();
    void load();
  }, [active, listen, load]);
};

/** What a local model is doing now, as every place derives it: the one
 * `modelId` names (the one stored where it is shown), else the suggested
 * one (sidecar qa 2026-12-04_1255). */
export const useLocalModelShown = (
  active = true,
  modelId?: string | null,
): LocalModelShown | null => {
  useWatchLocalModel(active);
  const status = useLocalModel(modelId);
  const error = useLocalModelStore((s) =>
    status ? (s.errors[status.model_id] ?? null) : null,
  );
  const download = useLocalModelDownload(modelId);
  // Its room counts the other running downloads (review of
  // feat/more-local-models, finding 2).
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  if (!active || !status) return null;
  return localModelShown(status, download, error, { models, running });
};

/** The short form after a title or a provider's name ("ready",
 * "downloading, 42%"); null where there is nothing to say. */
export const useLocalModelShortState = (
  active = true,
  modelId?: string | null,
): string | null => {
  const { t, i18n } = useTranslation();
  const shown = useLocalModelShown(active, modelId);
  if (!shown) return null;
  const short = shortStateKey(shown);
  if (!short) return null;
  return t(short.key, {
    percent: percentLabel(short.percent ?? 0, i18n.language),
  });
};

/** The running download of a model (the suggested one without an id): its
 * progress line, percent, speed and the time left, Cancel. */
export const LocalModelDownloading: React.FC<{
  total: number;
  inert: boolean;
  modelId?: string | null;
}> = ({ total, inert, modelId }) => {
  const { t, i18n } = useTranslation();
  const { progress, verifying } = useLocalModelDownload(modelId);
  const status = useLocalModel(modelId);
  const cancel = useLocalModelStore((s) => s.cancel);
  const language = i18n.language;
  const percent = progress?.percentage ?? 0;
  const shown = status
    ? localModelShown(status, { downloading: true, progress, verifying }, null)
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
          onClick={() => void cancel(status?.model_id)}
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
 * couldn't be loaded. Nothing where it can't run here. It describes the
 * model `modelId` names, the one stored where it is shown, else the
 * suggested one (sidecar qa 2026-12-04_1255).
 *
 * A model too large for this computer (`localModelTooLarge`) says so here
 * instead of a plain download button, also where it can't run at all
 * (`LocalModelTooLarge`).
 */
export const LocalModelStateLine: React.FC<{
  inert?: boolean;
  modelId?: string | null;
  /** Chooses another model where this one is chosen. */
  onUse: (modelId: string) => void;
}> = ({ inert = false, modelId, onUse }) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const shown = useLocalModelShown(true, modelId);
  const status = useLocalModel(modelId);
  const download = useLocalModelStore((s) => s.download);
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  const offer = useLocalModelOffer(true);
  const offerRead = useLocalModelStore((s) => s.offerRead);
  const error = useLocalModelStore((s) =>
    status ? (s.errors[status.model_id] ?? null) : null,
  );
  const { downloading } = useLocalModelDownload(modelId);
  if (!shown || !status) return null;
  const tooLarge = localModelTooLarge(status, offer, models);
  const size = bytesLabel(status.size_bytes, language);
  // What stays free once the other running downloads are complete.
  const free = freeForDownload(status, models, running);
  const noRoom = (
    <CardLine tone="warning">
      {t(`${KEY}.noRoom`, {
        needed: bytesLabel(spaceNeeded(status), language),
        free: free === null ? "" : bytesLabel(free, language),
      })}
    </CardLine>
  );
  // No plain button before the offer says whether the model fits, nor for
  // one that doesn't.
  const downloadButton = (label: string, room: boolean) =>
    !offerRead || tooLarge ? null : (
      <div>
        <Button
          variant="secondary"
          size="sm"
          disabled={inert || !room}
          onClick={() => void download(status.model_id)}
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

  const doing = (() => {
    switch (shown.kind) {
      case "unavailable":
        if (!tooLarge) return null;
        if (downloading) {
          return (
            <LocalModelDownloading
              total={status.size_bytes}
              inert={inert}
              modelId={status.model_id}
            />
          );
        }
        return error ? (
          <CardLine tone="error">{downloadFailureText(t, error)}</CardLine>
        ) : null;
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
        return (
          <LocalModelDownloading
            total={status.size_bytes}
            inert={inert}
            modelId={status.model_id}
          />
        );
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
  })();

  if (!tooLarge) return doing;
  return (
    <div className="space-y-2">
      <LocalModelTooLarge
        // The first of the two steps counts for this model only.
        key={status.model_id}
        status={status}
        tooLarge={tooLarge}
        inert={inert}
        download={
          status.downloaded ||
          status.unavailable !== null ||
          downloading ||
          !offerRead
            ? null
            : {
                room: hasRoom(status, models, running),
                start: () => void download(status.model_id),
              }
        }
        onUse={onUse}
      />
      {doing}
    </div>
  );
};
