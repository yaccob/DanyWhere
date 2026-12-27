// DanyWhere: the post-processing setup's state, shared by the page "Post
// Process", onboarding's screen and the notices' next steps (sidecar qa
// 2026-11-26_2250, 4.5): what the backend says about the setup, the answers
// being given, a sign-in through the browser while it waits, and the sample.
import { create } from "zustand";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  commands,
  events,
  type CallbackPage,
  type FailureDto,
  type PostProcessSignInFinished,
  type SampleResult,
  type SetupAnswers,
  type SetupChoice,
  type SetupStatus,
  type SignInFailure,
  type SignInIntent,
  type SignInProvider,
} from "@/bindings";
import i18n from "@/i18n";
import { oldTabTexts } from "@/lib/signInBrowserPage";
import {
  sanitize,
  suggest,
  type Machine,
  type SetupAnswers as GivenAnswers,
} from "@/lib/postProcessSetup/questions";
import { providerPages } from "@/lib/postProcessSetup/guides";
import { LOCAL_PROVIDER_ID } from "@/lib/postProcessSetup/localModel";
import {
  chosenLocalModel,
  setupLocalModel,
  suggestedLocalModel,
} from "@/lib/postProcessSetup/localModels";
import { useLocalModelStore } from "./localModelStore";
import { notify } from "./noticeStore";
import { writeEntry } from "@/components/settings/profiles/scope/profileWriter";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useSettingsStore } from "./settingsStore";
import { askBeforeReplacing } from "./workflowGuardStore";

const TEXTS = "settings.postProcessing.setup";

/** The sample's sentence in the app's language. */
const sampleText = () => i18n.t(`${TEXTS}.sample.text`);

/** What the browser shows after the sign-in's callback, and on the tab of
 * a try that is over, in the app's language. */
const callbackPage = (): CallbackPage => ({
  success: i18n.t(`${TEXTS}.signIn.browserSuccess`),
  failure: i18n.t(`${TEXTS}.signIn.browserFailure`),
  ...oldTabTexts(i18n.t, i18n.language),
});

export interface SignInState {
  provider: SignInProvider;
  /** The way it is for (`signInIntentOf`), kept for "Try again". */
  intent: SignInIntent | null;
  /** Starting: the backend opens the browser; waiting: for its callback;
   * failed: `error` says why. */
  phase: "starting" | "waiting" | "failed";
  error: SignInFailure | null;
  /** OpenRouter for someone without an account yet ("No, create one"):
   * the card shows the two steps, kept for "Try again" (sidecar qa
   * 2026-11-29_2005_auftrag-openrouter-registrierung). */
  newAccount: boolean;
  /** With `newAccount`: creating the account at OpenRouter, or allowing
   * DanyWhere once the user is back or pressed "Continue". */
  step: "account" | "allow";
}

/** A sign-in in progress: starting or waiting for the browser. A failed one
 * holds up nothing else (sidecar qa 2026-11-26_2250, D, H2). */
export const signInActive = (signIn: SignInState | null): boolean =>
  signIn !== null && signIn.phase !== "failed";

/** The sign-in without a failed one, which another answer or "Later"
 * leaves behind. */
const withoutFailed = (signIn: SignInState | null): SignInState | null =>
  signInActive(signIn) ? signIn : null;

export interface SampleState {
  phase: "running" | "done" | "failed";
  result: SampleResult | null;
  failure: FailureDto | null;
  /** When it began and when its answer came (ms since the epoch): the card
   * counts the seconds while it runs and names the time of the answer. */
  startedAt: number;
  finishedAt: number | null;
  /** Counts the samples, so each answer shows as a new one. */
  run: number;
}

