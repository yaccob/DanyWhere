// DanyWhere: what the card of the model on this computer shows besides its
// texts (sidecar qa 2026-11-28_1346): sizes, speed and progress in the
// app's language (Intl, GB of 1024³ bytes as the Models page counts them),
// whether there is room for the download, and the download's error, which
// the backend sends as raw text (`managers/model/download.rs`), sorted into
// what a user can understand.
import type { LocalModelStatus } from "@/bindings";

/** The provider of DanyWhere's own model (`local_llm::PROVIDER_ID`). */
export const LOCAL_PROVIDER_ID = "local";

/** What a download leaves free at least, beside the file. */
export const LOCAL_MODEL_SPARE_BYTES = 1024 ** 3;

const GiB = 1024 ** 3;
const MiB = 1024 ** 2;

/** A size: GB with one decimal below 10 GB, whole above; MB below 1 GB. */
export const bytesLabel = (bytes: number, language: string): string => {
  if (bytes < GiB) {
    return new Intl.NumberFormat(language, {
      style: "unit",
      unit: "megabyte",
      maximumFractionDigits: 0,
    }).format(Math.round(bytes / MiB));
  }
  const gigabytes = bytes / GiB;
  const digits = gigabytes >= 10 ? 0 : 1;
  return new Intl.NumberFormat(language, {
    style: "unit",
    unit: "gigabyte",
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(gigabytes);
};

/** A download's speed in MB/s, with at most one decimal. */
export const speedLabel = (bytesPerSec: number, language: string): string =>
  new Intl.NumberFormat(language, {
    style: "unit",
    unit: "megabyte-per-second",
    maximumFractionDigits: 1,
  }).format(bytesPerSec / MiB);

/** A percentage from 0 to 100, whole, as the language writes it. */
export const percentLabel = (percent: number, language: string): string =>
  new Intl.NumberFormat(language, {
    style: "percent",
    maximumFractionDigits: 0,
  }).format(Math.min(100, Math.max(0, percent)) / 100);

/** The free space the download needs: what is still missing, plus 1 GB. */
export const spaceNeeded = (status: LocalModelStatus): number =>
  Math.max(0, status.size_bytes - status.partial_bytes) +
  LOCAL_MODEL_SPARE_BYTES;

/** What the running downloads of the other local models (`models`, as the
 * backend lists them, and `running`, the ones this window started) still
 * bring: the free space the backend measured doesn't count it yet (review
 * of feat/more-local-models, finding 2). */
export const bytesStillToCome = (
  status: LocalModelStatus,
  models: readonly LocalModelStatus[] = [],
  running: Readonly<Record<string, true>> = {},
): number =>
  models
    .filter(
      (model) =>
        model.model_id !== status.model_id &&
        !model.downloaded &&
        (model.downloading || running[model.model_id] === true),
    )
    .reduce(
      (sum, model) => sum + Math.max(0, model.size_bytes - model.partial_bytes),
      0,
    );

/** The free space left for `status`'s download once the other running
 * downloads are complete; null when the system didn't say. */
export const freeForDownload = (
  status: LocalModelStatus,
  models: readonly LocalModelStatus[] = [],
  running: Readonly<Record<string, true>> = {},
): number | null =>
  status.free_disk_bytes === null
    ? null
    : Math.max(
        0,
        status.free_disk_bytes - bytesStillToCome(status, models, running),
      );

/** Whether the free space is enough for the download, next to the other
 * local models' running downloads; when it isn't known, the download may
 * try. */
export const hasRoom = (
  status: LocalModelStatus,
  models: readonly LocalModelStatus[] = [],
  running: Readonly<Record<string, true>> = {},
): boolean => {
  const free = freeForDownload(status, models, running);
  return free === null || free >= spaceNeeded(status);
};

/** Why a download failed, as the card says it. */
export type DownloadProblem =
  | { kind: "corrupt" }
  | { kind: "connection" }
  | { kind: "server"; status: number }
  | { kind: "disk_full" }
  | { kind: "other"; error: string };

/** The kind of a download's error, from the backend's text. */
export const downloadProblem = (error: string): DownloadProblem => {
  if (/verification failed|file is corrupt|failed to verify/i.test(error)) {
    return { kind: "corrupt" };
  }
  // Windows says a full disk in the system's language; `StorageFull` is its
  // name in Rust, which a speech model's download tells.
  if (
    /no space left|not enough space|StorageFull|os error 28|enospc|disk full/i.test(
      error,
    )
  ) {
    return { kind: "disk_full" };
  }
  const http = /\bHTTP (\d{3})\b|\bkind: Status\((\d{3})/.exec(error);
  if (http) return { kind: "server", status: Number(http[1] ?? http[2]) };
  if (
    /stalled|no response within|error sending request|connection|timed ?out|dns|network|incomplete|reqwest::Error/i.test(
      error,
    )
  ) {
    return { kind: "connection" };
  }
  return { kind: "other", error };
};
