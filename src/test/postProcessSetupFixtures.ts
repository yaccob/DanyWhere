// DanyWhere: building blocks for the tests of the post-processing setup
// (sidecar qa 2026-11-26_2250, strand U): what the backend says about the
// setup, the answers it keeps, the pages a click opened in the browser, and
// a system that asks for less motion.
import type {
  AppSettings,
  LocalModelOffer,
  LocalModelStatus,
  OfferedLanguage,
  OfferedModel,
  PostProcessProvider,
  Recipient,
  TextTo,
  SetupAnswers,
  SetupStatus,
} from "@/bindings";
import type { SetupAnswers as GivenAnswers } from "@/lib/postProcessSetup/questions";
import { callsOf, mockCommand, ok } from "./bindings-mock";
import { ipcCalls } from "./tauri-mock";
import { settingsWith, type SettingsSpec } from "./fixtures";

export const GiB = 1024 ** 3;

/** The backend's status of a setup that isn't done: no provider is ready. */
export const notReady = (status: Partial<SetupStatus> = {}): SetupStatus => ({
  readiness: "key",
  provider_id: "openai",
  model: null,
  way: null,
  memory_bytes: 32 * GiB,
  setup: { answers: null, finished: false, skipped: false },
  ...status,
});

/** The backend's status once a way is set up. */
export const ready = (status: Partial<SetupStatus> = {}): SetupStatus => ({
  readiness: "ready",
  provider_id: "openrouter",
  model: "nvidia/nemotron-3.5-super-vl:free",
  way: { kind: "openrouter", free_tier: true, limit_usd: 10 },
  memory_bytes: 32 * GiB,
  setup: { answers: null, finished: true, skipped: false },
  ...status,
});

/** `get_post_process_setup_status` answers `status`, or what `status()`
 * gives at the time of the call, so a test can change it. */
export const answerStatus = (status: SetupStatus | (() => SetupStatus)) =>
  mockCommand("getPostProcessSetupStatus", async () =>
    typeof status === "function" ? status() : status,
  );

/** A model on this computer as the backend describes it
 * (`list_local_models`): by default the suggested one, on a Mac where
 * it can run, not downloaded, 61 GB free. */
export const localModel = (
  status: Partial<LocalModelStatus> = {},
): LocalModelStatus => ({
  model_id: "gemma-4-12b",
  name: "Gemma 4 12B",
  size_bytes: 6_975_879_296,
  suggested: true,
  downloaded: false,
  partial_bytes: 0,
  downloading: false,
  download_id: LOCAL_DOWNLOAD_ID,
  unavailable: null,
  free_disk_bytes: 61 * GiB,
  activity: { state: "idle" },
  ...status,
});

/** The id the local model's download reports under. */
export const LOCAL_DOWNLOAD_ID = "local-llm:gemma-4-12b";

/** A smaller local model besides the suggested one (3.0 GB), for choosing
 * among several; test data only, the catalog's own entries come later. */
export const smallModel = (
  status: Partial<LocalModelStatus> = {},
): LocalModelStatus =>
  localModel({
    model_id: "gemma-4-4b",
    name: "Gemma 4 4B",
    size_bytes: 3 * GiB,
    suggested: false,
    download_id: "local-llm:gemma-4-4b",
    ...status,
  });

/** A larger local model besides the suggested one (8.5 GB); test data. */
export const largeModel = (
  status: Partial<LocalModelStatus> = {},
): LocalModelStatus =>
  localModel({
    model_id: "qwen-3-14b",
    name: "Qwen 3 14B",
    size_bytes: 8.5 * GiB,
    suggested: false,
    download_id: "local-llm:qwen-3-14b",
    ...status,
  });

/** The catalog's second model, Gemma 4 E4B (4.8 GB). */
export const e4bModel = (
  status: Partial<LocalModelStatus> = {},
): LocalModelStatus =>
  localModel({
    model_id: "gemma-4-e4b",
    name: "Gemma 4 E4B",
    size_bytes: 5_154_941_280,
    suggested: false,
    download_id: "local-llm:gemma-4-e4b",
    ...status,
  });

/** The catalog's third model, Gemma 4 26B-A4B on this computer (13 GB),
 * offered only where it fits on the graphics. */
export const gemma26bModel = (
  status: Partial<LocalModelStatus> = {},
): LocalModelStatus =>
  localModel({
    model_id: "gemma-4-26b-a4b-local",
    name: "Gemma 4 26B-A4B",
    size_bytes: 14_439_363_584,
    suggested: false,
    download_id: "local-llm:gemma-4-26b-a4b-local",
    ...status,
  });

/** How Gemma 4 26B-A4B is judged in `language`: nobody measured it. */
export const unmeasuredLanguage = (language: string): OfferedLanguage => ({
  language,
  instructions: null,
  cleanup: null,
  seconds: null,
  level: null,
  cleans_up: false,
  measured: false,
  own_numbers: false,
  replaced_by: null,
});

