// DanyWhere: several local models to choose from on the same computers
// (sidecar qa 2026-12-04_1255; user, 2026-12-04). The backend lists every
// one in the catalog's order (`list_local_models`), the first marked as the
// suggested one. These decide from that list which model a place describes,
// what each is doing, and which one a download's event is about.
import type {
  LocalModelActivity,
  LocalModelStatus,
  SetupWay,
} from "@/bindings";

const IDLE: LocalModelActivity = { state: "idle" };

/** The model the setup suggests: the one the backend marks, else the
 * first; none before the backend answered. */
export const suggestedLocalModel = (
  models: readonly LocalModelStatus[],
): LocalModelStatus | null =>
  models.find((model) => model.suggested) ?? models[0] ?? null;

/** The model a place describes: the one stored for the provider `local`
 * there (the defaults' or a profile's), else the suggested one, as the
 * backend runs it for a request (`local_llm::catalog::chosen`: also for a
 * blank id or one it doesn't know). Both compare the ids trimmed. */
export const chosenLocalModel = (
  models: readonly LocalModelStatus[],
  stored: string | null | undefined,
): LocalModelStatus | null => {
  const id = stored?.trim();
  return (
    (id ? models.find((model) => model.model_id.trim() === id) : undefined) ??
    suggestedLocalModel(models)
  );
};

/** What to call the local model `id` names where a value is summarised (a
 * profile's rows, "Default: …", History, the sample): its name, as its
 * menu shows it, else `id` as stored, for one the catalog doesn't know
 * (sidecar qa 2026-12-04_1255). A blank id is the suggested model's, as
 * the backend runs it (`post_process_setup::lacks_model`); before the list
 * is there, it stays blank. The ids compare trimmed. */
export const localModelName = (
  models:
    | readonly { model_id: string; name: string; suggested?: boolean }[]
    | null
    | undefined,
  id: string,
): string => {
  const wanted = id.trim();
  if (!wanted) {
    const suggested = models?.find((model) => model.suggested) ?? models?.[0];
    return suggested?.name ?? id;
  }
  return models?.find((model) => model.model_id.trim() === wanted)?.name ?? id;
};

/** The translation key of what the model `modelId` is good for, the line
 * its menu entry shows (user, 2026-12-04). i18next reads a dot as nesting
 * and a colon as a namespace, and an id may hold either ("nemotron-3.5-…"),
 * so the key's segment is the trimmed id in lower case with every run of
 * other characters than letters and digits as one `_`: `gemma-4-12b` →
 * `models.gemma_4_12b.description`. A model without a text of its own has
 * no such key (`localModelDescriptions.test.ts` asks for one for every
 * model of the backend's catalog). */
export const localModelDescriptionKey = (modelId: string): string =>
  `settings.postProcessing.setup.local.models.${modelId
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")}.description`;

/** Every model's activity after `local-model-activity-changed`: the one it
 * is about does what it says, every other one is idle (one server runs one
 * model at a time). */
export const withActivity = (
  models: LocalModelStatus[],
  change: { model_id: string | null; activity: LocalModelActivity },
): LocalModelStatus[] =>
  models.map((model) => ({
    ...model,
    activity: model.model_id === change.model_id ? change.activity : IDLE,
  }));

/** The model a download's event is about (`download_id`); none for a
 * speech model's download. */
export const modelOfDownload = (
  models: readonly LocalModelStatus[],
  downloadId: unknown,
): LocalModelStatus | undefined =>
  models.find((model) => model.download_id === downloadId);

/** What a layer of the settings (the defaults' or a profile's values, or
 * the values in use) says about post-processing. */
export interface PostProcessLayer {
  post_process_provider_id?: string | null;
  post_process_models?: Partial<Record<string, string>> | null;
}

/** The settings as `localModelsInUse` reads them. */
export type LayeredPostProcess = PostProcessLayer & {
  default_values?: PostProcessLayer | null;
  profiles?: readonly { values: PostProcessLayer }[] | null;
};

/** The local models some place post-processes with (review of
 * feat/more-local-models, findings 2 and 4): the defaults and every profile
 * whose provider is `local`, each with the model its stored id stands for
 * (`chosenLocalModel`, as the backend runs it). Settings from before the
 * defaults existed count the values in use instead. Like the backend's
 * `prewarm::models_in_use`, but a profile that never post-processes counts
 * too: it may again. */
export const localModelsInUse = (
  settings: LayeredPostProcess | null | undefined,
  models: readonly LocalModelStatus[],
): Set<string> => {
  const inUse = new Set<string>();
  if (!settings) return inUse;
  const layers: PostProcessLayer[] = [
    settings.default_values ?? settings,
    ...(settings.profiles ?? []).map((profile) => profile.values),
  ];
  for (const layer of layers) {
    if (layer.post_process_provider_id !== "local") continue;
    const model = chosenLocalModel(models, layer.post_process_models?.local);
    if (model) inUse.add(model.model_id);
  }
  return inUse;
};

/** Whether the values in use, the defaults or a profile post-process with
 * the provider `local` or keep an entry for it (a blank one names the
 * suggested model): a place that summarises their values may then name a
 * local model, and needs the list for its name. */
export const mentionsLocalModel = (
  settings: LayeredPostProcess | null | undefined,
): boolean => {
  if (!settings) return false;
  const layers: (PostProcessLayer | null | undefined)[] = [
    settings,
    settings.default_values,
    ...(settings.profiles ?? []).map((profile) => profile.values),
  ];
  return layers.some(
    (layer) =>
      layer?.post_process_provider_id === "local" ||
      typeof layer?.post_process_models?.local === "string",
  );
};

/** The local model the setup's way uses (the connected card's): the one its
 * way names, a blank id or one the catalog doesn't know standing for the
 * suggested one, as the backend runs it; none when the way isn't the model
 * on this computer. Deleting that model ends what the card showed of it
 * (karte-bericht, "Offen" 3, sidecar qa 2026-12-04_1255). */
export const setupLocalModel = (
  way: SetupWay | null | undefined,
  models: readonly LocalModelStatus[],
): LocalModelStatus | null =>
  way?.kind === "local_model" ? chosenLocalModel(models, way.model) : null;
