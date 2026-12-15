// DanyWhere: why this computer's speech helper gave no text, in the user's
// language (`SpeechFailure` in
// src-tauri/crates/danywhere-core/src/speech_failure.rs). The helper tried
// the GPU and the CPU by then, and nothing else here runs a speech model.
// The backend puts the failure's id in the detail of a notice about a
// transcription or a load; here it becomes what happened and what helps,
// where something does. Any other detail, a raw error, shows as before.
import type { Translate } from "./displayNames";

/** The ids the backend sends, as the keys of their texts under
 * errors.speechFailure. */
const FAILURES = new Map<string, string>([
  ["too_little_memory", "tooLittleMemory"],
  ["file_damaged", "fileDamaged"],
  ["not_this_computer", "notThisComputer"],
  ["helper_missing", "helperMissing"],
  ["speech_failed", "failed"],
]);

/** The failures whose notice has a title of its own, by their key under
 * errors.speechFailureTitles: the overlay shows a notice's title alone, so
 * what the person can do something about reads there already. */
const OWN_TITLES = new Map<string, string>([
  ["too_little_memory", "tooLittleMemory"],
  ["file_damaged", "fileDamaged"],
]);

/** Whether a notice's `detail` is the id of a speech failure. */
export const isSpeechFailure = (detail?: string | null): boolean =>
  FAILURES.has(detail ?? "");

/** The notice's own title for the failure in its `detail`, as a text key;
 * `null` keeps the notice's general title. */
export const speechFailureTitle = (detail?: string | null): string | null => {
  const own = OWN_TITLES.get(detail ?? "");
  return own ? `errors.speechFailureTitles.${own}` : null;
};

/** What happened and what helps, then `rest`, what the notice says of its
 * own (that the recording is kept). For a detail that is no speech failure
 * `rest` alone, or the detail as it is. Japanese and Chinese put no space
 * between sentences, and theirs end in "。". */
export const speechFailureExplanation = (
  t: Translate,
  detail: string | null | undefined,
  rest?: string,
): string => {
  const failure = FAILURES.get(detail ?? "");
  if (!failure) return rest ?? detail ?? "";
  const what = t(`errors.speechFailure.${failure}`);
  if (!rest) return what;
  return `${what}${what.endsWith("。") ? "" : " "}${rest}`;
};
