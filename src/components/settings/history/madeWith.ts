// DanyWhere: what made a version of a History entry when post-processing
// made it (user, 2026-11-29: "mit welchem Prompt das nachbearbeitet wurde,
// das irgendwo anzeigen zu können und feststellen zu können"): its prompts
// with their texts as sent, the profile, provider and model, the
// instruction it ran with, and whether it ran with the selected text. Versions made before these were recorded keep
// only the prompt's name, and the latest one Handy's column with the text
// that was sent.
import type {
  HistoryEntry,
  HistoryVersion,
  SelectionUse,
  VersionStep,
} from "@/bindings";

export interface MadeWith {
  /** The AI step that made the version. */
  step: VersionStep;
  /** Every prompt it ran with, its text as sent; empty when not recorded. */
  prompts: { name: string; text: string }[];
  /** For a version made before the prompts were recorded: the text sent
   * for it, when Handy's column still holds it for this version. */
  sentText: string | null;
  profile: { id: string; name: string } | null;
  provider: string | null;
  model: string | null;
  /** The instruction it ran with: the one spoken for the dictation, or one
   * typed in History. */
  instruction: { text: string; spoken: boolean } | null;
  /** The text selected when the dictation started, if it ran with it: as
   * context, or as the text an instruction alone reworked (user,
   * 2026-11-29); null for a step from before this was recorded. */
  selection: SelectionUse | null;
}

export type MadeWithEntry = Pick<
  HistoryEntry,
  | "versions"
  | "post_processed_text"
  | "post_process_prompt"
  | "spoken_instruction"
>;

/** The step post-processing made `version` with: its first AI step. */
export const aiStepOf = (version: HistoryVersion): VersionStep | null =>
  version.steps.find((step) => step.by === "ai") ?? null;

const filled = (text: string | null | undefined): string | null =>
  text?.trim() ? text : null;

/** The instruction `step` ran with: the text it recorded, else for a step
 * from before that the entry's spoken instruction, when the step says it
 * ran with it. */
export const instructionOf = (
  step: VersionStep,
  entry: Pick<HistoryEntry, "spoken_instruction">,
): MadeWith["instruction"] => {
  const spoken = step.spoken_instruction === true;
  const text =
    filled(step.instruction) ??
    (spoken ? filled(entry.spoken_instruction) : null);
  return text === null ? null : { text: text.trim(), spoken };
};

/** What made version `index` of `entry`, when post-processing made it. */
export const madeWithOf = (
  entry: MadeWithEntry,
  index: number,
): MadeWith | null => {
  const version = entry.versions[index];
  if (!version) return null;
  const step = aiStepOf(version);
  if (!step) return null;
  const prompts = step.prompts ?? [];
  const legacy =
    prompts.length === 0 &&
    filled(entry.post_process_prompt) !== null &&
    entry.post_processed_text?.trim() === version.text.trim();
  return {
    step,
    prompts,
    sentText: legacy ? (entry.post_process_prompt ?? null) : null,
    profile: step.profile ?? null,
    provider: filled(step.provider),
    model: filled(step.model),
    instruction: instructionOf(step, entry),
    selection: step.selection ?? null,
  };
};

/** The translation key that adds the selected text to a step's line
 * (`{{step}}` the line so far): as context, or reworked by an instruction
 * alone; null for a step without it. */
export const selectionPhraseKey = (
  selection: SelectionUse | null | undefined,
): string | null =>
  selection === "context"
    ? "settings.history.madeWith.withSelection"
    : selection === "rework"
      ? "settings.history.madeWith.reworkedSelection"
      : null;

/** Whether any AI step of `version` ran with an instruction, spoken or
 * typed: its chip then shows a speech bubble (user, 2026-11-29). */
export const ranWithInstruction = (version: HistoryVersion): boolean =>
  version.steps.some(
    (step) =>
      step.by === "ai" &&
      (step.spoken_instruction === true || filled(step.instruction) !== null),
  );
