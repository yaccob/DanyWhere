// The questions that set up post-processing, as pure logic: the user's
// answers (and this computer) in, the next question and a suggested way out.
// No texts here; the page turns ids and ways into words.
//
// 1. "Where may your texts go?"
// 2. "Do you already have one of these subscriptions?" (not after "nowhere")
// 3. "How should it go on?" (only after "not kept" and no subscription)
//
// No provider is preferred: subscriptions are listed alphabetically, and the
// local model comes last in every choice and only on a computer with 16 GB.

import type {
  LocalModelUnavailable,
  NextStep,
  SetupAnswers as KeptAnswers,
  Subscription,
  TextsMayGo,
} from "@/bindings";

// The answers' ids are the backend's (`post_process_setup.rs`), so a new one
// there fails here until the questions know it.
/** `TextsMayGo`: answer to question 1. `Subscription`: answer to question 2;
 * each id stands for the plans that include use in other apps. `NextStep`:
 * answer to question 3. */
export type { NextStep, Subscription, TextsMayGo };

/** The answers as given so far: a field may be missing or `null` while its
 * question is unanswered. */
export type SetupAnswers = Partial<KeptAnswers>;

export interface Machine {
  memoryBytes: number;
  platform: "macos" | "windows" | "linux";
  /** Why DanyWhere's own model can't run here, as the backend says
   * (`LocalModelStatus.unavailable`); null: it can. Missing while the
   * backend hasn't said, which counts as "not on this platform": nothing is
   * offered for download that might not run. */
  localModel?: LocalModelUnavailable | null;
}

/** The providers a guided key sets up (ids of the post-processing providers). */
export type GuidedKeyProvider =
  | "anthropic"
  | "gemini"
  | "huggingface"
  | "ollama_cloud"
  | "groq";

export type Way =
  | { kind: "openrouter_free" }
  | { kind: "openrouter_credit" }
  /** `dataNotDescribed`: the texts mustn't be kept, and OpenAI doesn't describe how it treats requests paid by the plan. */
  | { kind: "chatgpt_plan"; dataNotDescribed: boolean }
  | { kind: "guided_key"; provider: GuidedKeyProvider }
  /** DanyWhere's own model on this computer. `unavailable` is null where it
   * can run (the card downloads and sets it up); "not_this_platform": none
   * here (Intel Macs); "no_helper": this build has none (a development
   * build). Both offer a server of one's own. */
  | {
      kind: "local_model";
      unavailable: Exclude<
        LocalModelUnavailable,
        "too_little_memory" | "does_not_fit" | "processor_too_old"
      > | null;
    }
  /** "Nowhere" on a computer with too little memory for the local model;
   * `doesNotFit`: the Sharplight helper planned that it doesn't fit the
   * memory and graphics memory (Windows, Linux); `processorTooOld`: an
   * x86_64 processor without AVX2, which the helper is built for. */
  | {
      kind: "nowhere_unavailable";
      doesNotFit?: true;
      processorTooOld?: true;
    };

/** The local model is offered from this much memory as the system reports
 * it: a computer with 16 GB. macOS reports the memory built in; Linux
 * (`MemTotal`) and Windows (`GlobalMemoryStatusEx`) report what's left after
 * the firmware and graphics take theirs, about 15.3 to 15.8 GiB there. The
 * backend's limit is the same (`min_memory_bytes` of the model in
 * `local_llm/catalog.rs`). */
export const LOCAL_MODEL_MIN_BYTES = 15 * 1024 ** 3;

const TEXTS_MAY_GO: readonly TextsMayGo[] = [
  "free_services",
  "not_kept",
  "nowhere",
];
const NEXT_STEPS: readonly NextStep[] = ["credit", "groq", "this_computer"];

/**
 * Subscriptions that pay for requests from other apps, alphabetically by
 * provider, each with the plans that count; "none" last. Plan names are
 * product names and aren't translated.
 */
const SUBSCRIPTION_OPTIONS: ReadonlyArray<{
  id: Subscription;
  plans: readonly string[];
}> = [
  {
    id: "chatgpt",
    plans: ["ChatGPT Go", "ChatGPT Plus", "ChatGPT Pro", "ChatGPT Business"],
  },
  { id: "claude", plans: ["Claude Max", "Claude Ultra", "Claude Team"] },
  { id: "google", plans: ["Google AI Pro", "Google AI Ultra"] },
  { id: "huggingface", plans: ["Hugging Face PRO"] },
  { id: "ollama", plans: ["Ollama Pro", "Ollama Max"] },
  { id: "none", plans: [] },
];
const SUBSCRIPTIONS: readonly Subscription[] = SUBSCRIPTION_OPTIONS.map(
  (option) => option.id,
);

/** The subscriptions whose way is a key to paste, with the provider it sets up. */
const GUIDED_KEY: Record<
  Exclude<Subscription, "chatgpt" | "none">,
  GuidedKeyProvider
> = {
  claude: "anthropic",
  google: "gemini",
  // A token with "Make calls to Inference Providers"; signing in comes later.
  huggingface: "huggingface",
  ollama: "ollama_cloud",
};

