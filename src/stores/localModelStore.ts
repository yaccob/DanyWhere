// DanyWhere: DanyWhere's own post-processing models on this computer
// (sidecar qa 2026-11-28_1346; several since qa 2026-12-04_1255): what the
// backend says about each, their downloads and deleting them, shared by the
// setup's cards, the provider's form, a profile's provider and the page
// Storage. Each download's progress and check come as the speech models'
// events under that model's `download_id`; `useModelStore` keeps them
// (`downloadProgress`, `verifyingModels`), so they aren't kept twice.
//
// An action without a model id acts on the catalog's first model, the one a
// blank stored id stands for; the setup's suggestion and the connected card
// name their model. Which model suits this computer and the user's
// languages comes from the offer (`get_local_model_offer`, sidecar qa
// 2026-12-04_1800, part D), asked whenever the menu or the setup is shown.
import { useEffect } from "react";
import { create } from "zustand";
import {
  commands,
  events,
  type AppSettings,
  type LocalModelActivityChanged,
  type LocalModelOffer,
  type LocalModelStatus,
} from "@/bindings";
import { hasRoom } from "@/lib/postProcessSetup/localModel";
import { localModelTooLarge } from "@/lib/postProcessSetup/localModelOffer";
import {
  chosenLocalModel,
  modelOfDownload,
  suggestedLocalModel,
  withActivity,
} from "@/lib/postProcessSetup/localModels";
import { downloadNoticeKey, useModelStore } from "./modelStore";
import { useNoticeStore } from "./noticeStore";
import { useSettingsStore } from "./settingsStore";

interface LocalModelState {
  /** Every local model DanyWhere offers, in the catalog's order, as the
   * backend last said; empty until it answers (or when it can't). */
  models: LocalModelStatus[];
  /** Downloads this window started that the backend hasn't ended yet, by
   * model id. */
  running: Record<string, true>;
  /** Why a model's last download or deleting failed, as the backend said
   * it, by model id; cleared by the next try and by deleting. */
  errors: Record<string, string>;
  /** The status and error of the model a blank stored id stands for (the
   * catalog's first); kept in step with `models` and `errors`. */
  status: LocalModelStatus | null;
  error: string | null;
  /** Which models fit this computer and how each did in the user's
   * languages, as the backend last said (`get_local_model_offer`); never
   * kept beyond this window, free memory and disk space change. */
  offer: LocalModelOffer | null;
  /** The backend answered the offer at least once (or failed to). */
  offerRead: boolean;
  /** The downloads' end events and the activity are listened to. */
  listening: boolean;
  /** Downloads a choice started by itself (`ensureDownloaded`), by model
   * id: choosing another model in the same place cancels such a download
   * when no place uses its model any more (`dropAutoDownload`); one the
   * user started with Download stays (review of feat/more-local-models,
   * finding 2). */
  auto: Record<string, true>;
  /** The latest `local-model-activity-changed` and how many came so far:
   * a list read while one came is older than it (finding 7). */
  lastActivity: LocalModelActivityChanged | null;
  activityCount: number;
  /** The deletions under way, by model id, each as what `remove` gives:
   * the backend may take a while (it waits for a start that loads the
   * same model), and a second delete of the model joins the first instead
   * of sending another (review of feat/more-local-models, finding 6). */
  deleting: Record<string, Promise<boolean>>;

  /** Asks the backend for every model's status. */
  load: () => Promise<void>;
  /** Asks for the list unless the store has one or a read is under way:
   * for places that only name a model (`useLocalModelList`). */
  list: () => Promise<void>;
  /** Asks the backend for the offer anew; a read under way is joined. */
  loadOffer: () => Promise<void>;
  listen: () => Promise<void>;
  /** Downloads a model (the suggested one without an id), going on from an
   * interrupted download; true once its file is complete. */
  download: (modelId?: string) => Promise<boolean>;
  /** Choosing a model while it is missing downloads it (sidecar qa
   * 2026-12-04_0825, decided; per model since qa 2026-12-04_1255): unless
   * it can't run here, is too large for this computer, is there or
   * downloading already, or the free space isn't enough, which the place
   * that chose it says instead; nor when `dropAutoDownload` took it back
   * while the helper was still asked. It is asked anew for each choice. An id the catalog doesn't know
   * stands for the suggested model. */
  ensureDownloaded: (modelId?: string) => Promise<void>;
  /** Cancels the download of `modelId` when a choice started it by itself
   * and none of `inUse` (the models some place still uses,
   * `localModelsInUse`) is it. */
  dropAutoDownload: (
    modelId: string,
    inUse: ReadonlySet<string>,
  ) => Promise<void>;
  cancel: (modelId?: string) => Promise<void>;
  /** Deletes a model's file or partial download; true when it is gone.
   * While a deletion of the model runs, another joins it (`deleting`). */
  remove: (modelId?: string) => Promise<boolean>;
}

