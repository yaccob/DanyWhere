import type { ModelNote } from "@/bindings";

/** The text of what there is to say of a model on this computer
 * (`danywhere_core::model_note`). */
export const MODEL_NOTE_TEXT: Record<ModelNote, string> = {
  file_unreadable: "settings.models.notes.fileUnreadable",
  preparing_for_gpu: "settings.models.notes.preparingForGpu",
  slow_without_gpu: "settings.models.notes.slowWithoutGpu",
};