interface PostProcessSetupState {
  /** The backend's status; null until it answers (or when it can't). */
  status: SetupStatus | null;
  /** The answers being given, as the settings keep them; null until they
   * are read from the settings. */
  answers: SetupAnswers | null;
  /** "Later" put the setup off. */
  skipped: boolean;
  /** The questions show although a way is set up or put off ("Answer the
   * questions again", a notice's "Set up" or "Change setup"). */
  editing: boolean;
  /** While editing: the answers of the way in use and whether it was
   * finished, which "Keep the current setup" brings back once an answer
   * was given meanwhile (sidecar qa 2026-11-26_2250, D, M6). */
  before: {
    answers: SetupAnswers | null;
    finished: boolean;
    changed: boolean;
  } | null;
  signIn: SignInState | null;
  sample: SampleState | null;
  /** "I've topped up", and OpenRouter still has the free tier. */
  notToppedUp: boolean;
  /** "I've topped up" couldn't ask OpenRouter (sidecar qa 2026-11-26_2250,
   * D, N8). */
  topUpFailure: FailureDto | null;
  /** The model on this computer is downloaded, but setting it up failed:
   * the backend's error. */
  localSetUpError: string | null;
  /** The listener of `post-process-sign-in-finished` is registered. */
  listening: boolean;

  /** Reads the answers and "Later" from the settings, once. */
  hydrate: (kept: { answers?: SetupAnswers | null; skipped?: boolean }) => void;
  /** Asks the backend for the status, and for the local model's. */
  loadStatus: () => Promise<void>;
  /** Asks the backend for the statuses and reloads the settings. */
  refresh: () => Promise<void>;
  listen: () => Promise<void>;
  /** A new answer: drops what no longer applies and keeps the answers. */
  answer: (next: GivenAnswers, machine: Machine, inert?: boolean) => void;
  /** "Later". */
  putOff: (inert?: boolean) => Promise<void>;
  openQuestions: () => void;
  /** "Keep the current setup": the questions close, and the answers of the
   * way in use come back. */
  closeQuestions: () => void;
  startSignIn: (
    provider: SignInProvider,
    intent?: SignInIntent | null,
    newAccount?: boolean,
  ) => Promise<void>;
  reopenSignIn: () => Promise<void>;
  /** DanyWhere's window is back after the browser had the focus: a new
   * account's sign-in goes on to allowing DanyWhere. */
  signInCameBack: () => void;
  cancelSignIn: () => Promise<void>;
  /** A way is set up: keeps it as finished, reloads, tries the sample. */
  finishWay: () => Promise<void>;
  runSample: () => Promise<void>;
  /** "I've topped up": OpenRouter's key info again. */
  checkTopUp: () => Promise<void>;
  /** Forgets the way in use: a sign-in, or the key of a guided way. */
  disconnect: () => Promise<void>;
  /** The model on this computer `modelId` (the one the offer suggests;
   * without an id the catalog's first): downloads it (unless it is there),
   * then sets it up as the defaults' provider with its id stored, so it
   * stays chosen whatever the offer later suggests (sidecar qa
   * 2026-12-04_1800, plan 2.6), and goes on as every way does, unless the
   * answers have moved on meanwhile. */
  setUpLocalModel: (modelId?: string) => Promise<void>;
  /** The connected card's other model on this computer: chosen for the
   * default settings, then downloaded when it is missing, as the provider's
   * menu does. Nothing else changes: a person who set post-processing to
   * never keeps that. */
  changeLocalModel: (modelId: string) => Promise<void>;
  /** Deletes a model on this computer, or its partial download: the one
   * `modelId` names (the connected card's, the one the setup uses, or one
   * in Storage), else the suggested one (the suggestion's partial
   * download). The sample goes only with the model the setup uses, the
   * error of setting it up only with the suggested model. */
  deleteLocalModel: (modelId?: string) => Promise<void>;
}

const EMPTY: SetupAnswers = {
  texts_may_go: null,
  subscription: null,
  next_step: null,
};

const save = (
  answers: SetupAnswers | null,
  finished: boolean,
  skipped: boolean,
) => commands.setPostProcessSetupAnswers(answers, finished, skipped);

/** Whether post-processing may be set up: where the default settings never
 * post-process, finishing a setup has them do it on request, and the person
 * is asked first where that replaces a workflow they changed. Asked before a
 * way begins, since a sign-in ends in the browser. */
export const mayBeSetUp = async (): Promise<boolean> =>
  (await askBeforeReplacing([{ kind: "set_up_post_processing" }])) !== null;

/** Takes a key away (`choice` with an empty one), after the question where
 * that replaces a workflow the person changed; `null`: a no. */
const removeKey = async (choice: SetupChoice) =>
  (await askBeforeReplacing([
    { kind: "apply_post_process_choice", choice },
  ])) === null
    ? null
    : commands.applyPostProcessChoice(choice);