type Kept = Pick<LocalModelState, "models" | "running" | "errors">;

/** The suggested model's status and error, from the kept fields. */
const suggestedOf = (kept: Kept) => {
  const status = suggestedLocalModel(kept.models);
  return {
    status,
    error: status ? (kept.errors[status.model_id] ?? null) : null,
  };
};

/** `record` without `key`. */
const without = <T>(record: Record<string, T>, key: string) => {
  if (!(key in record)) return record;
  const rest = { ...record };
  delete rest[key];
  return rest;
};

/** The backend's statuses, or `kept` when it can't give them. */
const readModels = async (
  kept: LocalModelStatus[],
): Promise<LocalModelStatus[]> => {
  try {
    return (await commands.listLocalModels()) ?? kept;
  } catch (error) {
    console.error("Couldn't read the local models' status:", error);
    return kept;
  }
};

export const useLocalModelStore = create<LocalModelState>()((set, get) => {
  /** The read `list` started, until it ends. */
  let listing: Promise<void> | null = null;
  /** The offer's read under way. */
  let offering: Promise<void> | null = null;
  /** How often a model's download by itself was taken back, by model id:
   * asking the helper what fits may take seconds, and the person may have
   * chosen another model by then. */
  const takenBack = new Map<string, number>();

  /** The offer again, where a place has asked for one: a download or a
   * deletion changes the free space. */
  const refreshOffer = () => {
    if (get().offerRead) void get().loadOffer();
  };

  /** Changes kept fields and the suggested model's status with them. */
  const put = (change: Partial<Kept>) =>
    set((state) => {
      const kept = { ...state, ...change };
      return { ...change, ...suggestedOf(kept) };
    });

  /** The model `modelId` names, or the suggested one. */
  const modelOf = (modelId?: string) => chosenLocalModel(get().models, modelId);

  /** The model id an action acts on. */
  const idOf = (modelId?: string) => modelId ?? modelOf()?.model_id ?? null;

  /** The backend's statuses, with the latest activity on top when it came
   * while they were read: the list may be older than it (review of
   * feat/more-local-models, finding 7). Every activity change sends an
   * event, so one that came before the read is in the list already. */
  const readFresh = async (): Promise<LocalModelStatus[]> => {
    const before = get().activityCount;
    const models = await readModels(get().models);
    const latest = get().lastActivity;
    return get().activityCount !== before && latest !== null
      ? withActivity(models, latest)
      : models;
  };

  return {
    models: [],
    running: {},
    errors: {},
    status: null,
    error: null,
    offer: null,
    offerRead: false,
    listening: false,
    auto: {},
    lastActivity: null,
    activityCount: 0,
    deleting: {},

    load: async () => {
      put({ models: await readFresh() });
    },

    list: async () => {
      if (get().models.length > 0) return;
      listing ??= get()
        .load()
        .finally(() => {
          listing = null;
        });
      await listing;
    },

    loadOffer: async () => {
      offering ??= (async () => {
        try {
          const offer = await commands.getLocalModelOffer();
          set({ offer: offer ?? null, offerRead: true });
        } catch (error) {
          console.error("Couldn't read the local model offer:", error);
          set({ offerRead: true });
        }
      })().finally(() => {
        offering = null;
      });
      await offering;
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
        const model = modelOfDownload(get().models, id);
        if (model && !get().running[model.model_id]) void get().load();
      };
      await Promise.all([
        events.modelDownloadComplete.listen(ended),
        events.modelDownloadCancelled.listen(ended),
        events.modelDownloadFailed.listen(ended),
        // What the helper does with which model: prepared, loading, ready,
        // unloaded or failed (sidecar qa 2026-12-04_0825); every other
        // model is idle.
        // Kept also before the first list, which a read under way may lack
        // (`readFresh`).
        events.localModelActivityChanged.listen((event) => {
          set((state) => ({
            lastActivity: event.payload,
            activityCount: state.activityCount + 1,
          }));
          const models = get().models;
          if (models.length > 0) {
            put({ models: withActivity(models, event.payload) });
          }
        }),
      ]);
    },

    download: async (modelId) => {
      // Without an id it is the suggested model's, which the list names
      // (finding 8).
      if (modelId === undefined && get().models.length === 0) {
        await get().load();
      }
      const id = idOf(modelId);
      if (id === null) return false;
      const downloadId = modelOf(id)?.download_id;
      if (downloadId) {
        useNoticeStore.getState().clearLocal(downloadNoticeKey(downloadId));
      }
      put({
        running: { ...get().running, [id]: true },
        errors: without(get().errors, id),
      });
      let error: string | null = null;
      try {
        const outcome = await commands.downloadLocalModel(id);
        if (outcome.status === "error") error = outcome.error;
      } catch (thrown) {
        error = String(thrown);
      }
      const models = await readFresh();
      put({
        models,
        running: without(get().running, id),
        errors:
          error === null ? get().errors : { ...get().errors, [id]: error },
      });
      refreshOffer();
      return (
        error === null &&
        models.find((model) => model.model_id === id)?.downloaded === true
      );
    },

    ensureDownloaded: async (modelId) => {
      const before = new Map(takenBack);
      await get().load();
      // What fits this computer now (another program may hold the graphics
      // memory since the last answer): a model too large for it is
      // downloaded only by the person's own second step.
      await get().loadOffer();
      const model = modelOf(modelId);
      if (!model || model.unavailable || model.downloaded) return;
      if (takenBack.get(model.model_id) !== before.get(model.model_id)) return;
      if (localModelTooLarge(model, get().offer, get().models)) return;
      if (model.downloading || get().running[model.model_id]) return;
      // Next to the other running downloads (finding 2).
      if (!hasRoom(model, get().models, get().running)) return;
      const id = model.model_id;
      set({ auto: { ...get().auto, [id]: true } });
      await get().download(id);
      set({ auto: without(get().auto, id) });
    },

    dropAutoDownload: async (modelId, inUse) => {
      if (inUse.has(modelId)) return;
      takenBack.set(modelId, (takenBack.get(modelId) ?? 0) + 1);
      if (!get().auto[modelId]) return;
      await get().cancel(modelId);
    },

    cancel: async (modelId) => {
      const id = idOf(modelId);
      if (id === null) return;
      // A cancelled download no longer takes room from another one, even
      // before its command returns.
      put({ running: without(get().running, id) });
      set({ auto: without(get().auto, id) });
      const outcome = await commands.cancelLocalModelDownload(id);
      if (outcome.status === "error") {
        console.error(
          "Couldn't cancel the local model's download:",
          outcome.error,
        );
      }
      await get().load();
    },

    remove: (modelId) => {
      const id = idOf(modelId);
      if (id === null) return Promise.resolve(false);
      const under = get().deleting[id];
      if (under) return under;
      const deleting = (async () => {
        const outcome = await commands.deleteLocalModel(id);
        const models = await readFresh();
        refreshOffer();
        const errors = without(get().errors, id);
        if (outcome.status === "error") {
          put({ models, errors: { ...errors, [id]: outcome.error } });
          return false;
        }
        put({ models, errors });
        return true;
      })().finally(() => set({ deleting: without(get().deleting, id) }));
      set({ deleting: { ...get().deleting, [id]: deleting } });
      return deleting;
    },
  };
});