function oneOf<T extends string>(
  value: unknown,
  allowed: readonly T[],
): T | null {
  return typeof value === "string" &&
    (allowed as readonly string[]).includes(value)
    ? (value as T)
    : null;
}

/** Enough memory for the local model, by the memory reported and by the
 * backend's own check (its memory limit, and on Windows and Linux the
 * Sharplight helper's plan). */
function localModelFits(m: Machine): boolean {
  return (
    m.memoryBytes >= LOCAL_MODEL_MIN_BYTES &&
    m.localModel !== "too_little_memory" &&
    m.localModel !== "does_not_fit" &&
    m.localModel !== "processor_too_old"
  );
}

/** "Nowhere" where the local model doesn't fit, saying why when the
 * Sharplight helper planned it. */
function nowhereUnavailable(m: Machine): Way {
  if (m.localModel === "does_not_fit") {
    return { kind: "nowhere_unavailable", doesNotFit: true };
  }
  if (m.localModel === "processor_too_old") {
    return { kind: "nowhere_unavailable", processorTooOld: true };
  }
  return { kind: "nowhere_unavailable" };
}

/** The local model's way: itself where it can run, else why not. */
function localModelWay(m: Machine): Way {
  switch (m.localModel) {
    case null:
      return { kind: "local_model", unavailable: null };
    case "no_helper":
      return { kind: "local_model", unavailable: "no_helper" };
    case "too_little_memory":
    case "does_not_fit":
    case "processor_too_old":
      return nowhereUnavailable(m);
    default:
      // Not this platform, or not told yet.
      return { kind: "local_model", unavailable: "not_this_platform" };
  }
}

function clean(a: SetupAnswers, m?: Machine): KeptAnswers {
  const textsMayGo = oneOf(a.texts_may_go, TEXTS_MAY_GO);
  const subscription =
    textsMayGo === "free_services" || textsMayGo === "not_kept"
      ? oneOf(a.subscription, SUBSCRIPTIONS)
      : null;
  let nextStep =
    textsMayGo === "not_kept" && subscription === "none"
      ? oneOf(a.next_step, NEXT_STEPS)
      : null;
  // Greyed out on this computer, so it can't stay chosen.
  if (nextStep === "this_computer" && m !== undefined && !localModelFits(m)) {
    nextStep = null;
  }
  return { texts_may_go: textsMayGo, subscription, next_step: nextStep };
}

/**
 * Drops the answers that no longer apply after an earlier one changed, and
 * unknown values. Every field comes back, `null` where unanswered. With `m`,
 * "this computer" is dropped where the local model doesn't fit.
 */
export function sanitize(a: SetupAnswers, m?: Machine): KeptAnswers {
  return clean(a, m);
}

/** The question to ask next, or `null` once the answers lead to a way. */
export function nextQuestion(a: SetupAnswers, m?: Machine): 1 | 2 | 3 | null {
  const s = clean(a, m);
  if (s.texts_may_go === null) return 1;
  if (s.texts_may_go === "nowhere") return null;
  if (s.subscription === null) return 2;
  if (
    s.texts_may_go === "not_kept" &&
    s.subscription === "none" &&
    s.next_step === null
  ) {
    return 3;
  }
  return null;
}

/** The way the answers lead to on this computer, or `null` while a question is open. */
export function suggest(a: SetupAnswers, m: Machine): Way | null {
  const s = clean(a, m);
  const localModel = localModelWay(m);
  if (s.texts_may_go === "nowhere") {
    return localModelFits(m) ? localModel : nowhereUnavailable(m);
  }
  if (s.texts_may_go === null || s.subscription === null) return null;
  if (s.subscription === "chatgpt") {
    return {
      kind: "chatgpt_plan",
      dataNotDescribed: s.texts_may_go === "not_kept",
    };
  }
  if (s.subscription !== "none") {
    return { kind: "guided_key", provider: GUIDED_KEY[s.subscription] };
  }
  if (s.texts_may_go === "free_services") return { kind: "openrouter_free" };
  switch (s.next_step) {
    case "credit":
      return { kind: "openrouter_credit" };
    case "groq":
      return { kind: "guided_key", provider: "groq" };
    case "this_computer":
      return localModel;
    default:
      return null;
  }
}

/** The choices of question 2: alphabetically by provider, "none" last. */
export function subscriptionOptions(): { id: Subscription; plans: string[] }[] {
  return SUBSCRIPTION_OPTIONS.map((option) => ({
    id: option.id,
    plans: [...option.plans],
  }));
}

/** The choices of question 3; "this computer" last, greyed out below 16 GiB. */
export function nextStepOptions(
  m: Machine,
): { id: NextStep; disabled: boolean; reason?: "memory" }[] {
  return [
    { id: "credit", disabled: false },
    { id: "groq", disabled: false },
    localModelFits(m)
      ? { id: "this_computer", disabled: false }
      : { id: "this_computer", disabled: true, reason: "memory" },
  ];
}