export const usePostProcessSetupStore = create<PostProcessSetupState>()(
  (set, get) => ({
    status: null,
    answers: null,
    skipped: false,
    editing: false,
    before: null,
    signIn: null,
    sample: null,
    notToppedUp: false,
    topUpFailure: null,
    localSetUpError: null,
    listening: false,

    hydrate: (kept) => {
      if (get().answers !== null) return;
      set({
        answers: { ...EMPTY, ...(kept.answers ?? {}) },
        skipped: kept.skipped ?? false,
      });
    },

    loadStatus: async () => {
      const [status] = await Promise.all([
        readStatus(get().status),
        useLocalModelStore.getState().load(),
      ]);
      set({ status });
    },

    refresh: async () => {
      await get().loadStatus();
      await useSettingsStore.getState().refreshSettings();
    },

    listen: async () => {
      void useLocalModelStore.getState().listen();
      if (get().listening) return;
      set({ listening: true });
      await events.postProcessSignInFinished.listen(({ payload }) => {
        void signInFinished(payload);
      });
    },

    answer: (next, machine, inert = false) => {
      const answers = sanitize(next, machine);
      const before = get().before;
      set({
        answers,
        skipped: false,
        signIn: withoutFailed(get().signIn),
        before: before && { ...before, changed: true },
      });
      if (!inert) void save(answers, false, false);
    },

    putOff: async (inert = false) => {
      set({
        skipped: true,
        editing: false,
        before: null,
        signIn: withoutFailed(get().signIn),
      });
      if (!inert) await save(get().answers ?? EMPTY, false, true);
    },

    openQuestions: () => {
      const { editing, before, answers, status } = get();
      set({
        editing: true,
        skipped: false,
        signIn: withoutFailed(get().signIn),
        before:
          editing && before
            ? before
            : {
                answers,
                finished: status?.setup.finished ?? false,
                changed: false,
              },
      });
    },
    closeQuestions: () => {
      const before = get().before;
      set({ editing: false, before: null });
      if (!before?.changed) return;
      set({ answers: before.answers });
      void save(before.answers ?? EMPTY, before.finished, false);
    },

    startSignIn: async (provider, intent = null, newAccount = false) => {
      if (!(await mayBeSetUp())) return;
      const step = "account" as const;
      set({
        signIn: {
          provider,
          intent,
          phase: "starting",
          error: null,
          newAccount,
          step,
        },
      });
      const started = await commands
        .startPostProcessSignIn(provider, callbackPage(), intent)
        .catch((): { status: "error"; error: SignInFailure } => ({
          status: "error",
          error: "failed",
        }));
      const now = get().signIn;
      // Cancelled or finished meanwhile.
      if (!now || now.provider !== provider || now.phase !== "starting") return;
      set({
        signIn:
          started.status === "ok"
            ? { ...now, phase: "waiting", error: null }
            : {
                ...now,
                phase: "failed",
                error: asSignInFailure(started.error),
              },
      });
    },

    reopenSignIn: async () => {
      const signIn = get().signIn;
      if (signIn?.newAccount && signIn.step === "account") {
        set({ signIn: { ...signIn, step: "allow" } });
      }
      const reopened = await commands.reopenPostProcessSignIn();
      if (reopened.status === "error") {
        notify({
          cause: "person",
          title: i18n.t(`${TEXTS}.errors.reopen`),
          detail: reopened.error,
        });
      }
    },

    signInCameBack: () => {
      const signIn = get().signIn;
      if (
        signIn?.newAccount &&
        signIn.phase === "waiting" &&
        signIn.step === "account"
      ) {
        set({ signIn: { ...signIn, step: "allow" } });
      }
    },

    cancelSignIn: async () => {
      set({ signIn: null });
      await commands.cancelPostProcessSignIn();
    },

    finishWay: async () => {
      set({
        editing: false,
        before: null,
        skipped: false,
        notToppedUp: false,
        topUpFailure: null,
      });
      await save(get().answers ?? EMPTY, true, false);
      await get().refresh();
      await get().runSample();
    },

    runSample: async () => {
      const run = (get().sample?.run ?? 0) + 1;
      const startedAt = Date.now();
      const running = { startedAt, finishedAt: null, run };
      set({
        sample: { phase: "running", result: null, failure: null, ...running },
      });
      const outcome = await commands.runPostProcessSample(sampleText());
      const ended = { startedAt, finishedAt: Date.now(), run };
      set({
        sample:
          outcome.status === "ok"
            ? { phase: "done", result: outcome.data, failure: null, ...ended }
            : {
                phase: "failed",
                result: null,
                failure: outcome.error,
                ...ended,
              },
      });
    },

    checkTopUp: async () => {
      const outcome = await commands.refreshOpenrouterConnection();
      await get().refresh();
      set({
        notToppedUp: outcome.status === "ok" && outcome.data.free_tier,
        topUpFailure: outcome.status === "error" ? outcome.error : null,
      });
    },

    disconnect: async () => {
      const status = get().status;
      if (!status) return;
      const way = status.way;
      let failed: string | null = null;
      if (way?.kind === "chatgpt_plan" || way?.kind === "openrouter") {
        const provider = way.kind === "chatgpt_plan" ? "chatgpt" : "openrouter";
        const outcome = await commands.disconnectPostProcessSignIn(provider);
        if (outcome.status === "error") failed = outcome.error;
        // OpenAI's guidelines: a revocation it didn't confirm is said, with
        // where the access can be checked (D, Nachtrag N).
        else if (outcome.data?.revoke_confirmed === false) revokeUnconfirmed();
      } else {
        // A pasted key: an empty key removes it; the rest stays. A server
        // of one's own, Apple Intelligence and the model on this computer
        // have nothing to disconnect.
        const provider =
          way?.kind === "guided_key" ? way.provider : status.provider_id;
        if (
          !provider ||
          way?.kind === "own_server" ||
          way?.kind === "on_device" ||
          way?.kind === "local_model"
        )
          return;
        // Where post-processing is ready without the key too, the default
        // settings that never post-process then do it on request, which may
        // replace a workflow the person changed: they are asked first.
        const choice = {
          provider_id: provider,
          model: null,
          api_key: "",
          effort: null,
        };
        const removed = await removeKey(choice);
        if (removed === null) return;
        if (removed.status === "error") failed = removed.error;
      }
      if (failed !== null) {
        notify({
          cause: { app: "SettingsNotChanged" },
          title: i18n.t(`${TEXTS}.errors.disconnect`),
          detail: failed,
        });
      }
      set({ sample: null, notToppedUp: false, topUpFailure: null });
      await get().refresh();
    },

    setUpLocalModel: async (modelId) => {
      set({ localSetUpError: null });
      const local = useLocalModelStore.getState();
      const chosen = chosenLocalModel(local.models, modelId);
      if (!chosen || !(await mayBeSetUp())) return;
      if (!chosen.downloaded && !(await local.download(chosen.model_id))) {
        return;
      }
      // Another answer meanwhile: the file stays, nothing is set up.
      if (!leadsToLocalModel(get().answers)) return;
      const model = chosen.model_id;
      const applied = await commands.applyPostProcessChoice({
        provider_id: LOCAL_PROVIDER_ID,
        model,
        api_key: null,
        effort: null,
      });
      if (applied.status === "error") {
        set({ localSetUpError: applied.error });
        return;
      }
      await get().finishWay();
    },

    changeLocalModel: async (modelId) => {
      set({ localSetUpError: null });
      const stored = await writeEntry(
        DEFAULTS_SCOPE,
        "post_process_models",
        LOCAL_PROVIDER_ID,
        modelId,
      );
      if (!stored) return;
      await get().loadStatus();
      await useLocalModelStore.getState().ensureDownloaded(modelId);
    },

    deleteLocalModel: async (modelId) => {
      const before = useLocalModelStore.getState();
      const suggested = suggestedLocalModel(before.models)?.model_id;
      // The model deleted: the one named, else the suggested one (as
      // `remove` takes it).
      const deleted = modelId ?? suggested;
      // The connected card's sample and the suggestion's error belong to
      // one model each; deleting another one leaves them (karte-bericht,
      // "Offen" 3, sidecar qa 2026-12-04_1255).
      const setUpWith = setupLocalModel(get().status?.way, before.models);
      const removed = await before.remove(modelId);
      if (!removed) {
        const local = useLocalModelStore.getState();
        notify({
          cause: "person",
          title: i18n.t(`${TEXTS}.errors.deleteLocalModel`),
          detail:
            (modelId === undefined ? local.error : local.errors[modelId]) ??
            undefined,
        });
      }
      if (deleted !== undefined && deleted === setUpWith?.model_id) {
        set({ sample: null });
      }
      // The suggestion's error: the catalog's first model's, or the one
      // the offer suggests (its card's).
      if (
        deleted !== undefined &&
        (deleted === suggested || deleted === before.offer?.suggested)
      ) {
        set({ localSetUpError: null });
      }
      await get().refresh();
    },
  }),
);

