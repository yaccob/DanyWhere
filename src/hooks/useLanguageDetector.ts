import { useCallback, useEffect, useState } from "react";
import { commands, events } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { BYTES_PER_MB } from "@/lib/utils/format";
import { useModelSize } from "./useModelSize";

/** Download id of the language detector (`LANGUAGE_DETECTOR_ID` in Rust). */
export const LANGUAGE_DETECTOR_ID = "language-detector";

/**
 * DanyWhere: the size of the detector this computer fetches, which depends
 * on whether the speech helper runs here; `null` until the backend said it.
 */
export const useLanguageDetectorSize = (): string | null => {
  const modelSize = useModelSize();
  const [bytes, setBytes] = useState<number | null>(null);

  useEffect(() => {
    let current = true;
    commands.getLanguageDetectorSizeBytes().then((size) => {
      if (current) setBytes(size);
    });
    return () => {
      current = false;
    };
  }, []);

  return bytes ? modelSize(bytes / BYTES_PER_MB) : null;
};

/** The language detector's download state, shared everywhere it's offered. */
export const useLanguageDetector = () => {
  const [downloaded, setDownloaded] = useState<boolean | null>(null);
  const [starting, setStarting] = useState(false);
  const progress = useModelStore(
    (state) => state.downloadProgress[LANGUAGE_DETECTOR_ID],
  );

  const refresh = useCallback(
    () => commands.isLanguageDetectorDownloaded().then(setDownloaded),
    [],
  );

  useEffect(() => {
    refresh();
    // A model download can bring the detector along, so any completion
    // may change it.
    const unlisten = events.modelDownloadComplete.listen(refresh);
    return () => {
      unlisten.then((stop) => stop());
    };
  }, [refresh]);

  const download = useCallback(async () => {
    setStarting(true);
    try {
      // Failure notices come from the model store's download-failed listener.
      await commands.downloadLanguageDetector();
    } finally {
      setStarting(false);
    }
    await refresh();
  }, [refresh]);

  // Stops at once in the UI; the next download resumes where this one ended.
  const cancel = useCallback(() => {
    setStarting(false);
    return useModelStore.getState().cancelDownload(LANGUAGE_DETECTOR_ID);
  }, []);

  return {
    downloaded,
    downloading: starting || progress !== undefined,
    percent: Math.round(progress?.percentage ?? 0),
    download,
    cancel,
  };
};
