import { modelOf } from "@/lib/modelChoice";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { create } from "zustand";
import { subscribeWithSelector } from "zustand/middleware";
import { produce } from "immer";
import {
  commands,
  events,
  type DownloadProgress,
  type ModelInfo,
  type ModelNote,
} from "@/bindings";
import i18n from "@/i18n";
import { notify, useNoticeStore } from "@/stores/noticeStore";
import { downloadFailureDetail } from "@/lib/modelDownloadFailure";

/** The key of a download's failure notice in the footer. */
export const downloadNoticeKey = (modelId: string) =>
  `model-download:${modelId}`;

/** Takes the notice of a download's failure back in this window: a new try
 * ends it here where it begins, and in every other window, one of which may
 * have told it, once it is over. */
const endFailureNotice = (modelId: string) =>
  useNoticeStore.getState().clearLocal(downloadNoticeKey(modelId));

export type { DownloadProgress };

// Using Record instead of Set/Map for Immer compatibility
interface ModelsStore {
  models: ModelInfo[];
  /** DanyWhere: what there is to say of a model on this computer, by its id
   * (`danywhere_core::model_note`); read with the models. */
  notes: Record<string, ModelNote>;
  currentModel: string;
  downloadingModels: Record<string, true>;
  verifyingModels: Record<string, true>;
  downloadProgress: Record<string, DownloadProgress>;
  loading: boolean;
  error: string | null;
  initialized: boolean;
  isRescanning: boolean;

  // Actions
  initialize: () => Promise<void>;
  loadModels: () => Promise<void>;
  loadNotes: () => Promise<void>;
  loadCurrentModel: () => Promise<void>;
  rescanLocalModels: () => Promise<void>;
  selectModel: (modelId: string) => Promise<boolean>;
  downloadModel: (modelId: string) => Promise<boolean>;
  cancelDownload: (modelId: string) => Promise<boolean>;
  deleteModel: (modelId: string) => Promise<boolean>;
  getModelInfo: (modelId: string) => ModelInfo | undefined;
  isModelDownloading: (modelId: string) => boolean;
  isModelVerifying: (modelId: string) => boolean;
  getDownloadProgress: (modelId: string) => DownloadProgress | undefined;

  // Internal setters
  setModels: (models: ModelInfo[]) => void;
  setCurrentModel: (modelId: string) => void;
  setError: (error: string | null) => void;
  setLoading: (loading: boolean) => void;
}