/** How a model did in one language (`get_local_model_offer`): measured,
 * with `instructions` as the share of spoken instructions followed and
 * the level the backend gives it (from 0.7 well, from 0.5 partly). */
export const offeredLanguage = (
  language: string,
  instructions: number,
  more: Partial<OfferedLanguage> = {},
): OfferedLanguage => ({
  language,
  instructions,
  cleanup: 1,
  seconds: 1.9,
  level:
    instructions >= 0.7 ? "well" : instructions >= 0.5 ? "partly" : "hardly",
  cleans_up: true,
  measured: true,
  own_numbers: true,
  replaced_by: null,
  ...more,
});

/** A model of the offer: on the graphics, suitable, with its languages. */
export const offeredModel = (
  modelId: string,
  languages: OfferedLanguage[] = [],
  more: Partial<OfferedModel> = {},
): OfferedModel => ({
  model_id: modelId,
  rank: 1,
  fit: "gpu",
  fits: true,
  offered: true,
  suitable: true,
  languages,
  shortage: null,
  ...more,
});

/** The offer the backend would give for `models` without Sharplight's word
 * and without numbers: each fits unless its status says too little memory,
 * the flagged default suggested where it fits. Every `answerLocalModels`
 * answers it, so tests about other things see the setup as before. */
export const offerFor = (models: LocalModelStatus[]): LocalModelOffer => {
  const entries = models.map(
    (model, index): OfferedModel =>
      offeredModel(model.model_id, [], {
        rank: index + 1,
        fit:
          model.unavailable === "too_little_memory"
            ? "too_little_memory"
            : "unknown",
        fits: model.unavailable !== "too_little_memory",
      }),
  );
  const fitting = entries.filter((entry) => entry.fits);
  const flagged =
    models.find((model) => model.suggested)?.model_id ?? models[0]?.model_id;
  return {
    models: entries,
    suggested:
      fitting.find((entry) => entry.model_id === flagged)?.model_id ??
      fitting[0]?.model_id ??
      null,
    default_model: flagged ?? "",
    user_languages: [],
    prompt_languages: ["en"],
  };
};

/** `get_local_model_offer` answers `offer`, or what `offer()` gives at the
 * time of the call; after `answerLocalModels`, which answers `offerFor`. */
export const answerOffer = (offer: LocalModelOffer | (() => LocalModelOffer)) =>
  mockCommand("getLocalModelOffer", async () =>
    typeof offer === "function" ? offer() : offer,
  );

/** An offer of `models`, best first, the first that fits and is suitable
 * suggested; `default_model` the catalog's first, Gemma 4 12B. */
export const offerOf = (
  models: OfferedModel[],
  userLanguages: string[] = ["de"],
): LocalModelOffer => ({
  models: models.map((model, index) => ({ ...model, rank: index + 1 })),
  suggested:
    models.find((model) => model.fits && model.suitable)?.model_id ?? null,
  default_model: "gemma-4-12b",
  user_languages: userLanguages,
  prompt_languages: ["en"],
});

/** `list_local_models` answers `models` in the catalog's order, as
 * `models()` gives them at the time of the call; `get_local_model_offer`
 * the offer without numbers (`offerFor`). */
export const answerLocalModels = (
  models: LocalModelStatus[] | (() => LocalModelStatus[]),
) => {
  const now = () => (typeof models === "function" ? models() : models);
  mockCommand("listLocalModels", async () => now());
  mockCommand("getLocalModelOffer", async () => offerFor(now()));
};

/** One local model, as the catalog has it today: `status`, or what
 * `status()` gives at the time of the call. */
export const answerLocalModel = (
  status: LocalModelStatus | (() => LocalModelStatus),
) =>
  answerLocalModels(() => [typeof status === "function" ? status() : status]);

/** The backend's status once the model on this computer is set up. */
export const readyLocal = (status: Partial<SetupStatus> = {}): SetupStatus =>
  ready({
    provider_id: "local",
    model: "gemma-4-12b",
    way: { kind: "local_model", model: "gemma-4-12b" },
    ...status,
  });

