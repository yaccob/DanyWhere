// DanyWhere: how History names one step that made a version, with its time:
// "Transcribed with Whisper Large v3 Turbo, 04:53", "Post-processed with
// “Grammar” + spoken instruction + selected text, …", "Edited by you, …".
// The chips' tooltips of the version track and the line of an entry with
// one version (V1 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md) both say it this way.
import type { HistoryEntry } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import type { Translate } from "@/lib/displayNames";
import { formatDateTime } from "@/utils/dateFormat";
import { placedStep } from "./computePlace";
import { timeOfDay } from "./historyDays";
import { instructionOf, selectionPhraseKey } from "./madeWith";
import {
  describeStep,
  ranWithSpokenInstruction,
  stepSeconds,
} from "./versions";

const KEYS = "settings.history.versions";

/** `spoken_instruction` names the instruction of a step from before the
 * step kept its text. */
export type StepLineEntry = Pick<HistoryEntry, "versions" | "timestamp"> &
  Partial<Pick<HistoryEntry, "spoken_instruction">>;

export interface StepLineWords {
  t: Translate;
  /** A speech model's name by its id (`modelName`). */
  speechModel: (id: string) => string;
  /** A step's time, in seconds, as the line shows it. */
  time: (seconds: number) => string;
}

/** Step `stepIndex` of version `index` of `entry`, named with its time
 * when known; empty for a step the entry doesn't have. */
export const stepLine = (
  entry: StepLineEntry,
  index: number,
  stepIndex: number,
  { t, speechModel, time }: StepLineWords,
): string => {
  const step = entry.versions[index]?.steps[stepIndex];
  if (!step) return "";
  const { key, prompt, model } = describeStep(step);
  const made = t(`${KEYS}.step.${key}`, {
    prompt,
    model: model === null ? null : speechModel(model),
  });
  // DanyWhere: "… + spoken instruction" (F6), "… + your instruction" for
  // one typed in History; then the selected text it ran with.
  const instruction = step.by === "ai" ? instructionOf(step, entry) : null;
  const instructed = ranWithSpokenInstruction(step)
    ? t(`${KEYS}.step.withSpokenInstruction`, { step: made })
    : instruction
      ? t("settings.history.madeWith.withTypedInstruction", { step: made })
      : made;
  const selectionKey =
    step.by === "ai" ? selectionPhraseKey(step.selection) : null;
  const ranWith = selectionKey
    ? t(selectionKey, { step: instructed })
    : instructed;
  // DanyWhere: a transcription made while a DanyWhere server was set says
  // where it was computed ("… on the server …", "… on this computer,
  // because …"), and a post-processing what the server had to do with it
  // ("… on the server …", "… through the server …", "… by the profile's
  // provider, because …"; user, 2026-12-08, "63: a"). It comes last, after
  // what the step ran with: its reason ends the sentence. Any other step is
  // named as before.
  const name = placedStep(t, ranWith, step);
  const seconds = stepSeconds(entry, index, stepIndex);
  // DanyWhere: in a sentence written from right to left the time is a run
  // of its own; after a Latin name (the model's, a prompt's) it was drawn
  // before the name.
  return seconds === null
    ? name
    : t(`${KEYS}.step.withTime`, {
        step: name,
        time: ownRunIn(name, time(seconds)),
      });
};

/** A step's full date and time, as the chips' tooltips show it. */
export const fullTime =
  (language: string) =>
  (seconds: number): string =>
    formatDateTime(String(seconds), language);

/** A step's time of day when it was made on the day of the entry, which
 * the day's heading names; else its full date and time. */
export const timeOnEntryDay =
  (entry: Pick<HistoryEntry, "timestamp">, language: string) =>
  (seconds: number): string => {
    const day = (at: number) => new Date(at * 1000).toDateString();
    return day(seconds) === day(entry.timestamp)
      ? timeOfDay(seconds, language)
      : formatDateTime(String(seconds), language);
  };
