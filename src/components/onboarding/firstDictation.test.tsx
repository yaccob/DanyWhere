// DanyWhere: the onboarding's side of the way from the sign-in to the first
// dictation, from the choice of DanyWhere's server to the last page. The
// backend's answers are those the Rust test of the whole way saw from the
// app's own code against a service built for the test
// (src-tauri/src/first_dictation_tests/), kept in one table that both read,
// so the window and the backend can't drift apart.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, screen, waitFor } from "@testing-library/react";
import type {
  AppSettings,
  PreviewUnavailable,
  ServerSignInState,
  ServerState,
} from "@/bindings";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore } from "./onboardingStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, setBackendSettings } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  answerLocalModel,
  answerStatus,
  askForLessMotion,
  localModel as localModelStatus,
  notReady,
} from "@/test/postProcessSetupFixtures";
import theWay from "../../../src-tauri/src/first_dictation_tests/the_way.json";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

/** The name the link gives the test service, where the table says
 * `{server}`. */
const HOST = "127.0.0.1";

const window_ = theWay.window;
const signInState = (name: keyof typeof window_): ServerSignInState =>
  structuredClone(window_[name]) as unknown as ServerSignInState;
const serverState = (name: keyof typeof window_): ServerState => {
  const state = structuredClone(window_[name]) as unknown as ServerState;
  return state.server === "{server}" ? { ...state, server: HOST } : state;
};
const PROVIDER = theWay.service.providers[0];
const SPEECH_MODEL = window_.speech_model;

const ON_SERVER = "On DanyWhere's server";
const YOU_RE_IN = "You're in";
const ALMOST = "Almost there";

/** The models the window lists: the server's writer, without its files. */
const models = () => [
  modelInfo(SPEECH_MODEL, "Parakeet Ultra", { is_downloaded: false }),
];

interface Backend {
  /** From now on the backend answers as at this point of the way. */
  at: (signIn: keyof typeof window_, state: keyof typeof window_) => void;
  /** The settings the backend holds now, after `change`. */
  change: (change: Partial<AppSettings>) => Promise<void>;
  completed: () => number;
}

/** The backend as the onboarding meets it, at the start of the way. */
const renderWay = async (): Promise<Backend> => {
  let signInNow = signInState("signed_out");
  let stateNow = serverState("before_sign_in");
  let completed = 0;
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => true);
  mockCommand("getSpeechDevices", async () => ({ devices: [], gpu: false }));
  mockCommand("getAvailableAccelerators", async () => ({ transcribe: [] }));
  mockCommand(
    "getLivePreviewUnavailable",
    async (): Promise<PreviewUnavailable> => "no_model",
  );
  mockCommand("getServerSignIn", async () => signInNow);
  mockCommand("getServerState", async () => stateNow);
  mockCommand("startServerSignIn", async () => {
    signInNow = signInState("signing_in");
    return ok(null);
  });
  mockCommand("chooseServerModel", async () => ok(SPEECH_MODEL));
  mockCommand("getAvailableModels", async () => ok(models()));
  useModelStore.setState({
    models: models(),
    initialized: true,
    loading: false,
  });
  useOnboardingStore
    .getState()
    .set({ step: "where", languages: theWay.person.languages, way: null });
  let settings = settingsWith({
    app: { onboarding_completed: false, server_kind: "danywhere" },
  });
  // The backend keeps what the screens write, as the app's settings do.
  const write = (change: Partial<AppSettings>) => {
    settings = { ...settings, ...change } as AppSettings;
    setBackendSettings(settings);
    return ok(null);
  };
  mockCommand("changeServerKindSetting", async (kind) =>
    write({ server_kind: kind }),
  );
  mockCommand("changeServerEnabledSetting", async (enabled) =>
    write({ server_enabled: enabled }),
  );
  await renderPage(
    <OnboardingFlow onComplete={() => (completed += 1)} serverRecheckMs={20} />,
    { settings },
  );
  return {
    at: (signIn, state) => {
      signInNow = signInState(signIn);
      stateNow = serverState(state);
    },
    change: async (change) => {
      write(change);
      await act(() => useSettingsStore.getState().refreshSettings());
    },
    completed: () => completed,
  };
};

