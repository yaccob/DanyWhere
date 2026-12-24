// DanyWhere: the onboarding with DanyWhere's server (sidecar
// qa/2026-12-11_1340_onboarding-mit-server-skizze.md; the user's answers
// 229 a, 230 b, 231 b, 232 and 233 a). After the languages a new step asks
// where speech should become text: on DanyWhere's server or on this
// computer. The server's way signs in instead of downloading a model, says
// what to do while the person isn't let in yet, goes on by itself once he
// is and then picks the server's model for his languages; this computer's
// way stays as it was.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, screen, waitFor } from "@testing-library/react";
import type {
  AppSettings,
  ModelInfo,
  PreviewUnavailable,
  ServerKind,
  ServerSignInState,
  RightPackage,
  ServerState,
  SpeechHere,
  SpeechModelMap,
} from "@/bindings";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore, type OnboardingStep } from "./onboardingStore";
import type { Way } from "./serverWay";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, raisedNotices, renderPage } from "@/test/render";
import { ipcCalls, mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { switchTestLanguage } from "@/test/i18n";
import { useModelStore } from "@/stores/modelStore";
import {
  answerLocalModel,
  answerStatus,
  lastAnswers,
  localModel as localModelStatus,
  notReady,
} from "@/test/postProcessSetupFixtures";
import { expectSame } from "@/test/same";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const PARAKEET = "parakeet-ultra";
const TURBO = "whisper-large-v3-turbo";
const QWEN = "Qwen3-ASR-1.7B";
const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";
const CONSOLE = "https://account.danywhere.net";
const EMAIL = "anna@example.com";

const parakeet = () =>
  modelInfo(PARAKEET, "Parakeet Ultra", {
    source: {
      HuggingFace: {
        repo_id: "handy-computer/parakeet-ultra-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
  });
const turbo = () =>
  modelInfo(TURBO, "Whisper Large v3 Turbo", {
    source: {
      HuggingFace: {
        repo_id: "handy-computer/whisper-large-v3-turbo-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
  });

// The texts of the sketch.
const WHERE_TITLE = "Where should your speech become text?";
const WHERE_SUB = "Pick one now. You can switch any time in Settings.";
const ON_SERVER = "On DanyWhere's server";
const ON_COMPUTER = "On this computer";
const RECOMMENDED = "Recommended for this computer";
const SERVER_LINE =
  "Nothing to download. Your recordings go to DanyWhere's server, which sends the text back.";
const WHO_GETS_IN =
  "Sign in with Google. With an invitation you're in right away; without one, we have to let you in first.";
const STAYS = "Your recordings stay on this computer.";
const NO_LIVE = "No live words on this computer";
const NO_JAPANESE = "DanyWhere's server doesn't write Japanese yet.";
/** The toast when the backend couldn't choose the server's model. */
const MODEL_NOT_CHOSEN = "Couldn't Choose the Server's Speech Model";
const SIGN_IN_TITLE = "Sign in to DanyWhere's server";
const SIGN_IN_FIRST = "Sign in first";
const WITH_GOOGLE = "Sign in with Google";
const ALMOST = "Almost there";
const LET_IN_FIRST = "We have to let this account in first.";
const INVITED =
  "Invited? Then sign out above and use the Google account your invitation is for.";
const ONCE_AT =
  "Sign in once at account.danywhere.net with the same Google account, so we can see you.";
const OPEN_SITE = "Open account.danywhere.net";
const WAIT_FOR_US =
  "Wait for us. DanyWhere checks every minute and goes on by itself.";
const USE_COMPUTER = "Use this computer instead";
const CONTINUE_MEANWHILE = "Continue meanwhile";
const YOU_RE_IN = "You're in";
const IN_LINE =
  "DanyWhere's server writes your text and shows the words while you talk.";
const SERVER_READY = "DanyWhere's server is ready";
const WAITING_FOR_APPROVAL = "Waiting for approval";
const NOT_LET_IN = "DanyWhere's server doesn't let you in yet.";
const WAITING_FOR_BROWSER = "Waiting for the browser …";
// 172 a: why this computer runs no speech models.
const INTEL_MAC =
  "DanyWhere's speech models don't run on a Mac with an Intel processor.";
const WITHOUT_AVX2 =
  "DanyWhere's speech models need a processor with AVX2, which this computer lacks.";

const LOCAL_PROVIDER = {
  id: "local",
  label: "DanyWhere (local)",
  base_url: "http://127.0.0.1/v1",
};

const signedOut = (): ServerSignInState => ({
  providers: [{ id: "google", name: "Google" }],
  account: null,
  in_progress: null,
  key_stored: false,
  problem: null,
  console: CONSOLE,
});
const notLetIn = (): ServerSignInState => ({
  ...signedOut(),
  account: { provider: "google", email: EMAIL },
  problem: "not_unlocked",
});
const letIn = (): ServerSignInState => ({
  ...signedOut(),
  account: { provider: "google", email: EMAIL },
  problem: null,
});

/** The server's map of which model writes which language (242 a), with
 * the default order `whole`: the app's own map lets Parakeet alone write. */
const mapWith = (whole: string[] = [PARAKEET]): SpeechModelMap => ({
  models: [PARAKEET, TURBO, NEMOTRON].map((id) => ({
    name: id,
    catalog_id: id,
    whole: id !== NEMOTRON,
    live: id === NEMOTRON,
    takes_prompt: id === TURBO,
    translates: id === TURBO,
  })),
  default: { whole, live: [NEMOTRON] },
  languages: {},
  from_server: false,
});

/** The map on DanyWhere's server today: Qwen3-ASR writes Japanese. */
const mapWithJapanese = (): SpeechModelMap => ({
  models: [PARAKEET, NEMOTRON, QWEN].map((id) => ({
    name: id,
    catalog_id: id,
    whole: id !== NEMOTRON,
    live: id === NEMOTRON,
    takes_prompt: id === QWEN,
    translates: false,
  })),
  default: { whole: [PARAKEET], live: [NEMOTRON] },
  languages: { ja: { whole: [QWEN], live: [NEMOTRON] } },
  from_server: true,
});

const link = (
  status: ServerState["status"],
  text_models: string[] = [],
  speech_models: SpeechModelMap = mapWith(),
): ServerState => ({
  status,
  server: status === "connected" ? "api.danywhere.net" : null,
  version: null,
  live_models: status === "connected" ? [NEMOTRON] : [],
  text_models,
  post_process_models: [],
  post_process_forwards: [],
  speech_models: status === "connected" ? speech_models : null,
  reason: null,
});

interface Setup {
  at: OnboardingStep;
  way?: Way | null;
  kindSet?: boolean;
  languages?: string[];
  /** This computer has a GPU. */
  gpu?: boolean;
  /** DanyWhere's own post-processing model runs here. */
  localModel?: boolean;
  /** Why the live preview shows no words here (null: it does). */
  preview?: PreviewUnavailable | null;
  kind?: ServerKind;
  signIn?: ServerSignInState;
  state?: ServerState;
  models?: ModelInfo[];
  /** macOS lets DanyWhere use the microphone already (Permissions is
   * skipped when both permissions are granted). */
  microphone?: boolean;
  /** Further settings of the application. */
  app?: Partial<AppSettings>;
  /** Whether speech models run here (`get_speech_here`). */
  speechHere?: SpeechHere;
  /** The right package, where the app runs in another
   * (`get_right_package`). */
  rightPackage?: RightPackage | null;
  /** Whether Gemma 4 12B and Whisper fit the graphics together
   * (`get_strong_computer`), or the answer to wait for; out of the box as
   * the backend answers: yes where there is a GPU and both models run. */
  strong?: boolean | Promise<boolean> | "fails";
  /** The speech helper's devices answer once this is resolved. */
  devicesAfter?: Promise<void>;
}

/** The speech helper's devices (`speech_devices`): whether this computer
 * has a GPU. */
const speechDevices = (gpu: boolean) => ({
  devices: gpu
    ? [
        {
          provider: "metal",
          index: 0,
          name: "Apple M1 Pro",
          kind: "IntegratedGpu" as const,
          memory_mb: 21845,
        },
      ]
    : [],
  gpu,
});

// How long the choice waits for that answer at most. The tests let this
// time pass themselves (`passDeadline`), so that it is never over only
// because the computer is slow. No other timer waits this long.
const UNDECIDED_MS = 86_400_001;
const realSetTimeout = globalThis.setTimeout;
const realClearTimeout = globalThis.clearTimeout;
/** The choice's deadlines that run now, by their timer. */
const deadlines = new Map<unknown, () => void>();
const holdDeadlines = () => {
  globalThis.setTimeout = ((run: () => void, ms?: number) => {
    const timer = realSetTimeout(run, ms);
    if (ms === UNDECIDED_MS) deadlines.set(timer, run);
    return timer;
  }) as typeof setTimeout;
  globalThis.clearTimeout = ((timer: ReturnType<typeof setTimeout>) => {
    deadlines.delete(timer);
    realClearTimeout(timer);
  }) as typeof clearTimeout;
};
/** The choice has waited as long as it waits at most. */
const passDeadline = async () => {
  expect(deadlines.size).toBe(1);
  await act(async () => {
    for (const [timer, run] of deadlines) {
      realClearTimeout(timer as ReturnType<typeof setTimeout>);
      run();
    }
    deadlines.clear();
  });
};

/**
 * The backend as the onboarding meets it: `get_server_sign_in` and
 * `get_server_state` answer what the setup says; `says` changes their
 * answers from then on, as the link does once the person is let in.
 */
const renderFlow = async ({
  at,
  way = null,
  kindSet = false,
  languages = ["de"],
  gpu = true,
  localModel = true,
  preview = "no_model",
  kind = "danywhere",
  signIn = signedOut(),
  state = link("off"),
  models = [parakeet(), turbo()],
  microphone = true,
  app = {},
  speechHere = "yes",
  rightPackage = null,
  strong = gpu && localModel && speechHere === "yes",
  devicesAfter = Promise.resolve(),
}: Setup) => {
  let signInNow = signIn;
  let stateNow = state;
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => microphone);
  // Whether this computer has a GPU comes from the speech helper's devices
  // (`speech_devices`), whether both models fit its graphics from the local
  // model's helper (`get_strong_computer`).
  mockCommand("getStrongComputer", async () => {
    if (strong === "fails") throw new Error("the helper didn't answer");
    return await strong;
  });
  mockCommand("getSpeechDevices", async () => {
    await devicesAfter;
    return speechDevices(gpu);
  });
  mockCommand("getAvailableAccelerators", async () => ({
    transcribe: [],
  }));
  mockCommand("getLivePreviewUnavailable", async () => preview);
  mockCommand("getSpeechHere", async () => speechHere);
  mockCommand("getRightPackage", async () => rightPackage);
  mockCommand("getLivePreviewModelId", async () => NEMOTRON);
  mockCommand("getServerSignIn", async () => signInNow);
  mockCommand("getServerState", async () => stateNow);
  mockCommand("startServerSignIn", async (provider) => {
    signInNow = { ...signInNow, in_progress: provider };
    return ok(null);
  });
  mockCommand("getAvailableModels", async () => ok(models));
  useModelStore.setState({ models, initialized: true, loading: false });
  useOnboardingStore.getState().set({ step: at, languages, way, kindSet });
  const rendered = await renderPage(
    <OnboardingFlow
      onComplete={() => {}}
      serverRecheckMs={20}
      undecidedAtMostMs={UNDECIDED_MS}
    />,
    {
      settings: settingsWith({
        defaults: {
          post_process_providers: localModel ? [LOCAL_PROVIDER] : [],
        },
        app: { onboarding_completed: false, server_kind: kind, ...app },
      }),
    },
  );
  return {
    ...rendered,
    says: (next: { signIn?: ServerSignInState; state?: ServerState }) => {
      if (next.signIn) signInNow = next.signIn;
      if (next.state) stateNow = next.state;
    },
  };
};

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });
const card = (name: string) =>
  screen.queryByRole("radio", { name: new RegExp(name) });
const step = () => useOnboardingStore.getState().step;
const way = () => useOnboardingStore.getState().way;

// The store outlives a test: start each fresh, and leave no way behind
// for the next test file.
beforeEach(() => {
  holdDeadlines();
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
});
afterEach(() => {
  globalThis.setTimeout = realSetTimeout;
  globalThis.clearTimeout = realClearTimeout;
  deadlines.clear();
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
});

describe("onboarding › where speech becomes text", () => {
  test("Welcome goes on to the choice", async () => {
    await renderFlow({ at: "welcome" });
    await press(button("Continue")!);
    expect(step()).toBe("where");
  });

  test("it asks where speech should become text, with a card for each way", async () => {
    await renderFlow({ at: "where" });
    const text = visibleText();
    expect(text).toContain(WHERE_TITLE);
    expect(text).toContain(WHERE_SUB);
    expect(text).toContain(SERVER_LINE);
    expect(text).toContain(WHO_GETS_IN);
    expect(text).toContain(STAYS);
    expect(card(ON_SERVER)).not.toBeNull();
    expect(card(ON_COMPUTER)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  // German says what happens without an invitation in a whole clause, not
  // with an "ohne" that reads as if a word were missing.
  test("in German the server's card says what happens without an invitation", async () => {
    await switchTestLanguage("de");
    await renderFlow({ at: "where" });
    expect(visibleText()).toContain(
      "Anmeldung mit Google. Mit einer Einladung bist du sofort drin, ohne Einladung schalten wir dich erst frei.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the computer's card names the model it downloads", async () => {
    await renderFlow({ at: "where" });
    expect(visibleText()).toContain(
      "Download a speech model (Whisper Large v3 Turbo,",
    );
  });

  test("without a GPU the card names Parakeet Ultra, which is recommended there", async () => {
    await renderFlow({ at: "where", gpu: false, languages: ["de", "en"] });
    await waitFor(() =>
      expect(visibleText()).toContain(
        "Download a speech model (Parakeet Ultra,",
      ),
    );
  });

  test("with a GPU and DanyWhere's own model, this computer is chosen and recommended", async () => {
    await renderFlow({ at: "where" });
    const computer = screen.getByRole("radio", {
      name: new RegExp(ON_COMPUTER),
    });
    const server = screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
    expect(computer.getAttribute("aria-checked")).toBe("true");
    expect(server.getAttribute("aria-checked")).toBe("false");
    expect(computer.textContent).toContain(RECOMMENDED);
    expect(server.textContent).not.toContain(RECOMMENDED);
  });

  test("without a GPU the server is chosen and recommended", async () => {
    await renderFlow({ at: "where", gpu: false });
    const server = () =>
      screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
    await waitFor(() =>
      expect(server().getAttribute("aria-checked")).toBe("true"),
    );
    expect(server().textContent).toContain(RECOMMENDED);
  });

  test("where DanyWhere's own model doesn't run, the server is chosen", async () => {
    await renderFlow({ at: "where", localModel: false });
    await waitFor(() =>
      expect(
        screen
          .getByRole("radio", { name: new RegExp(ON_SERVER) })
          .getAttribute("aria-checked"),
      ).toBe("true"),
    );
  });

  test("'No live words' only where the preview can't run on this computer", async () => {
    const { unmount } = await renderFlow({
      at: "where",
      preview: "not_this_computer",
    });
    await waitFor(() => expect(visibleText()).toContain(NO_LIVE));
    unmount();

    await renderFlow({ at: "where", preview: "no_model" });
    expect(visibleText()).not.toContain(NO_LIVE);
  });

  test("a server whose offer lacks a language chosen is greyed out with the reason, and this computer is chosen", async () => {
    await renderFlow({
      at: "where",
      gpu: false,
      languages: ["ja"],
      kind: "sharplight",
      signIn: letIn(),
      state: link("connected", [PARAKEET]),
    });
    await waitFor(() => expect(visibleText()).toContain(NO_JAPANESE));
    const server = screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
    const computer = screen.getByRole("radio", {
      name: new RegExp(ON_COMPUTER),
    });
    expect(server.getAttribute("aria-disabled")).toBe("true");
    expect(computer.getAttribute("aria-checked")).toBe("true");
  });

  test("before signing in nothing is known of the offer: the server's card can be chosen", async () => {
    await renderFlow({ at: "where", gpu: false, languages: ["ja"] });
    const server = () =>
      screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
    await waitFor(() =>
      expect(server().getAttribute("aria-checked")).toBe("true"),
    );
    expect(server().getAttribute("aria-disabled")).not.toBe("true");
    expect(visibleText()).not.toContain(NO_JAPANESE);
  });

  test("Continue on the server's card makes it the server in use and goes on to the sign-in", async () => {
    await renderFlow({ at: "where" });
    await press(screen.getByRole("radio", { name: new RegExp(ON_SERVER) }));
    await press(button("Continue")!);
    expect(callsOf("changeServerKindSetting")).toEqual([["sharplight"]]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([[true]]);
    expect(step()).toBe("signIn");
    expect(way()).toBe("server");
  });

  test("Continue on this computer goes on to the speech model and leaves the server alone", async () => {
    await renderFlow({ at: "where" });
    await press(button("Continue")!);
    expect(step()).toBe("model");
    expect(way()).toBe("local");
    expect(callsOf("changeServerKindSetting")).toEqual([]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([]);
  });

  test("back on this computer after the server, the kind the onboarding set goes back", async () => {
    await renderFlow({
      at: "where",
      way: "server",
      kindSet: true,
      kind: "sharplight",
    });
    await press(screen.getByRole("radio", { name: new RegExp(ON_COMPUTER) }));
    await press(button("Continue")!);
    expect(callsOf("changeServerKindSetting")).toEqual([["danywhere"]]);
    expect(step()).toBe("model");
  });

  test("a kind the onboarding didn't set stays", async () => {
    await renderFlow({
      at: "where",
      way: "server",
      kindSet: false,
      kind: "sharplight",
    });
    await press(screen.getByRole("radio", { name: new RegExp(ON_COMPUTER) }));
    await press(button("Continue")!);
    expect(callsOf("changeServerKindSetting")).toEqual([]);
  });

  test("a preview writes nothing", async () => {
    setOsType("macos");
    mockIpc(CHECK_ACCESSIBILITY, () => true);
    mockIpc(CHECK_MICROPHONE, () => true);
    await renderPage(
      <OnboardingFlow
        preview
        previewStep="where"
        onComplete={() => {}}
        serverRecheckMs={20}
      />,
      { settings: settingsWith({ app: { onboarding_completed: false } }) },
    );
    await press(screen.getByRole("radio", { name: new RegExp(ON_SERVER) }));
    await press(button("Continue")!);
    expect(callsOf("changeServerKindSetting")).toEqual([]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([]);
  });

  test("the choice survives a relaunch, and a broken one starts over", async () => {
    useOnboardingStore.getState().set({ way: "server", kindSet: true });
    useOnboardingStore.getState().reset(false);
    expect(way()).toBe("server");
    expect(useOnboardingStore.getState().kindSet).toBe(true);

    localStorage.setItem(
      "handy.onboarding",
      JSON.stringify({ way: "elsewhere", kindSet: "yes" }),
    );
    useOnboardingStore.getState().reset(false);
    expect(way()).toBeNull();
    expect(useOnboardingStore.getState().kindSet).toBe(false);
  });

  test("the server's way has no speech model step, and both ways have as many steps", async () => {
    const { unmount } = await renderFlow({ at: "signIn", way: "server" });
    expect(screen.getByRole("img", { name: "Step 3 of 7" })).toBeTruthy();
    unmount();

    await renderFlow({ at: "model", way: "local" });
    expect(screen.getByRole("img", { name: "Step 3 of 7" })).toBeTruthy();
  });

  test("on the server's way Demo's Back goes to the sign-in", async () => {
    await renderFlow({
      at: "demo",
      way: "server",
      kind: "sharplight",
      signIn: notLetIn(),
      state: link("unknown_key"),
    });
    await press(button("Back")!);
    expect(step()).toBe("signIn");
  });
});

describe("onboarding › signing in to DanyWhere's server", () => {
  const atSignIn = (setup: Partial<Setup> = {}) =>
    renderFlow({
      at: "signIn",
      way: "server",
      kind: "sharplight",
      state: link("unknown_key"),
      ...setup,
    });

  test("not signed in: a button per provider, and Continue waits with 'Sign in first'", async () => {
    await atSignIn();
    await waitFor(() => expect(button(WITH_GOOGLE)).not.toBeNull());
    expect(visibleText()).toContain(SIGN_IN_TITLE);
    expect(visibleText()).toContain(SIGN_IN_FIRST);
    expect(button("Continue")!.hasAttribute("disabled")).toBe(true);

    await press(button(WITH_GOOGLE)!);
    expect(callsOf("startServerSignIn").map(([provider]) => provider)).toEqual([
      "google",
    ]);
  });

  test("it has no field for an access key", async () => {
    await atSignIn();
    await waitFor(() => expect(button(WITH_GOOGLE)).not.toBeNull());
    expectSame(document.querySelector("input"), null);
    expect(visibleText()).not.toContain("Access Key");
  });

  test("while the browser is open it says so, with the page again and Cancel", async () => {
    await atSignIn({ signIn: { ...signedOut(), in_progress: "google" } });
    await waitFor(() => expect(visibleText()).toContain(WAITING_FOR_BROWSER));
    expect(button("Open the page again")).not.toBeNull();
    expect(button("Cancel")).not.toBeNull();
  });

  test("a sign-in that failed says why", async () => {
    await atSignIn();
    await waitFor(() => expect(button(WITH_GOOGLE)).not.toBeNull());
    await waitFor(() => {
      emitEvent("serverSignInFinished", {
        provider: "google",
        error: "denied",
      });
      expect(visibleText()).toContain("Access wasn't allowed.");
    });
  });

  test("signed in but not let in yet: the two steps, the console and two ways on", async () => {
    await atSignIn({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    const text = visibleText();
    expect(text).toContain(`Signed in as ${EMAIL} with Google.`);
    expect(text).toContain(LET_IN_FIRST);
    expect(text).toContain(ONCE_AT);
    expect(text).toContain(WAIT_FOR_US);
    expect(rawTextIn()).toEqual([]);

    await press(button(OPEN_SITE)!);
    const opened = ipcCalls().filter(
      (call) => call.cmd === "plugin:opener|open_url",
    );
    expect(opened.length).toBe(1);
    expect(JSON.stringify(opened[0].args)).toContain(CONSOLE);

    expect(button(USE_COMPUTER)).not.toBeNull();
    await press(button(CONTINUE_MEANWHILE)!);
    expect(step()).toBe("demo");
  });

  // DanyWhere (user, 2026-12-15, "381: a"): whoever is invited gets here
  // with another account than the invited one; the server only says "not
  // unlocked", so the two steps below would have them wait for nothing.
  test("not let in yet, an invited person reads before the two steps to take the other account", async () => {
    await atSignIn({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    const text = visibleText();
    expect(text).toContain(INVITED);
    expect(text.indexOf(INVITED)).toBeGreaterThan(text.indexOf(LET_IN_FIRST));
    expect(text.indexOf(INVITED)).toBeLessThan(text.indexOf(ONCE_AT));

    await press(button("Sign out")!);
    expect(callsOf("signOutOfServer").length).toBe(1);
  });

  test("let in, nothing speaks of an invitation", async () => {
    await atSignIn({ signIn: letIn(), state: link("connected", [PARAKEET]) });
    await waitFor(() => expect(visibleText()).toContain(YOU_RE_IN));
    expect(visibleText()).not.toContain("Invited?");
  });

  // DanyWhere (finding 3 of the sidecar's
  // qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md): macOS asks
  // whether the app may notify at its first notification and shows only
  // that question, so the first one comes while he looks at "Almost there",
  // not with the unlock.
  test("'Almost there' has the system say once that DanyWhere tells him there", async () => {
    await atSignIn({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    await waitFor(() =>
      expect(callsOf("announceServerNotifications").length).toBe(1),
    );
    await press(button(CONTINUE_MEANWHILE)!);
    expect(callsOf("announceServerNotifications").length).toBe(1);
  });

  test("let in at once, no notification is announced", async () => {
    await atSignIn({ signIn: letIn(), state: link("connected", [PARAKEET]) });
    await waitFor(() => expect(visibleText()).toContain(YOU_RE_IN));
    expect(callsOf("announceServerNotifications").length).toBe(0);
  });

  test("'Use this computer instead' goes to the speech model and puts the kind back", async () => {
    await atSignIn({ signIn: notLetIn(), kindSet: true });
    await waitFor(() => expect(button(USE_COMPUTER)).not.toBeNull());
    await press(button(USE_COMPUTER)!);
    expect(step()).toBe("model");
    expect(way()).toBe("local");
    expect(callsOf("changeServerKindSetting")).toEqual([["danywhere"]]);
  });

  // DanyWhere: the backend chooses the server's model for his languages
  // (`server_model_choice`), also after the onboarding and a restart; the
  // onboarding only asks it at once, and never picks an id itself (sidecar
  // qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md, findings 1, 2).
  test("once the server lets him in, it turns into 'You're in' by itself and has the backend choose the server's model", async () => {
    const app = await atSignIn({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    expect(callsOf("chooseServerModel").length).toBe(0);

    app.says({ signIn: letIn(), state: link("connected", [PARAKEET]) });
    await waitFor(() => expect(visibleText()).toContain(YOU_RE_IN));
    expect(visibleText()).toContain(IN_LINE);
    await waitFor(() => expect(callsOf("chooseServerModel").length).toBe(1));
    expect(callsOf("setActiveModel").length).toBe(0);
    expect(button("Continue")!.hasAttribute("disabled")).toBe(false);
  });

  test("Japanese goes to the backend's choice too, where the server's map names a model for it", async () => {
    await atSignIn({
      languages: ["ja"],
      signIn: letIn(),
      state: link("connected", [PARAKEET, QWEN], mapWithJapanese()),
    });
    await waitFor(() => expect(callsOf("chooseServerModel").length).toBe(1));
    expect(callsOf("setActiveModel").length).toBe(0);
  });

  test("a choice that fails is said, not swallowed", async () => {
    mockCommand("chooseServerModel", async () =>
      err("Model load already in progress"),
    );
    await atSignIn({
      signIn: letIn(),
      state: link("connected", [PARAKEET]),
    });
    await waitFor(() =>
      expect(raisedNotices()).toEqual([
        `${MODEL_NOT_CHOSEN} | Model load already in progress`,
      ]),
    );
  });

  test("let in, but the server doesn't write Japanese: it says so and offers this computer", async () => {
    await atSignIn({
      languages: ["ja"],
      signIn: letIn(),
      state: link("connected", [PARAKEET]),
    });
    await waitFor(() => expect(visibleText()).toContain(NO_JAPANESE));
    expect(button(USE_COMPUTER)).not.toBeNull();
    expect(callsOf("chooseServerModel").length).toBe(0);
  });
});

// His words of 2026-12-18: the choice starts on this computer only where
// Gemma 4 12B and Whisper Large v3 Turbo fit its graphics together, as
// Sharplight judges it (`get_strong_computer`), never by any GPU alone. The
// choice is settled once and never jumps under the finger: at most a
// moment without a card chosen, then, or without an answer, the server.
describe("onboarding › which way the choice starts on", () => {
  const computer = () =>
    screen.getByRole("radio", { name: new RegExp(ON_COMPUTER) });
  const server = () =>
    screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
  /** The card chosen now, or none. */
  const checked = (): Way | null =>
    computer().getAttribute("aria-checked") === "true"
      ? "local"
      : server().getAttribute("aria-checked") === "true"
        ? "server"
        : null;
  const recommended = (): Way | null =>
    computer().textContent?.includes(RECOMMENDED)
      ? "local"
      : server().textContent?.includes(RECOMMENDED)
        ? "server"
        : null;
  const continueOff = () => button("Continue")!.hasAttribute("disabled");

  /** The usual computers: whether the speech helper sees a GPU, what the
   * backend answers (its own rows with the helper's numbers are in
   * `src-tauri/src/local_llm/strong.rs`), where the choice started before
   * and where it starts now. */
  const ROWS: {
    computer: string;
    gpu: boolean;
    strong: boolean;
    speechHere?: SpeechHere;
    before: Way;
    now: Way;
  }[] = [
    {
      computer: "Mac, Apple silicon, 8 GB",
      gpu: true,
      strong: false,
      before: "local",
      now: "server",
    },
    {
      computer: "Mac, Apple silicon, 16 GB",
      gpu: true,
      strong: true,
      before: "local",
      now: "local",
    },
    {
      computer: "Mac, Apple silicon, 32 GB",
      gpu: true,
      strong: true,
      before: "local",
      now: "local",
    },
    {
      computer: "Mac with Intel",
      gpu: false,
      strong: false,
      speechHere: "intel_mac",
      before: "server",
      now: "server",
    },
    {
      computer: "x64 without a GPU",
      gpu: false,
      strong: false,
      before: "server",
      now: "server",
    },
    {
      computer: "x64, integrated graphics only",
      gpu: true,
      strong: false,
      before: "local",
      now: "server",
    },
    {
      computer: "graphics card with 8 GB",
      gpu: true,
      strong: false,
      before: "local",
      now: "server",
    },
    {
      computer: "graphics card with 12 GB",
      gpu: true,
      strong: true,
      before: "local",
      now: "local",
    },
    {
      computer: "graphics card with 24 GB",
      gpu: true,
      strong: true,
      before: "local",
      now: "local",
    },
    {
      computer: "x64 without AVX2",
      gpu: true,
      strong: false,
      speechHere: "without_avx2",
      before: "server",
      now: "server",
    },
    {
      computer: "Windows or Linux on ARM64",
      gpu: false,
      strong: false,
      before: "server",
      now: "server",
    },
  ];
  for (const row of ROWS)
    test(`${row.computer}: the choice starts on ${row.now === "local" ? "this computer" : "the server"}`, async () => {
      await renderFlow({
        at: "where",
        gpu: row.gpu,
        strong: row.strong,
        speechHere: row.speechHere ?? "yes",
      });
      await waitFor(() => expect(checked()).toBe(row.now));
      expect(recommended()).toBe(row.now);
    });

  test("nothing is chosen before the answer, so nothing jumps; then the server", async () => {
    let answer: (strong: boolean) => void = () => {};
    let devices: () => void = () => {};
    await renderFlow({
      at: "where",
      gpu: false,
      strong: new Promise((resolve) => (answer = resolve)),
      devicesAfter: new Promise((resolve) => (devices = () => resolve())),
    });
    expect(checked()).toBe(null);
    expect(recommended()).toBe(null);
    expect(continueOff()).toBe(true);
    devices();
    answer(false);
    await waitFor(() => expect(checked()).toBe("server"));
    expect(recommended()).toBe("server");
    expect(continueOff()).toBe(false);
  });

  test("without an answer in time the server is chosen, and a late answer changes nothing", async () => {
    let answer: (strong: boolean) => void = () => {};
    await renderFlow({
      at: "where",
      strong: new Promise((resolve) => (answer = resolve)),
    });
    expect(checked()).toBe(null);
    await passDeadline();
    expect(checked()).toBe("server");
    expect(recommended()).toBe("server");
    await act(async () => answer(true));
    expect(checked()).toBe("server");
    expect(recommended()).toBe("server");
  });

  test("where the answer fails, the server is chosen", async () => {
    await renderFlow({ at: "where", strong: "fails" });
    await waitFor(() => expect(checked()).toBe("server"));
    expect(recommended()).toBe("server");
  });

  test("a card clicked before the answer stays chosen", async () => {
    let answer: (strong: boolean) => void = () => {};
    await renderFlow({
      at: "where",
      strong: new Promise((resolve) => (answer = resolve)),
    });
    await press(computer());
    expect(checked()).toBe("local");
    answer(false);
    await waitFor(() => expect(recommended()).toBe("server"));
    expect(checked()).toBe("local");
    await press(button("Continue")!);
    expect(way()).toBe("local");
  });

  test("a way the person chose before stays chosen", async () => {
    await renderFlow({ at: "where", way: "local", strong: false });
    await waitFor(() => expect(recommended()).toBe("server"));
    expect(checked()).toBe("local");
  });
});

// 172 a and his words of 2026-12-07: an Intel Mac, and a processor without
// AVX2, run no speech models; they dictate on a server, so the onboarding
// goes the server's way there and says why this computer's way is closed.
describe("onboarding › a computer that runs no speech models", () => {
  const computer = () =>
    screen.getByRole("radio", { name: new RegExp(ON_COMPUTER) });
  const server = () =>
    screen.getByRole("radio", { name: new RegExp(ON_SERVER) });

  test("an Intel Mac: this computer's card is greyed out with the reason, and the server is chosen and recommended", async () => {
    await renderFlow({ at: "where", speechHere: "intel_mac" });
    await waitFor(() => expect(visibleText()).toContain(INTEL_MAC));
    expect(computer().getAttribute("aria-disabled")).toBe("true");
    expect(server().getAttribute("aria-checked")).toBe("true");
    expect(server().textContent).toContain(RECOMMENDED);
    expect(computer().textContent).not.toContain(RECOMMENDED);
    expect(visibleText()).not.toContain(STAYS);
    expect(rawTextIn()).toEqual([]);
  });

  test("a processor without AVX2: the same, with its own reason", async () => {
    await renderFlow({ at: "where", speechHere: "without_avx2" });
    await waitFor(() => expect(visibleText()).toContain(WITHOUT_AVX2));
    expect(computer().getAttribute("aria-disabled")).toBe("true");
    expect(server().getAttribute("aria-checked")).toBe("true");
  });

  test("a click on this computer's card leaves the server chosen", async () => {
    await renderFlow({ at: "where", speechHere: "intel_mac" });
    await waitFor(() => expect(visibleText()).toContain(INTEL_MAC));
    await press(computer());
    expect(server().getAttribute("aria-checked")).toBe("true");
    await press(button("Continue")!);
    expect(step()).toBe("signIn");
    expect(way()).toBe("server");
  });

  test("a server that lacks a language stays the way: it says so and can be chosen", async () => {
    await renderFlow({
      at: "where",
      speechHere: "intel_mac",
      languages: ["ja"],
      kind: "sharplight",
      signIn: letIn(),
      state: link("connected", [PARAKEET]),
    });
    await waitFor(() => expect(visibleText()).toContain(NO_JAPANESE));
    expect(server().getAttribute("aria-disabled")).not.toBe("true");
    expect(server().getAttribute("aria-checked")).toBe("true");
    expect(computer().getAttribute("aria-disabled")).toBe("true");
  });

  test("the sign-in offers no way to this computer, not let in yet", async () => {
    await renderFlow({
      at: "signIn",
      way: "server",
      kind: "sharplight",
      state: link("unknown_key"),
      signIn: notLetIn(),
      speechHere: "without_avx2",
    });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    expect(button(CONTINUE_MEANWHILE)).not.toBeNull();
    expectSame(button(USE_COMPUTER), null);
  });

  test("the sign-in offers no way to this computer where the server lacks a language", async () => {
    await renderFlow({
      at: "signIn",
      way: "server",
      kind: "sharplight",
      languages: ["ja"],
      signIn: letIn(),
      state: link("connected", [PARAKEET]),
      speechHere: "intel_mac",
    });
    await waitFor(() => expect(visibleText()).toContain(NO_JAPANESE));
    expectSame(button(USE_COMPUTER), null);
  });

  test("Try it, not let in yet, keeps its box and Finish but no way to this computer", async () => {
    await renderFlow({
      at: "try",
      way: "server",
      kind: "sharplight",
      signIn: notLetIn(),
      state: link("unknown_key"),
      speechHere: "intel_mac",
    });
    await waitFor(() => expect(visibleText()).toContain(NOT_LET_IN));
    expect(button("Finish")).not.toBeNull();
    expectSame(button(USE_COMPUTER), null);
  });
});

// DanyWhere: the package for another processor (`package_fit`). Before the
// choice where speech becomes text, the onboarding says which package runs,
// which is right, and offers its download.
describe("onboarding › the package for another processor", () => {
  const WRONG_TITLE = "Version for Another Processor";
  const ON_APPLE_SILICON =
    "This is DanyWhere for Macs with an Intel processor, but this Mac has Apple silicon. With DanyWhere for Apple silicon, this Mac turns speech into text itself.";
  const ON_WINDOWS_ARM =
    "This is DanyWhere for Intel and AMD processors, but this computer has an ARM processor. With DanyWhere for ARM processors, it turns speech into text much faster.";
  const SAME_FOLDERS =
    "Your settings, models and History stay as they are: both versions use the same folders.";
  const CARD =
    "Not in this version of DanyWhere: it is the one for another processor.";
  const DOWNLOAD = "Download the Right Version";
  const computer = () =>
    screen.getByRole("radio", { name: new RegExp(ON_COMPUTER) });
  const server = () =>
    screen.getByRole("radio", { name: new RegExp(ON_SERVER) });
  const openedInBrowser = (): string[] =>
    ipcCalls()
      .filter((call) => call.cmd === "plugin:opener|open_url")
      .map((call) => (call.args as { url: string }).url);

  test("the Intel package on an Apple silicon Mac: the right package above the choice, the card says why it is closed", async () => {
    await renderFlow({
      at: "where",
      speechHere: "intel_mac",
      rightPackage: "mac_apple_silicon",
    });
    await waitFor(() => expect(visibleText()).toContain(ON_APPLE_SILICON));
    const text = visibleText();
    expect(text).toContain(WRONG_TITLE);
    expect(text).toContain(SAME_FOLDERS);
    expect(text).not.toContain(INTEL_MAC);
    expect(computer().textContent).toContain(CARD);
    expect(computer().getAttribute("aria-disabled")).toBe("true");
    expect(server().getAttribute("aria-checked")).toBe("true");
    // Above the choice: the sentence comes before the cards.
    expect(text.indexOf(ON_APPLE_SILICON)).toBeLessThan(
      text.indexOf(ON_SERVER),
    );
    expect(rawTextIn()).toEqual([]);
    await press(button(DOWNLOAD)!);
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-mac-apple-silicon.dmg",
    ]);
    // The download changes nothing of the choice.
    expect(step()).toBe("where");
  });

  test("the x64 package on Windows on ARM: its sentence and download; this computer's way stays open", async () => {
    await renderFlow({
      at: "where",
      speechHere: "yes",
      rightPackage: "windows_arm64",
    });
    await waitFor(() => expect(visibleText()).toContain(ON_WINDOWS_ARM));
    expect(computer().getAttribute("aria-disabled")).not.toBe("true");
    expect(computer().textContent).not.toContain(CARD);
    await press(button(DOWNLOAD)!);
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-windows-arm64-setup.exe",
    ]);
  });

  test("the right package says nothing of packages", async () => {
    await renderFlow({ at: "where", speechHere: "yes", rightPackage: null });
    await waitFor(() => expect(computer()).toBeTruthy());
    expect(visibleText()).not.toContain(WRONG_TITLE);
    expectSame(button(DOWNLOAD), null);
  });
});

// The microphone's line on Permissions said that audio never leaves the
// computer, which isn't so on the server's way: there it says where the
// recordings go.
const MIC_LOCAL =
  "So DanyWhere can hear you. Audio is turned into text on this computer and never uploaded.";
const MIC_SERVER =
  "So DanyWhere can hear you. Your recordings go to DanyWhere's server, which sends the text back.";

describe("onboarding › the microphone's line says where recordings go", () => {
  test("on the server's way it names the server and promises no upload-free text", async () => {
    await renderFlow({ at: "permissions", way: "server", microphone: false });
    await waitFor(() => expect(visibleText()).toContain(MIC_SERVER));
    expect(visibleText()).not.toContain("never uploaded");
    expect(rawTextIn()).toEqual([]);
  });

  test("on this computer's way it stays as it was", async () => {
    await renderFlow({ at: "permissions", way: "local", microphone: false });
    await waitFor(() => expect(visibleText()).toContain(MIC_LOCAL));
    expect(visibleText()).not.toContain(MIC_SERVER);
  });
});

describe("onboarding › Demo and Try it on the server's way", () => {
  const onServer = (at: OnboardingStep, letInNow: boolean) =>
    renderFlow({
      at,
      way: "server",
      kind: "sharplight",
      signIn: letInNow ? letIn() : notLetIn(),
      state: letInNow ? link("connected", [PARAKEET]) : link("unknown_key"),
    });

  test("Demo says it waits for approval, and lets him try anyway", async () => {
    await onServer("demo", false);
    await waitFor(() => expect(visibleText()).toContain(WAITING_FOR_APPROVAL));
    expect(visibleText()).not.toContain("Downloading");
    expect(button("Try it yourself")!.hasAttribute("disabled")).toBe(false);
  });

  test("Demo says the server is ready once he is let in", async () => {
    await onServer("demo", true);
    await waitFor(() => expect(visibleText()).toContain(SERVER_READY));
  });

  test("Try it shows the box while he isn't let in, and Finish", async () => {
    await onServer("try", false);
    await waitFor(() => expect(visibleText()).toContain(NOT_LET_IN));
    expect(visibleText()).toContain(WAITING_FOR_APPROVAL);
    expect(button("Finish")).not.toBeNull();
    await press(button(USE_COMPUTER)!);
    expect(step()).toBe("model");
    expect(way()).toBe("local");
  });

  test("Try it has no box once he is let in", async () => {
    await onServer("try", true);
    await waitFor(() =>
      expect(callsOf("getServerState").length).toBeGreaterThan(0),
    );
    expect(visibleText()).not.toContain(NOT_LET_IN);
  });
});

// DanyWhere (253 a): on the server's way, the screen "Improve your texts"
// proposes the server's post-processing (Gemma 4 26B), which the backend
// chooses once he is let in (`server_post_process_choice`), and asks
// nothing about free services or a subscription.
describe("onboarding › Improve your texts on the server's way", () => {
  const Q1 = "1. Where may your texts go?";
  const SUB =
    "A language model can smooth every dictation: punctuation, filler words, spoken commands, names. One to three short questions, and it's set up.";
  const SUB_SERVER =
    "A language model can smooth every dictation: punctuation, filler words, spoken commands, names. DanyWhere's server does it for you.";
  const WAITING_LINE =
    "Once DanyWhere's server lets you in, it improves your texts as well.";
  const LATER_HINT = "You'll find it later under Defaults › Post Process.";
  const GEMMA_26B = {
    server_post_processing: { kind: "model" as const, id: "gemma-4-26b-a4b" },
  };
  const primaryNames = () =>
    screen
      .getAllByRole("button")
      .filter((b) => b.className.includes("bg-background-ui"))
      .map((b) => b.textContent ?? "");
  const buttonNames = () =>
    screen.getAllByRole("button").map((b) => b.textContent ?? "");

  const atImprove = (letInNow: boolean, app: Partial<AppSettings> = {}) => {
    answerStatus(notReady());
    answerLocalModel(localModelStatus());
    return renderFlow({
      at: "postProcessSetup",
      way: "server",
      kind: "sharplight",
      signIn: letInNow ? letIn() : notLetIn(),
      state: letInNow ? link("connected", [PARAKEET]) : link("unknown_key"),
      app,
    });
  };

  test("let in, the server's model is set up: it is named, Continue, no questions", async () => {
    await atImprove(true, GEMMA_26B);
    await waitFor(() =>
      expect(visibleText()).toContain("On the server: Gemma 4 26B"),
    );
    const text = visibleText();
    expect(text).toContain(SUB_SERVER);
    expect(text).not.toContain(SUB);
    expect(text).not.toContain(Q1);
    expect(text).not.toContain(LATER_HINT);
    // No way into the questions about free services or a subscription.
    expect(buttonNames()).not.toContain("Set up");
    expect(buttonNames()).not.toContain("Later");
    expect(primaryNames()).toEqual(["Continue"]);
    await press(button("Continue")!);
    expect(step()).toBe("done");
    expect(lastAnswers()?.skipped ?? false).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("not let in yet: the server will do it, Continue, no questions", async () => {
    await atImprove(false);
    await waitFor(() => expect(visibleText()).toContain(WAITING_LINE));
    const text = visibleText();
    expect(text).toContain(SUB_SERVER);
    expect(text).not.toContain(Q1);
    expect(text).not.toContain(LATER_HINT);
    expect(primaryNames()).toEqual(["Continue"]);
    await press(button("Continue")!);
    expect(step()).toBe("done");
    // Nothing is put off: the backend sets it up once he is let in.
    expect(lastAnswers()?.skipped ?? false).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("let in, and the server offers nothing to post-process with: the questions as before", async () => {
    await atImprove(true);
    await waitFor(() =>
      expect(callsOf("getServerState").length).toBeGreaterThan(0),
    );
    await waitFor(() => expect(visibleText()).toContain(Q1));
    expect(visibleText()).toContain(SUB);
    expect(visibleText()).not.toContain(WAITING_LINE);
    expect(primaryNames()).toEqual(["Later"]);
  });

  test("on this computer's way the questions stay", async () => {
    answerStatus(notReady());
    await renderFlow({ at: "postProcessSetup", way: "local" });
    await waitFor(() => expect(visibleText()).toContain(Q1));
    expect(visibleText()).toContain(SUB);
    expect(visibleText()).not.toContain(WAITING_LINE);
    expect(primaryNames()).toEqual(["Later"]);
  });
});