/** The providers of the defaults as the backend lists them. */
export const PROVIDERS: PostProcessProvider[] = [
  { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
  {
    id: "openrouter",
    label: "OpenRouter",
    base_url: "https://openrouter.ai/api/v1",
  },
  {
    id: "anthropic",
    label: "Anthropic",
    base_url: "https://api.anthropic.com/v1",
    api_format: "anthropic",
  },
  { id: "groq", label: "Groq", base_url: "https://api.groq.com/openai/v1" },
  {
    id: "chatgpt",
    label: "ChatGPT",
    base_url: "https://api.openai.com/v1",
  },
  {
    id: "gemini",
    label: "Google Gemini",
    base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
  },
  {
    id: "huggingface",
    label: "Hugging Face",
    base_url: "https://router.huggingface.co/v1",
  },
  {
    id: "ollama_cloud",
    label: "Ollama Cloud",
    base_url: "https://ollama.com/v1",
  },
  {
    id: "custom",
    label: "Custom",
    base_url: "http://localhost:11434/v1",
    allow_base_url_edit: true,
  },
  {
    id: "local",
    label: "DanyWhere (local)",
    base_url: "http://127.0.0.1:0/v1",
  },
];

/** Settings with the providers above, and the setup's answers as kept:
 * every field, `null` where unanswered, as the backend writes them. */
export const setupSettings = (
  answers: GivenAnswers | null = null,
  spec: SettingsSpec = {},
  kept: { finished?: boolean; skipped?: boolean } = {},
): AppSettings =>
  settingsWith({
    ...spec,
    defaults: { post_process_providers: PROVIDERS, ...spec.defaults },
    app: {
      ...spec.app,
      post_process_setup: {
        answers: answers && {
          texts_may_go: null,
          subscription: null,
          next_step: null,
          ...answers,
        },
        finished: kept.finished ?? false,
        skipped: kept.skipped ?? false,
      },
    },
  });

/** The answers of the last `set_post_process_setup_answers`, with its two
 * flags, or null when none was sent. */
export const lastAnswers = (): {
  answers: SetupAnswers | null;
  finished: boolean;
  skipped: boolean;
} | null => {
  const calls = callsOf("setPostProcessSetupAnswers");
  const last = calls[calls.length - 1];
  return last
    ? { answers: last[0], finished: last[1], skipped: last[2] }
    : null;
};

/** A command's failure as the backend sends it (`FailureDto`): the reason
 * and, as its detail, the notice's JSON object with the reason and `fields`
 * (`providerId`, `provider`, `status`, `seconds`, `error` …), as
 * `PostProcessFailure::notice_detail` writes it. */
export const failed = (
  reason: string,
  fields: Record<string, string | number> = {},
) => ({
  status: "error" as const,
  error: { reason, detail: JSON.stringify({ reason, ...fields }) },
});

/** The pages a click opened in the browser, in order. */
export const openedUrls = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

/** What the browser says on the tab of a sign-in try that is over. */
export const OLD_TABS = {
  replaced: "This page belongs to an earlier try. Go on in the newer tab.",
  signed_in: "This sign-in is done. You can close this window.",
  ended: "This sign-in has ended. Start it again in DanyWhere.",
  language: "en",
  rtl: false,
};

/** The same in German. */
export const OLD_TABS_DE = {
  replaced:
    "Diese Seite gehört zu einem früheren Versuch. Mach im neueren Tab weiter.",
  signed_in:
    "Diese Anmeldung ist erledigt. Du kannst dieses Fenster schließen.",
  ended: "Diese Anmeldung ist beendet. Starte sie in DanyWhere neu.",
  language: "de",
  rtl: false,
};

/** The texts the browser shows after the sign-in's callback, in English. */
export const BROWSER_PAGE = {
  success: "Done. You can close this window and go back to DanyWhere.",
  failure: "That didn't work. Go back to DanyWhere and try again.",
  ...OLD_TABS,
};

/** The same in German. */
export const BROWSER_PAGE_DE = {
  success:
    "Fertig. Du kannst dieses Fenster schließen und zu DanyWhere zurückkehren.",
  failure:
    "Das hat nicht geklappt. Geh zurück zu DanyWhere und versuch es noch einmal.",
  ...OLD_TABS_DE,
};

/** Starting a sign-in works and gives this page. */
export const signInStarts = () =>
  mockCommand("startPostProcessSignIn", async (provider) =>
    ok({ auth_url: `https://${provider}.example/auth` }),
  );

/** The system asks for less motion until the next reset (`matchMedia`). */
export const askForLessMotion = (): (() => void) => {
  const original = window.matchMedia;
  window.matchMedia = ((query: string) => ({
    matches: query.includes("prefers-reduced-motion"),
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
  return () => {
    window.matchMedia = original;
  };
};

/** `get_post_process_goes` answers as the backend's list does for the
 * providers of these tests (`danywhere_core::words_go`), without a server:
 * a company's seat, OpenRouter passing on, the local model and Apple
 * Intelligence keeping the text here. */
export const answerRecipients = () =>
  mockCommand("getPostProcessGoes", async (_scope, id: string) => ({
    to: recipientOf(id),
    fallback: null,
    not_now: null,
  }));

const recipientOf = (id: string): TextTo | null => {
  const recipient = providerRecipientOf(id);
  return recipient && { kind: "provider", provider: recipient };
};

const providerRecipientOf = (id: string): Recipient | null => {
  {
    const country = (name: string, code: string): Recipient => ({
      kind: "provider",
      id,
      name,
      seat: { kind: "country", code },
    });
    switch (id) {
      case "openai":
        return country("OpenAI", "US");
      case "anthropic":
        return country("Anthropic", "US");
      case "groq":
        return country("Groq", "US");
      case "openrouter":
        return {
          kind: "provider",
          id,
          name: "OpenRouter",
          seat: { kind: "passes_on" },
        } satisfies Recipient;
      default:
        return null;
    }
  }
};
