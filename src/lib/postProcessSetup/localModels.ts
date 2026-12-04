// DanyWhere: several local models to choose from on the same computers
// (sidecar qa 2026-12-04_1255; user, 2026-12-04). The backend lists every
// one in the catalog's order (`list_local_models`), the first marked as the
// suggested one. These decide from that list which model a place describes,
// what each is doing, and which one a download's event is about.
import type { LocalModelActivity, LocalModelStatus } from "@/bindings";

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