export const useModelStore = create<ModelsStore>()(
  subscribeWithSelector((set, get) => ({
    models: [],
    notes: {},
    currentModel: "",
    downloadingModels: {},
    verifyingModels: {},
    downloadProgress: {},
    loading: true,
    error: null,
    initialized: false,
    isRescanning: false,

    // Internal setters
    setModels: (models) => set({ models }),
    setCurrentModel: (currentModel) => set({ currentModel }),
    setError: (error) => set({ error }),
    setLoading: (loading) => set({ loading }),

    loadNotes: async () => {
      try {
        const noted = await commands.getModelNotes();
        set({
          notes: Object.fromEntries(noted.map((n) => [n.model_id, n.note])),
        });
      } catch (err) {
        console.error("Failed to load the models' notes:", err);
      }
    },

    loadModels: async () => {
      void get().loadNotes();
      try {
        const result = await commands.getAvailableModels();
        if (result.status === "ok") {
          set({ models: result.data, error: null });

          // Sync downloading state from backend
          set(
            produce((state) => {
              const backendDownloading: Record<string, true> = {};
              result.data
                .filter((m) => m.is_downloading)
                .forEach((m) => {
                  backendDownloading[m.id] = true;
                });

              // Merge: keep frontend state if downloading, add backend state
              Object.keys(backendDownloading).forEach((id) => {
                state.downloadingModels[id] = true;
              });

              // Remove models that backend says are NOT downloading AND
              // frontend doesn't have progress for (completed/cancelled)
              Object.keys(state.downloadingModels).forEach((id) => {
                if (!backendDownloading[id] && !state.downloadProgress[id]) {
                  delete state.downloadingModels[id];
                }
              });
            }),
          );
        } else {
          set({ error: `Failed to load models: ${result.error}` });
        }
      } catch (err) {
        set({ error: `Failed to load models: ${err}` });
      } finally {
        set({ loading: false });
      }
    },

    loadCurrentModel: async () => {
      try {
        const result = await commands.getCurrentModel();
        if (result.status === "ok") {
          set({ currentModel: result.data });
        }
      } catch (err) {
        console.error("Failed to load current model:", err);
      }
    },

    rescanLocalModels: async () => {
      set({ isRescanning: true });
      try {
        const result = await commands.rescanLocalModels();
        if (result.status !== "ok") {
          set({ error: `Failed to rescan models: ${result.error}` });
        }
        // On success the backend emits `models-updated`, which reloads the list
        // via the listener registered in initialize().
      } catch (err) {
        set({ error: `Failed to rescan models: ${err}` });
      } finally {
        set({ isRescanning: false });
      }
    },

    selectModel: async (modelId: string) => {
      try {
        set({ error: null });
        const result = await commands.setActiveModel(modelId);
        if (result.status === "ok") {
          set({ currentModel: modelId });
          // DanyWhere: the app stores the place with it (`lib/modelChoice`).
          await get().loadCurrentModel();
          return true;
        } else {
          set({ error: `Failed to switch to model: ${result.error}` });
          // DanyWhere: a model for this computer that doesn't load stays
          // chosen (`server_model_choice::put_back`).
          await get().loadCurrentModel();
          return false;
        }
      } catch (err) {
        set({ error: `Failed to switch to model: ${err}` });
        return false;
      }
    },

    downloadModel: async (modelId: string) => {
      try {
        endFailureNotice(modelId);
        set({ error: null });
        set(
          produce((state) => {
            state.downloadingModels[modelId] = true;
            state.downloadProgress[modelId] = {
              model_id: modelId,
              downloaded: 0,
              total: 0,
              percentage: 0,
            };
          }),
        );
        const result = await commands.downloadModel(modelId);
        if (result.status !== "ok") {
          // Fallback cleanup in case the model-download-failed event was not received
          // (e.g. listener not yet registered). The event handler is a no-op if it
          // arrives after this cleanup since deleting missing keys is safe.
          set(
            produce((state) => {
              delete state.downloadingModels[modelId];
              delete state.downloadProgress[modelId];
            }),
          );
        }
        return result.status === "ok";
      } catch {
        // model-download-failed event won't fire for JS exceptions (e.g. IPC error),
        // so clean up state here to avoid a stuck progress spinner.
        set(
          produce((state) => {
            delete state.downloadingModels[modelId];
            delete state.downloadProgress[modelId];
          }),
        );
        return false;
      }
    },

    cancelDownload: async (modelId: string) => {
      try {
        set({ error: null });
        const result = await commands.cancelDownload(modelId);
        if (result.status === "ok") {
          set(
            produce((state) => {
              delete state.downloadingModels[modelId];
              delete state.downloadProgress[modelId];
            }),
          );

          // Reload models to sync with backend state
          await get().loadModels();
          return true;
        } else {
          set({ error: `Failed to cancel download: ${result.error}` });
          return false;
        }
      } catch (err) {
        set({ error: `Failed to cancel download: ${err}` });
        return false;
      }
    },

    deleteModel: async (modelId: string) => {
      try {
        set({ error: null });
        const result = await commands.deleteModel(modelId);
        if (result.status === "ok") {
          await get().loadModels();
          await get().loadCurrentModel();
          return true;
        } else {
          set({ error: `Failed to delete model: ${result.error}` });
          return false;
        }
      } catch (err) {
        set({ error: `Failed to delete model: ${err}` });
        return false;
      }
    },

    getModelInfo: (modelId: string) => {
      return get().models.find((model) => model.id === modelOf(modelId));
    },

    isModelDownloading: (modelId: string) => {
      return modelId in get().downloadingModels;
    },

    isModelVerifying: (modelId: string) => {
      return modelId in get().verifyingModels;
    },

    getDownloadProgress: (modelId: string) => {
      return get().downloadProgress[modelId];
    },

    initialize: async () => {
      if (get().initialized) return;
      // DanyWhere: set before the first await, so a second caller (the
      // local post-processing model's store) can't register the listeners
      // twice.
      set({ initialized: true });

      // Set up event listeners. DanyWhere: before the first load, so that
      // nothing told meanwhile falls between.
      events.modelDownloadProgress.listen((event) => {
        const progress = event.payload;
        set(
          produce((state) => {
            state.downloadProgress[progress.model_id] = progress;
          }),
        );
      });

      events.modelDownloadComplete.listen((event) => {
        const modelId = event.payload;
        set(
          produce((state) => {
            delete state.downloadingModels[modelId];
            delete state.verifyingModels[modelId];
            delete state.downloadProgress[modelId];
          }),
        );
        endFailureNotice(modelId);
        get().loadModels();
      });

      events.modelDownloadFailed.listen((event) => {
        const { model_id: modelId, error } = event.payload;
        set(
          produce((state) => {
            delete state.downloadingModels[modelId];
            delete state.verifyingModels[modelId];
            delete state.downloadProgress[modelId];
            state.error = error;
          }),
        );
        // DanyWhere: every window hears of it; one says it.
        if (getCurrentWindow().label !== event.payload.tell_in) {
          endFailureNotice(modelId);
          return;
        }
        notify({
          cause: "person",
          title: i18n.t("errors.modelDownloadFailed"),
          detail: downloadFailureDetail(
            (key, options) => i18n.t(key, options),
            error,
          ),
          key: downloadNoticeKey(modelId),
        });
      });

      events.modelVerificationStarted.listen((event) => {
        const modelId = event.payload;
        set(
          produce((state) => {
            state.verifyingModels[modelId] = true;
          }),
        );
      });

      events.modelVerificationCompleted.listen((event) => {
        const modelId = event.payload;
        set(
          produce((state) => {
            delete state.verifyingModels[modelId];
          }),
        );
      });

      events.modelDownloadCancelled.listen((event) => {
        const modelId = event.payload;
        set(
          produce((state) => {
            delete state.downloadingModels[modelId];
            delete state.verifyingModels[modelId];
            delete state.downloadProgress[modelId];
          }),
        );
        endFailureNotice(modelId);
      });

      events.modelDeleted.listen(() => {
        get().loadModels();
        get().loadCurrentModel();
      });

      events.modelStateChanged.listen(() => {
        get().loadModels();
        get().loadCurrentModel();
      });

      events.modelsUpdated.listen(() => {
        get().loadModels();
        get().loadCurrentModel();
      });

      // DanyWhere: the model in use is the settings': a profile put in use
      // by the tray or a shortcut brings its own, also none, for which
      // nothing loads and no model's state changes.
      events.settingsChanged.listen(() => {
        get().loadCurrentModel();
      });

      // Load initial data
      await Promise.all([get().loadModels(), get().loadCurrentModel()]);
    },
  })),
);