/** The backend's status, or `kept` when it can't give one (D, N8). */
const readStatus = async (
  kept: SetupStatus | null,
): Promise<SetupStatus | null> => {
  try {
    return (await commands.getPostProcessSetupStatus()) ?? null;
  } catch (error) {
    console.error("Couldn't read the post-processing setup's status:", error);
    return kept;
  }
};

/** OpenAI didn't confirm revoking ChatGPT's tokens: a notice that stays in
 * the footer, with ChatGPT's settings. */
const revokeUnconfirmed = () => {
  const usage = providerPages("chatgpt").usage;
  notify({
    cause: "person",
    level: "warning",
    title: i18n.t(`${TEXTS}.connected.revokeUnconfirmed`),
    detail: i18n.t(`${TEXTS}.connected.revokeUnconfirmedDetail`),
    action: usage
      ? {
          label: i18n.t(`${TEXTS}.connected.chatgptSettings`),
          onClick: () => void openUrl(usage),
        }
      : undefined,
    key: "chatgpt-revoke-unconfirmed",
  });
};

/** Every failure code the backend sends for a sign-in; a new code doesn't
 * compile until it is listed here. */
const SIGN_IN_FAILURES: Record<SignInFailure, true> = {
  cancelled: true,
  timed_out: true,
  denied: true,
  not_eligible: true,
  no_free_model: true,
  unreachable: true,
  refused: true,
  failed: true,
};

