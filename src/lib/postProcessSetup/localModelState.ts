// DanyWhere: what the model on this computer is doing, as every place that
// chooses it shows it (sidecar qa 2026-12-04_0825; user, 2026-12-04: "Ich
// kriege kein Feedback, ob gerade das Modell runtergeladen wird …"): not
// downloaded, downloading with its progress and the time left, checked,
// prepared, loading, ready or failed. One function decides it from the
// backend's status, the running download and its last error, so the
// setup's cards, the provider choice and a profile's page say the same.
import type { LocalModelStatus } from "@/bindings";
import { hasRoom } from "./localModel";

/** The running download as `useLocalModelDownload` gives it. */
export interface LocalModelDownloadView {
  downloading: boolean;
  progress?: {
    downloaded: number;
    total: number;
    percentage: number;
    bytes_per_sec: number | null;
  };
  verifying: boolean;
}

/** The other local models and the downloads this window started, as the
 * local models' store keeps them: a model's room counts what their running
 * downloads still bring (review of feat/more-local-models, finding 2). */
export interface OtherDownloads {
  models: readonly LocalModelStatus[];
  running: Readonly<Record<string, true>>;
}

/** What the model is doing, in the order a user meets the states. */
export type LocalModelShown =
  | { kind: "unavailable" }
  | { kind: "not_downloaded"; partialBytes: number; room: boolean }
  | { kind: "download_failed"; error: string; room: boolean }
  | {
      kind: "downloading";
      percent: number | null;
      bytesPerSec: number | null;
      secondsLeft: number | null;
    }
  | { kind: "verifying" }
  | { kind: "preparing" }
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "failed"; reason: string };

/** Seconds a download still needs at its measured speed; null until the
 * speed is known. */
export const secondsLeft = (
  progress: LocalModelDownloadView["progress"],
): number | null => {
  if (!progress?.bytes_per_sec || progress.bytes_per_sec <= 0) return null;
  const rest = Math.max(0, progress.total - progress.downloaded);
  return Math.ceil(rest / progress.bytes_per_sec);
};

/** The state to show. A download that runs or is checked comes first; a
 * downloaded model says what the helper does with it; an error of an
 * earlier download counts only while the file is still missing. */
export const localModelShown = (
  status: LocalModelStatus,
  download: LocalModelDownloadView,
  error: string | null,
  others?: OtherDownloads,
): LocalModelShown => {
  if (status.unavailable) return { kind: "unavailable" };
  if (download.verifying) return { kind: "verifying" };
  if (download.downloading) {
    const progress = download.progress;
    return {
      kind: "downloading",
      percent: progress?.percentage ?? null,
      bytesPerSec: progress?.bytes_per_sec ?? null,
      secondsLeft: secondsLeft(progress),
    };
  }
  if (!status.downloaded) {
    const room = hasRoom(status, others?.models, others?.running);
    return error
      ? { kind: "download_failed", error, room }
      : { kind: "not_downloaded", partialBytes: status.partial_bytes, room };
  }
  const activity = status.activity;
  switch (activity.state) {
    case "preparing":
    case "idle":
    case "loading":
    case "ready":
      return { kind: activity.state };
    // Its helper ends now: the next dictation loads the model again, as
    // after the ending.
    case "unloading":
      return { kind: "idle" };
    case "failed":
      return { kind: "failed", reason: activity.reason };
  }
};

/** A duration as the language writes it, in whole minutes rounded up
 * ("12 minutes"), with hours from 60 minutes on ("1 hour, 5 minutes"). */
export const durationLabel = (seconds: number, language: string): string => {
  const minutes = Math.max(1, Math.ceil(seconds / 60));
  const unit = (value: number, name: "hour" | "minute") =>
    new Intl.NumberFormat(language, {
      style: "unit",
      unit: name,
      unitDisplay: "long",
    }).format(value);
  if (minutes < 60) return unit(minutes, "minute");
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (rest === 0) return unit(hours, "hour");
  return new Intl.ListFormat(language, { style: "long", type: "unit" }).format([
    unit(hours, "hour"),
    unit(rest, "minute"),
  ]);
};

const SHORT = "settings.postProcessing.setup.local.state.short";

/** The short form after a title or a provider's name ("ready"), as a key
 * under `settings.postProcessing.setup.local.state.short` with its values;
 * null where the place shows nothing (the model can't run here). */
export const shortStateKey = (
  shown: LocalModelShown,
): { key: string; percent?: number } | null => {
  switch (shown.kind) {
    case "unavailable":
      return null;
    case "not_downloaded":
    case "download_failed":
      return { key: `${SHORT}.notDownloaded` };
    case "downloading":
      return { key: `${SHORT}.downloading`, percent: shown.percent ?? 0 };
    case "verifying":
    case "preparing":
    case "idle":
    case "loading":
    case "ready":
    case "failed":
      return { key: `${SHORT}.${shown.kind}` };
  }
};
