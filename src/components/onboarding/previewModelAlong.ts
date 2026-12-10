import { commands } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";

/**
 * DanyWhere: the live preview beside any speech model is on out of the box
 * (the user, 2026-12-10). Wherever it can run on this computer and only its
 * model is missing, the setup downloads that model too, so the first
 * dictation already shows its words. The backend decides: it says why the
 * preview shows no words for `languages`, computer and build first, then the
 * language, then the missing model; only the last starts a download. Called
 * once the chosen model is on disk, so the two downloads don't share the line.
 */
export const downloadPreviewModelAlong = async (
  languages: string[],
): Promise<void> => {
  const reason = await commands
    .getLivePreviewUnavailable("auto", languages)
    .catch(() => null);
  if (reason !== "no_model") return;
  const id = await commands.getLivePreviewModelId().catch(() => "");
  if (!id) return;
  const models = useModelStore.getState();
  const info = models.models.find((m) => m.id === id);
  if (!info || info.is_downloaded || models.downloadingModels[id]) return;
  void models.downloadModel(id);
};