/** What of the settings the offer depends on: the languages dictated in
 * and, for the prompts' language, where the local model is used and the
 * app's language. A change asks for the offer anew. */
const offerInputs = (settings: AppSettings | null | undefined): string => {
  if (!settings) return "";
  const layers = [
    settings,
    settings.default_values,
    ...(settings.profiles ?? []).map((profile) => profile.values),
  ];
  return JSON.stringify([
    settings.app_language,
    layers.map((layer) => [
      layer?.spoken_languages,
      layer?.selected_language,
      layer?.post_process_provider_id,
    ]),
  ]);
};

/** The offer of local models for this computer and the user's languages,
 * asked anew while `active` each time a place shows it and when the
 * languages change; null until the backend answered. */
export const useLocalModelOffer = (active = true): LocalModelOffer | null => {
  const offer = useLocalModelStore((s) => s.offer);
  const inputs = useSettingsStore((s) => offerInputs(s.settings));
  useEffect(() => {
    if (active) void useLocalModelStore.getState().loadOffer();
  }, [active, inputs]);
  return offer;
};

/** A model's status: the one `modelId` names (the one stored for the
 * provider `local` where it is shown), else the catalog's first, the one a
 * blank stored id stands for; null until the backend answered. */
export const useLocalModel = (
  modelId?: string | null,
): LocalModelStatus | null =>
  useLocalModelStore((s) => chosenLocalModel(s.models, modelId));

/** Every local model as the backend listed them, for a place that names
 * one by its name (`localModelName`): asked for once while `active` and
 * the store has none yet. */
export const useLocalModelList = (active = true): LocalModelStatus[] => {
  const models = useLocalModelStore((s) => s.models);
  const missing = active && models.length === 0;
  useEffect(() => {
    if (missing) void useLocalModelStore.getState().list();
  }, [missing]);
  return models;
};

/** A local model's download as a place shows it: running (with its
 * progress once one came, and whether its file is being checked). Without
 * an id, the catalog's first model's. */
export const useLocalModelDownload = (modelId?: string | null) => {
  const model = useLocalModel(modelId);
  const running = useLocalModelStore((s) =>
    model ? s.running[model.model_id] === true : false,
  );
  const id = model?.download_id ?? "";
  const progress = useModelStore((s) => s.downloadProgress[id]);
  const verifying = useModelStore((s) => id in s.verifyingModels);
  return {
    downloading: running || model?.downloading === true,
    progress,
    verifying,
  };
};