/** Normalises a start error to a known [`SignInFailure`] code, falling back
 * to `"failed"` so an unexpected text never reaches the UI. */
const asSignInFailure = (error: unknown): SignInFailure =>
  typeof error === "string" &&
  Object.prototype.hasOwnProperty.call(SIGN_IN_FAILURES, error)
    ? (error as SignInFailure)
    : "failed";

/** How a sign-in ended, from the backend's event. */
const signInFinished = async ({
  provider,
  ok,
  error,
}: PostProcessSignInFinished) => {
  const { signIn, finishWay } = usePostProcessSetupStore.getState();
  if (!signIn || signIn.provider !== provider) return;
  if (ok) {
    usePostProcessSetupStore.setState({ signIn: null });
    await finishWay();
  } else if (error === "cancelled") {
    usePostProcessSetupStore.setState({ signIn: null });
  } else {
    usePostProcessSetupStore.setState({
      signIn: { ...signIn, phase: "failed", error },
    });
  }
};

/** Any machine: the ways through a sign-in don't depend on its memory. */
const ANY_MACHINE: Machine = {
  memoryBytes: Number.MAX_SAFE_INTEGER,
  platform: "macos",
};

/** Whether the answers lead to the model on this computer where it can
 * run. */
const leadsToLocalModel = (answers: GivenAnswers | null): boolean =>
  answers !== null &&
  suggest(answers, { ...ANY_MACHINE, localModel: null })?.kind ===
    "local_model";

/**
 * The way of the setup a sign-in is for, from the answers (sidecar qa
 * 2026-11-26_2250, D, H1 and M1): OpenRouter's free models, or OpenRouter
 * only with credit, which then sends nothing until the account has credit.
 * Null when the answers lead elsewhere, e.g. to ChatGPT, or OpenRouter was
 * chosen under "All providers …".
 */
export const signInIntentOf = (
  answers: GivenAnswers | null | undefined,
): SignInIntent | null => {
  switch (answers ? suggest(answers, ANY_MACHINE)?.kind : undefined) {
    case "openrouter_free":
      return "free";
    case "openrouter_credit":
      return "credit";
    default:
      return null;
  }
};
