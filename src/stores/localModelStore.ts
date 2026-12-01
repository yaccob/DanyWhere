// DanyWhere: DanyWhere's own post-processing model on this computer (sidecar
// qa 2026-11-28_1346): what the backend says about it, its download and
// deleting it, shared by the setup's card, its connected card and the page
// Storage. The download's progress and its check come as the speech models'
// events under the model's `download_id`; `useModelStore` keeps them
// (`downloadProgress`, `verifyingModels`), so they aren't kept twice.
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { commands, type LocalEngine, type LocalModelStatus } from "@/bindings";
import { downloadNoticeKey, useModelStore } from "./modelStore";
import { useNoticeStore } from "./noticeStore";

interface LocalModelState {
  /** The backend's status; null until it answers (or when it can't). */
  status: LocalModelStatus | null;
  /** A download this window started and the backend hasn't ended yet. */
  running: boolean;
  /** Why the last download failed, as the backend said it; cleared by the
   * next try and by deleting. */
  error: string | null;
  /** The download's end events are listened to. */
  listening: boolean;

  /** Asks the backend for the status. */
  load: () => Promise<void>;
  listen: () => Promise<void>;
  /** Downloads the model, going on from an interrupted download; true once
   * the file is complete. */
  download: () => Promise<boolean>;
  cancel: () => Promise<void>;
  /** Deletes the file or the partial download; true when it is gone. */
  remove: () => Promise<boolean>;
  /** Lets `engine` run the model (a Mac with both engines); the status
   * says afterwards which one does. */
  chooseEngine: (engine: LocalEngine) => Promise<void>;
}

/** The backend's status, or `kept` when it can't give one. */
const readStatus = async (
  kept: LocalModelStatus | null,
): Promise<LocalModelStatus | null> => {
  try {
    return (await commands.getLocalModelStatus()) ?? kept;
  } catch (error) {
    console.error("Couldn't read the local model's status:", error);
    return kept;
  }
};

export const useLocalModelStore = create<LocalModelState>()((set, get) => ({
  status: null,
  running: false,
  error: null,
  listening: false,

  load: async () => {
    set({ status: await readStatus(get().status) });
  },

  listen: async () => {
    // The speech models' store keeps the progress and the check.
    void useModelStore.getState().initialize();
    if (get().listening) return;
    set({ listening: true });
    // A download this window didn't start (it ran on when the window was
    // opened again) ends here too.
    const ended = (event: { payload: unknown }) => {
      const id =
        typeof event.payload === "string"
          ? event.payload
          : (event.payload as { model_id?: unknown } | null)?.model_id;
      if (id === get().status?.download_id && !get().running) {
        void get().load();
      }
    };
    await Promise.all([
      listen("model-download-complete", ended),
      listen("model-download-cancelled", ended),
      listen("model-download-failed", ended),
    ]);
  },

  download: async () => {
    const id = get().status?.download_id;
    if (id) useNoticeStore.getState().clearLocal(downloadNoticeKey(id));
    set({ running: true, error: null });
    let error: string | null = null;
    try {
      const outcome = await commands.downloadLocalModel();
      if (outcome.status === "error") error = outcome.error;
    } catch (thrown) {
      error = String(thrown);
    }
    const status = await readStatus(get().status);
    set({ status, running: false, error });
    return error === null && status?.downloaded === true;
  },

  cancel: async () => {
    const outcome = await commands.cancelLocalModelDownload();
    if (outcome.status === "error") {
      console.error(
        "Couldn't cancel the local model's download:",
        outcome.error,
      );
    }
    await get().load();
  },

  chooseEngine: async (engine) => {
    if (get().status?.engine === engine) return;
    const outcome = await commands.setLocalModelEngine(engine);
    if (outcome.status === "error") {
      console.error("Couldn't choose the local model's engine:", outcome.error);
    }
    await get().load();
  },

  remove: async () => {
    const outcome = await commands.deleteLocalModel();
    set({ error: null, status: await readStatus(get().status) });
    if (outcome.status === "error") {
      set({ error: outcome.error });
      return false;
    }
    return true;
  },
}));

/** The local model's download as the card shows it: running (with its
 * progress once one came, and whether its file is being checked). */
export const useLocalModelDownload = () => {
  const status = useLocalModelStore((s) => s.status);
  const running = useLocalModelStore((s) => s.running);
  const id = status?.download_id ?? "";
  const progress = useModelStore((s) => s.downloadProgress[id]);
  const verifying = useModelStore((s) => id in s.verifyingModels);
  return {
    downloading: running || status?.downloading === true,
    progress,
    verifying,
  };
};
