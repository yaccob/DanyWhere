import type {
  AppSettings,
  ModelInfo,
  PostProcessProvider,
  WordListRecognition,
} from "../../bindings";
import { APPLE_INTELLIGENCE_PROVIDER_ID } from "../../lib/providerLocation";
import {
  serverModelInUse,
  type ServerModelSettings,
} from "../../lib/postProcessSetup/serverModel";
import { chosenProviderWithModel } from "./history/postProcessEntry";

/** What the word lists do with the speech model in effect: it takes them
 * as vocabulary; or post-processing (and the LLM check) gets them; or,
 * with nobody to post-process or check (`postProcessingGetsWordLists`),
 * they have no effect; or nothing says whether the recognition gets them
 * (a Sharplight server whose map doesn't name the model). */
export type WordListModelState =
  | "vocabulary"
  | "postProcessing"
  | "noEffect"
  | "unknown";

/** DanyWhere: the line on the word list pages about the speech model in
 * effect there: the translation key, the model's display name and what
 * the page offers with it. */
export interface WordListModelLine {
  key: string;
  model: string;
  state: WordListModelState;
}

/** The speech model as the line needs it: its display name and whether it
 * takes the word lists as vocabulary on this computer. */
export type WordListModel = Pick<ModelInfo, "supports_vocabulary"> & {
  name: string;
};

const LINE_KEYS: Record<WordListModelState, string> = {
  vocabulary: "settings.advanced.wordLists.modelUses",
  postProcessing: "settings.advanced.wordLists.modelIgnores",
  noEffect: "settings.advanced.wordLists.modelIgnoresNoPostProcess",
  unknown: "settings.advanced.wordLists.modelUnknown",
};

/** DanyWhere (user, 2026-12-22): whether the recognition of a dictation in
 * the scope gets the word lists, by the backend's answer for the way it
 * takes now (`recognition`, the command `get_word_list_recognition`: this
 * computer by the model's architecture, a Sharplight server by its map, a
 * DanyWhere server never); without an answer (not given yet, or nothing
 * transcribes a dictation now) by the model's own word here. */
const recognitionGets = (
  model: WordListModel,
  recognition: WordListRecognition | null,
): WordListRecognition["gets"] =>
  recognition?.gets ?? (model.supports_vocabulary ? "yes" : "no");

/** Whether the recognition uses the word lists, or leaves them to
 * post-processing as known terms and the LLM check, which work only with
 * someone to ask (`llmReady`, see `postProcessingGetsWordLists`); no line
 * without a model. A line that warns (they don't get there, or nobody
 * knows) only where the scope has words (`has_words`) and the backend
 * answered: the hint by what is known, never by a guess. */
export const wordListModelLine = (
  model: WordListModel | undefined,
  recognition: WordListRecognition | null,
  llmReady: boolean,
): WordListModelLine | null => {
  if (!model) return null;
  const gets = recognitionGets(model, recognition);
  if (gets !== "yes" && !recognition?.has_words) return null;
  const state: WordListModelState =
    gets === "yes"
      ? "vocabulary"
      : gets === "unknown"
        ? "unknown"
        : llmReady
          ? "postProcessing"
          : "noEffect";
  return { key: LINE_KEYS[state], model: model.name, state };
};

/** Whether the page offers the LLM check: wherever the recognition isn't
 * known to get the word lists, with words or still without. */
export const checkOffered = (
  model: WordListModel | undefined,
  recognition: WordListRecognition | null,
): boolean => !!model && recognitionGets(model, recognition) !== "yes";

/** Whether the scope's post-processing provider is ready for the word
 * lists' terms, and which it is. Whom the LLM check of the word lists
 * (`word_list_llm_check`) asks, a provider or a server, the backend's rule
 * says (`get_word_list_check_asks`, `WordListModelHint`). */
export type WordListCheckSetup =
  | { kind: "ready"; provider: PostProcessProvider }
  /** Apple Intelligence is chosen; it can't take the request. */
  | { kind: "unsupported"; provider: PostProcessProvider }
  /** No provider chosen, or none with a model. */
  | { kind: "missing" }
  /** Post-processing is set to "never": nothing goes to a provider. */
  | { kind: "never" };

type CheckSettings = Pick<
  AppSettings,
  | "post_process_provider_id"
  | "post_process_providers"
  | "post_process_models"
  | "post_process_mode"
>;

/** The provider's half of the backend's rule (`word_list_check::whom`):
 * post-processing has a provider chosen with a model set, and it isn't
 * Apple Intelligence.
 * Neither an instruction shortcut nor a prompt matters: the check is for
 * dictations that aren't post-processed. With post-processing set to
 * "never" nothing goes to a provider, the check neither (qa
 * 2026-11-26_1841, "Kleinere Folgen"); a mode not known doesn't stop it. */
export const wordListCheckSetup = (
  settings: Partial<CheckSettings> | null | undefined,
): WordListCheckSetup => {
  if (settings?.post_process_mode === "never") return { kind: "never" };
  const chosen = settings?.post_process_providers?.find(
    (p) => p.id === settings.post_process_provider_id,
  );
  if (chosen?.id === APPLE_INTELLIGENCE_PROVIDER_ID) {
    return { kind: "unsupported", provider: chosen };
  }
  const provider = chosenProviderWithModel(settings);
  return provider ? { kind: "ready", provider } : { kind: "missing" };
};

/** Whether a post-processing in a scope gets the word lists as known terms
 * (`llmReady` of `wordListModelLine`): with the scope's provider ready for
 * it, as the LLM check needs it (`wordListCheckSetup`), or (DanyWhere, user,
 * 2026-12-08) with a model of a DanyWhere server's own, which post-processes
 * for every scope without any provider and gets the terms with each
 * dictation (`serverModelInUse`; `known_terms` in the backend's
 * `actions/on_server.rs`), unless the scope's mode is "never". The LLM
 * check's switch follows the backend's rule instead
 * (`get_word_list_check_asks`), which may name a server. */
export const postProcessingGetsWordLists = (
  settings: (Partial<CheckSettings> & ServerModelSettings) | null | undefined,
): boolean =>
  wordListCheckSetup(settings).kind === "ready" ||
  (settings?.post_process_mode !== "never" &&
    serverModelInUse(settings) !== null);