const button = (name: string) => screen.queryByRole("button", { name });
const step = () => useOnboardingStore.getState().step;

beforeEach(() => {
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
});

afterEach(() => {
  useOnboardingStore.getState().reset(false);
});

describe("onboarding › the way from the sign-in to the first dictation", () => {
  const throughToTheEnd = async (backend: Backend) => {
    // DanyWhere's server is ready: the backend chose its models.
    await waitFor(() => expect(visibleText()).toContain(YOU_RE_IN));
    await waitFor(() => expect(callsOf("chooseServerModel").length).toBe(1));
    expect(useModelStore.getState().currentModel).toBe(SPEECH_MODEL);
    await backend.change({
      selected_model: SPEECH_MODEL,
      server_post_processing: {
        kind: "model",
        id: window_.post_process_model,
      },
    } as Partial<AppSettings>);
    await press(button("Continue")!);
    expect(step()).toBe("demo");

    await press(button("Try it yourself")!);
    expect(step()).toBe("try");
    const restore = askForLessMotion();
    try {
      await waitFor(() => expect(button("Skip")).not.toBeNull());
      answerStatus(notReady());
      answerLocalModel(localModelStatus());
      await press(button("Skip")!);
      await waitFor(() => expect(step()).toBe("postProcessSetup"));
    } finally {
      restore();
    }
    await waitFor(() =>
      expect(visibleText()).toContain("On the server: Gemma 4 26B"),
    );
    await press(button("Continue")!);
    expect(step()).toBe("done");

    await press(button("Done")!);
    await waitFor(() => expect(callsOf("completeOnboarding").length).toBe(1));
    expect(backend.completed()).toBe(1);
    expect(callsOf("setActiveModel").length).toBe(0);
    expect(rawTextIn()).toEqual([]);
  };

  /** From the choice of the server to the press on the provider's button. */
  const toTheBrowser = async () => {
    const backend = await renderWay();
    await waitFor(() =>
      expect(
        screen.queryByRole("radio", { name: new RegExp(ON_SERVER) }),
      ).not.toBeNull(),
    );
    await press(screen.getByRole("radio", { name: new RegExp(ON_SERVER) }));
    await press(button("Continue")!);
    expect(step()).toBe("signIn");
    expect(callsOf("changeServerKindSetting")).toEqual([["sharplight"]]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([[true]]);

    const signInButton = `Sign in with ${PROVIDER.name}`;
    await waitFor(() => expect(button(signInButton)).not.toBeNull());
    expect(button("Continue")!.hasAttribute("disabled")).toBe(true);
    await press(button(signInButton)!);
    expect(callsOf("startServerSignIn").map(([id]) => id)).toEqual([
      PROVIDER.id,
    ]);
    return backend;
  };

  test("let in at once: from the server's card to the last page", async () => {
    const backend = await toTheBrowser();
    backend.at("let_in", "connected");
    await act(async () => {
      emitEvent("serverSignInFinished", {
        provider: PROVIDER.id,
        error: null,
      });
    });
    await throughToTheEnd(backend);
  });

  test("let in later: Almost there, then You're in by itself, and on to the last page", async () => {
    const backend = await toTheBrowser();
    backend.at("not_let_in", "waiting");
    await act(async () => {
      emitEvent("serverSignInFinished", {
        provider: PROVIDER.id,
        error: "not_unlocked",
      });
    });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    expect(callsOf("chooseServerModel").length).toBe(0);

    // The server lets the person in; the window asks again by itself.
    backend.at("let_in", "connected");
    await throughToTheEnd(backend);
  });
});
