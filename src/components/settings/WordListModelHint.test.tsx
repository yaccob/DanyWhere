// DanyWhere: the word lists on the Advanced page with a speech model that
// takes no vocabulary (Canary, Parakeet …; sidecar
// qa/2026-11-24_0130_wortlisten-llm-pruefung.md, point 7). The line under
// the heading says what the lists do with the page's model; without
// vocabulary the page offers the LLM check (`word_list_llm_check`), which
// needs a post-processing provider with a model, a button to Whisper Large
// v3 Turbo, which takes them, and without a provider a way to set one up.
// Whom the check asks the backend's rule says (`get_word_list_check_asks`):
// the scope's provider, or the language model of the server in use (user,
// 2026-12-15); each test answers for it. Whether the recognition gets the
// word lists on the way a dictation takes now the backend says too
// (`get_word_list_recognition`, user, 2026-12-22); unless a test answers
// otherwise, as this computer would for the page's model, with words.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, cleanup, screen, within } from "@testing-library/react";
import React, { useState } from "react";
import type { CheckAsks, ModelInfo, WordListRecognition } from "@/bindings";
import type { SettingsLocation } from "@/lib/navigation";
import { WorkflowGuard } from "@/components/shared/WorkflowGuard";
import { SettingsPage } from "../SettingsPage";
import { useModelStore } from "@/stores/modelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const WORK = "profile_1795300000001";
const TURBO_ID = "whisper-large-v3-turbo";
const CANARY = modelInfo("canary-1b-v2", "Canary 1B v2");
const TURBO = modelInfo(TURBO_ID, "Whisper Large v3 Turbo", {
  supports_vocabulary: true,
});

const OPENAI = {
  id: "openai",
  label: "OpenAI",
  base_url: "https://api.openai.com/v1",
};
const APPLE = {
  id: "apple_intelligence",
  label: "Apple Intelligence",
  base_url: "",
};

/** A provider with a model: the LLM check can run. */
const READY = {
  post_process_provider_id: "openai",
  post_process_providers: [OPENAI, APPLE],
  post_process_models: { openai: "gpt-5-mini" },
};
/** A provider without a model: it can't. */
const NOT_READY = { ...READY, post_process_models: {} };

const LINE_USES =
  "Whisper Large v3 Turbo uses the word lists while it recognizes speech.";
const LINE_WITH_LLM =
  "Canary 1B v2 doesn't get the word lists while it recognizes speech. They help only afterwards: in dictations with post-processing the LLM gets them as known terms, and in those without, the name check below corrects names where it's on.";
const LINE_NO_EFFECT =
  "Canary 1B v2 doesn't get the word lists while it recognizes speech, and without post-processing they have no effect.";
const IN_NO_EXIT = "Check names: in 0 exits without post-processing";
const SWITCH_ABOUT =
  "Only in dictations with a word that resembles an entry in your word lists. The whole dictation then goes to “OpenAI”.";
const NEEDS_PROVIDER =
  "Needs a post-processing provider with a model, or a server with a language model that transcribes your dictations.";
const ABOUT_OWN_SERVER =
  "Only in dictations with a word that resembles an entry in your word lists. The whole dictation then goes to the language model of DanyWhere's server.";
const ABOUT_OFFICE =
  "Only in dictations with a word that resembles an entry in your word lists. The whole dictation then goes to the language model of Office.";

/** What the backend's rule answers: the provider, a server, or why
 * nobody. */
const ASKS_OPENAI: CheckAsks = { kind: "provider", provider_id: "openai" };
const ASKS_SERVICE: CheckAsks = {
  kind: "server",
  name: "api.danywhere.net",
  own_service: true,
  provider_id: null,
};
const ASKS_OFFICE: CheckAsks = {
  kind: "server",
  name: "Office",
  own_service: false,
  provider_id: null,
};
const ASKS_NOBODY: CheckAsks = { kind: "missing" };
const NOT_WHILE_NEVER =
  "Not while post-processing is set to “Never”: then nothing goes to a provider.";
const NOT_WITH_APPLE =
  "Not with “Apple Intelligence”: needs another post-processing provider with a model.";
const SET_UP = "Set Up Post-Processing";
const TO_TURBO = "Switch to Whisper Large v3 Turbo";
const TURBO_NOTE =
  "Uses the word lists while it recognizes speech, but transcribes noticeably slower.";

const navigated: SettingsLocation[] = [];

/** The settings window's navigation around the page, as `SettingsWindow` keeps it. */
const Window: React.FC<{ start: SettingsLocation }> = ({ start }) => {
  const [location, setLocation] = useState(start);
  return (
    <SettingsPage
      location={location}
      onNavigate={(next) => {
        navigated.push(next);
        setLocation(next);
      }}
    />
  );
};

const DEFAULTS_ADVANCED: SettingsLocation = {
  kind: "defaults",
  page: "advanced",
};
const WORK_ADVANCED: SettingsLocation = {
  kind: "profile",
  profileId: WORK,
  page: "advanced",
};

/** What this computer answers for the page's model, with words: the
 * backend's word for a model whose files are here and no server in use. */
const answerHere = (
  spec: SettingsSpec,
  models: ModelInfo[],
  start: SettingsLocation,
): WordListRecognition | null => {
  const profile =
    start.kind === "profile"
      ? spec.profiles?.find((p) => p.id === start.profileId)
      : undefined;
  const id = profile?.own?.includes("selected_model")
    ? profile.values?.selected_model
    : spec.defaults?.selected_model;
  const model = models.find((m) => m.id === id);
  if (!model) return null;
  return {
    gets: model.supports_vocabulary ? "yes" : "no",
    by: "this_computer",
    has_words: true,
  };
};

/** The Advanced page at `start` with these settings and speech models. */
const openAdvanced = async (
  spec: SettingsSpec,
  models: ModelInfo[] = [CANARY, TURBO],
  start: SettingsLocation = DEFAULTS_ADVANCED,
  asks: CheckAsks = ASKS_NOBODY,
  recognition: WordListRecognition | null = answerHere(spec, models, start),
) => {
  useModelStore.setState({ models, initialized: true });
  mockCommand("getWordListCheckAsks", () => asks);
  mockCommand("getWordListRecognition", () => recognition);
  mockCommand("getAvailableModels", () => ok(models));
  await renderPage(
    <>
      <Window start={start} />
      <WorkflowGuard />
    </>,
    {
      settings: settingsWith(spec),
      acceptWrites: true,
    },
  );
};

/** The line of the names' check, when the page shows it. */
const checkLine = (): HTMLElement | null =>
  screen.queryAllByTestId("word-list-check-line").filter(isVisible)[0] ?? null;

const button = (name: string): HTMLElement | null =>
  screen.queryAllByRole("button", { name }).filter(isVisible)[0] ?? null;

/** Clicks what the page shows, after checking that it shows it. */
const pressShown = async (element: HTMLElement | null) => {
  expect(element).not.toBeNull();
  await press(element!);
};

beforeEach(() => {
  navigated.length = 0;
});

describe("the line under the word lists' heading", () => {
  test("a model with vocabulary: it uses them, nothing else to offer", async () => {
    await openAdvanced({
      defaults: { selected_model: TURBO_ID, ...NOT_READY },
    });

    expect(visibleText()).toContain(LINE_USES);
    expectSame(checkLine(), null);
    expectSame(button(SET_UP), null);
    expectSame(button(TO_TURBO), null);
    expect(rawTextIn()).toEqual([]);
  });

  test("without vocabulary, with a provider: post-processing, the switch, Whisper", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
    );

    const text = visibleText();
    expect(text).toContain(LINE_WITH_LLM);
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(IN_NO_EXIT);
    expect(text).toContain(SWITCH_ABOUT);
    expect(button(TO_TURBO)).not.toBeNull();
    expect(text).toContain(TURBO_NOTE);
    expectSame(button(SET_UP), null);
    expect(rawTextIn()).toEqual([]);
  });

  test("without vocabulary, without a provider: no effect, the switch off limits, set-up and Whisper", async () => {
    await openAdvanced({
      defaults: { selected_model: CANARY.id, ...NOT_READY },
    });

    const text = visibleText();
    expect(text).toContain(LINE_NO_EFFECT);
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(NEEDS_PROVIDER);
    expect(text).not.toContain(SWITCH_ABOUT);
    expect(button(SET_UP)).not.toBeNull();
    expect(button(TO_TURBO)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("neither an instruction shortcut nor a prompt makes a provider ready", async () => {
    await openAdvanced(
      {
        defaults: {
          selected_model: CANARY.id,
          ...READY,
          post_process_mode: "with_instruction_key",
          post_process_prompt_order: [],
        },
      },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
    );

    expect(visibleText()).toContain(LINE_WITH_LLM);
    expect(checkLine()).not.toBeNull();
  });

  // With post-processing set to "never" nothing goes to a provider, the
  // check neither (sidecar qa 2026-11-26_1841, "Kleinere Folgen"): the line
  // says the lists have no effect, the switch why it can't run, and Set Up
  // Post-Processing leads out of "never".
  test("with post-processing Never: no effect, the switch says why, set-up offered", async () => {
    await openAdvanced(
      {
        defaults: {
          selected_model: CANARY.id,
          ...READY,
          post_process_mode: "never",
        },
      },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      { kind: "never" },
    );

    const text = visibleText();
    expect(text).toContain(LINE_NO_EFFECT);
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(NOT_WHILE_NEVER);
    expect(text).not.toContain(SWITCH_ABOUT);
    expect(button(SET_UP)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("Apple Intelligence: the switch says why it can't", async () => {
    await openAdvanced(
      {
        defaults: {
          selected_model: CANARY.id,
          ...READY,
          post_process_provider_id: APPLE.id,
          post_process_models: { apple_intelligence: "apple-intelligence" },
        },
      },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      { kind: "unsupported", provider_id: APPLE.id },
    );

    const text = visibleText();
    expect(text).toContain(LINE_NO_EFFECT);
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(NOT_WITH_APPLE);
    expect(rawTextIn()).toEqual([]);
  });

  test("a profile's page follows the profile's model and provider", async () => {
    await openAdvanced(
      {
        defaults: { selected_model: TURBO_ID, ...NOT_READY },
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["selected_model", "post_process_provider_id"],
            values: { selected_model: CANARY.id, ...READY },
          },
        ],
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
    );
    mockCommand("getWordListCheckAsks", (scope) =>
      scope.kind === "profile" && scope.id === WORK ? ASKS_OPENAI : ASKS_NOBODY,
    );
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: null,
        text_to: [],
        text_fallback: null,
      });
    });

    expect(visibleText()).toContain(LINE_WITH_LLM);
    expect(checkLine()).not.toBeNull();
    expect(callsOf("getWordListCheckAsks").slice(-1)[0]).toEqual([
      { kind: "profile", id: WORK },
    ]);
  });
});

// DanyWhere (user, 2026-12-08): with a DanyWhere server in use and a model
// of its own chosen, the server post-processes for every profile and gets
// the word lists' terms with each dictation, also where the profile has no
// provider. The line then says what it says with post-processing set up.
// Whom the LLM check asks the backend's rule says; where it names nobody,
// the switch stays off limits.
describe("the line with a model of the DanyWhere server's own", () => {
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  const SERVER_MODEL = {
    ...SERVER,
    server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
  };

  test("without a provider: post-processing gets the lists, and no set-up is offered", async () => {
    await openAdvanced({
      defaults: { selected_model: CANARY.id, ...NOT_READY },
      app: SERVER_MODEL,
    });

    const text = visibleText();
    expect(text).toContain(LINE_WITH_LLM);
    expect(text).not.toContain(LINE_NO_EFFECT);
    // (A boolean, not the element: a failure would print the whole DOM.)
    expect(button(SET_UP) === null).toBe(true);
    expect(button(TO_TURBO)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("the switch of the LLM check needs whom the backend names", async () => {
    await openAdvanced({
      defaults: { selected_model: CANARY.id, ...NOT_READY },
      app: SERVER_MODEL,
    });

    expect(checkLine()).not.toBeNull();
    expect(visibleText()).toContain(NEEDS_PROVIDER);
    expect(visibleText()).not.toContain(SWITCH_ABOUT);
  });

  test("on a profile's page without a provider too", async () => {
    await openAdvanced(
      {
        defaults: { selected_model: CANARY.id, ...NOT_READY },
        profiles: [{ id: WORK, name: "Work" }],
        app: SERVER_MODEL,
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
    );

    expect(visibleText()).toContain(LINE_WITH_LLM);
    expect(button(SET_UP) === null).toBe(true);
    expect(checkLine()).not.toBeNull();
  });

  test("with post-processing Never the lists still have no effect", async () => {
    await openAdvanced({
      defaults: {
        selected_model: CANARY.id,
        ...NOT_READY,
        post_process_mode: "never",
      },
      app: SERVER_MODEL,
    });

    expect(visibleText()).toContain(LINE_NO_EFFECT);
    expect(button(SET_UP)).not.toBeNull();
  });

  test("without a model of the server's in use nothing changes", async () => {
    const others = [
      { ...SERVER, server_post_processing: { kind: "forward" as const } },
      { ...SERVER_MODEL, server_enabled: false },
      { ...SERVER_MODEL, server_address: "" },
    ];
    for (const app of others) {
      await openAdvanced({
        defaults: { selected_model: CANARY.id, ...NOT_READY },
        app,
      });

      const text = visibleText();
      expect(text).toContain(LINE_NO_EFFECT);
      expect(text).toContain(NEEDS_PROVIDER);
      expect(button(SET_UP)).not.toBeNull();
      cleanup();
    }
  });
});

// User, 2026-12-15: the check asks the language model of the server
// that transcribes the dictation (or post-processes it), where the backend's
// rule names it.
describe("the check over the server's language model", () => {
  test("DanyWhere's service: the switch is on offer and names its server", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_SERVICE,
    );

    const text = visibleText();
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(ABOUT_OWN_SERVER);
    expect(text).not.toContain(NEEDS_PROVIDER);
    expect(text).not.toContain("api.danywhere.net");
    expect(rawTextIn()).toEqual([]);
    expect(callsOf("getWordListCheckAsks").slice(-1)[0]).toEqual([
      { kind: "defaults" },
    ]);
  });

  test("another server by its name", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OFFICE,
    );

    expect(checkLine()).not.toBeNull();
    expect(visibleText()).toContain(ABOUT_OFFICE);
    expect(rawTextIn()).toEqual([]);
  });

  test("a server that hands the dictation on names the provider behind it", async () => {
    // The page said only the server's language model, although the server
    // passes the dictation and the key on to the profile's provider.
    const forwards: CheckAsks = { ...ASKS_OFFICE, provider_id: "openai" };
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      forwards,
    );

    const text = visibleText();
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(
      "Only in dictations with a word that resembles an entry in your word lists. The whole dictation then goes to Office, which passes it on to “OpenAI” with your API key for it.",
    );
    expect(text).not.toContain(ABOUT_OFFICE);
    expect(rawTextIn()).toEqual([]);
  });

  test("in a profile the sentence is the same and names no profile", async () => {
    await openAdvanced(
      {
        defaults: { selected_model: CANARY.id, ...READY },
        profiles: [{ id: WORK, name: "Work" }],
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
      { ...ASKS_OFFICE, provider_id: "openai" },
    );
    expect(visibleText()).toContain(
      "Only in dictations with a word that resembles an entry in your word lists. The whole dictation then goes to Office, which passes it on to “OpenAI” with your API key for it.",
    );
  });

  test("an older server says why nobody checks, and what helps", async () => {
    // It said "needs a provider or a server", though both were there: the
    // server can't take the check, and the person keeps the text where it
    // can't, which keeps the provider out too.
    const tooOld: CheckAsks = {
      kind: "server_cant_check",
      name: "Office",
      provider_id: "openai",
    };
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      tooOld,
    );

    const text = visibleText();
    expect(checkLine()).not.toBeNull();
    expect(text).toContain(
      "Not now: Office runs an older version that can't check names, and where the server doesn't post-process you keep the text as dictated. Update the server, or on the page Server set “If the server doesn't post-process” to “Use the configured provider, with a warning”: then “OpenAI” checks them.",
    );
    expect(text).not.toContain(NEEDS_PROVIDER);
    expect(rawTextIn()).toEqual([]);
  });

  test("asks again when the place of a dictation changes", async () => {
    await openAdvanced({
      defaults: { selected_model: CANARY.id, ...NOT_READY },
    });
    expect(checkLine()).not.toBeNull();

    // Signed in meanwhile: the service transcribes now.
    mockCommand("getWordListCheckAsks", () => ASKS_SERVICE);
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: { kind: "danywhere_server" },
        text_to: [],
        text_fallback: null,
      });
    });

    expect(checkLine()).not.toBeNull();
    expect(visibleText()).toContain(ABOUT_OWN_SERVER);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_SERVICE,
    );

    expect(visibleText()).toContain(
      "Nur bei Diktaten mit einem Wort, das einem Eintrag deiner Wortlisten ähnelt. Das ganze Diktat geht dann an das Sprachmodell des Servers von DanyWhere.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the line of the names' check", () => {
  /** A workflow whose end `plain`, reached two ways, and the end `mail`
   * check the names, and whose end `enter` doesn't. */
  const EDITING = {
    exits: [
      {
        id: "x1",
        end: "Ends(plain)",
        steps: [{ do: "recognize" }, { do: "check_names" }],
      },
      {
        id: "x2",
        end: "Ends(plain)",
        steps: [{ do: "recognize" }, { do: "check_names" }],
      },
      {
        id: "x3",
        end: "Ends(mail)",
        steps: [{ do: "recognize" }, { do: "check_names" }],
      },
      {
        id: "x4",
        end: "Ends(enter)",
        steps: [{ do: "recognize" }, { do: "post_process" }],
      },
    ],
  };

  test("counts each end that checks once and leads to the page Workflow", async () => {
    mockCommand("getWorkflowEditing", () => EDITING as never);
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
    );

    expect(visibleText()).toContain(
      "Check names: in 2 exits without post-processing",
    );
    expect(visibleText()).toContain(SWITCH_ABOUT);
    await pressShown(button("Change in the workflow"));
    expect(navigated).toEqual([{ kind: "defaults", page: "workflow" }]);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("on a profile's page it asks the profile's workflow and leads there", async () => {
    mockCommand("getWorkflowEditing", () => EDITING as never);
    await openAdvanced(
      {
        defaults: { selected_model: CANARY.id, ...READY },
        profiles: [{ id: WORK, name: "Work" }],
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
      ASKS_OPENAI,
    );

    const asked = callsOf("getWorkflowEditing");
    expect(asked[asked.length - 1]).toEqual([{ kind: "profile", id: WORK }]);
    await pressShown(button("Change in the workflow"));
    expect(navigated).toEqual([
      { kind: "profile", profileId: WORK, page: "workflow" },
    ]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    mockCommand("getWorkflowEditing", () => EDITING as never);
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
    );

    expect(visibleText()).toContain(
      "Namen prüfen: in 2 Ausgängen ohne Nachbearbeitung",
    );
    expect(button("Im Workflow ändern")).not.toBeNull();
  });
});

describe("Switch to Whisper Large v3 Turbo", () => {
  test("selects it as the defaults' model when it's on disk", async () => {
    await openAdvanced({ defaults: { selected_model: CANARY.id, ...READY } });

    await pressShown(button(TO_TURBO));

    expect(callsOf("downloadModel")).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([
      [{ kind: "defaults" }, "selected_model", TURBO_ID],
    ]);
  });

  test("downloads it first, then selects it for the profile", async () => {
    await openAdvanced(
      {
        defaults: { selected_model: CANARY.id, ...READY },
        profiles: [{ id: WORK, name: "Work" }],
      },
      [CANARY, { ...TURBO, is_downloaded: false }],
      WORK_ADVANCED,
    );

    await pressShown(button(TO_TURBO));

    expect(callsOf("downloadModel")).toEqual([[TURBO_ID]]);
    expect(callsOf("setProfileValue")).toEqual([
      [{ kind: "profile", id: WORK }, "selected_model", TURBO_ID],
    ]);
  });

  test("a voice that stays on this computer stays there, with a file of one's own too", async () => {
    const own = modelInfo("my-canary", "My Canary", { is_custom: true });
    for (const chosen of [`this-computer/${CANARY.id}`, own.id]) {
      await openAdvanced(
        { defaults: { selected_model: chosen, ...READY } },
        [CANARY, own, TURBO],
        DEFAULTS_ADVANCED,
        ASKS_NOBODY,
        { gets: "no", by: "this_computer", has_words: true },
      );
      await pressShown(button(TO_TURBO));
      expect(callsOf("setProfileValue").pop()).toEqual([
        { kind: "defaults" },
        "selected_model",
        `this-computer/${TURBO_ID}`,
      ]);
      cleanup();
    }
  });

  test("isn't offered when the app doesn't list that model", async () => {
    await openAdvanced({ defaults: { selected_model: CANARY.id, ...READY } }, [
      CANARY,
    ]);

    expect(visibleText()).toContain(LINE_WITH_LLM);
    expectSame(button(TO_TURBO), null);
    expect(visibleText()).not.toContain(TURBO_NOTE);
  });
});

describe("Set Up Post-Processing", () => {
  test("turns Never into On Request and opens its page of the defaults", async () => {
    await openAdvanced({
      defaults: {
        selected_model: CANARY.id,
        ...NOT_READY,
        post_process_mode: "never",
      },
    });

    await pressShown(button(SET_UP));

    expect(callsOf("setProfileValue")).toEqual([
      [{ kind: "defaults" }, "post_process_mode", "with_instruction_key"],
    ]);
    expect(navigated).toEqual([{ kind: "defaults", page: "postprocessing" }]);
  });

  test("where that would replace a changed workflow it asks first, and Cancel leaves the page and Never", async () => {
    await openAdvanced({
      defaults: {
        selected_model: CANARY.id,
        ...NOT_READY,
        post_process_mode: "never",
      },
    });
    navigated.length = 0;
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: ["default"],
      follows: [],
      undo: [],
    }));

    await pressShown(button(SET_UP));
    const dialog = screen.getByRole("dialog");
    await press(within(dialog).getByRole("button", { name: "Cancel" }));

    expect(callsOf("setProfileValue")).toEqual([]);
    expect(navigated).toEqual([]);
  });

  test("opens the profile's page, post-processing already allowed", async () => {
    await openAdvanced(
      {
        defaults: {
          selected_model: CANARY.id,
          ...NOT_READY,
          post_process_mode: "always",
        },
        profiles: [{ id: WORK, name: "Work" }],
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
    );

    await pressShown(button(SET_UP));

    expect(callsOf("setProfileValue")).toEqual([]);
    expect(navigated).toEqual([
      { kind: "profile", profileId: WORK, page: "postprocessing" },
    ]);
    // A profile's page has no setup: the defaults' page later shows its
    // card, not questions left open from here (sidecar qa 2026-11-26_2250,
    // D, N15).
    expect(usePostProcessSetupStore.getState().editing).toBe(false);
  });
});

describe("in German", () => {
  test("every text of the three states is translated", async () => {
    await switchTestLanguage("de");
    await openAdvanced({
      defaults: { selected_model: CANARY.id, ...NOT_READY },
    });

    const text = visibleText();
    expect(text).toContain(
      "Canary 1B v2 bekommt die Wortlisten beim Erkennen nicht, und ohne Nachbearbeitung wirken sie nicht.",
    );
    expect(text).toContain("Namen prüfen: in 0 Ausgängen ohne Nachbearbeitung");
    expect(text).toContain(
      "Braucht einen Anbieter für die Nachbearbeitung mit einem Modell oder einen Server mit Sprachmodell, der deine Diktate schreibt.",
    );
    expect(button("Nachbearbeitung einrichten")).not.toBeNull();
    expect(button("Zu Whisper Large v3 Turbo wechseln")).not.toBeNull();
    expect(text).not.toContain(SET_UP);
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-22): the hint follows what the recognition gets
// on the way a dictation takes now (`get_word_list_recognition`), not the
// model's word on this computer alone, and warns only where the scope has
// words to lose.
describe("by what the recognition gets on its way", () => {
  const TURBO_ON_SERVER =
    "Whisper Large v3 Turbo doesn't get the word lists while it recognizes speech. They help only afterwards: in dictations with post-processing the LLM gets them as known terms, and in those without, the name check below corrects names where it's on.";
  const CANARY_USES =
    "Canary 1B v2 uses the word lists while it recognizes speech.";
  const UNKNOWN =
    "Whether Canary 1B v2 gets the word lists while it recognizes speech isn't known: the server doesn't say.";

  test("without words no warning, but the check is on offer", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
      { gets: "no", by: "this_computer", has_words: false },
    );

    const text = visibleText();
    expect(text).not.toContain(LINE_WITH_LLM);
    expect(text).not.toContain(LINE_NO_EFFECT);
    expectSame(button(TO_TURBO), null);
    expect(checkLine()).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("Whisper on a DanyWhere server gets none: the hint, no switch to Whisper", async () => {
    await openAdvanced(
      { defaults: { selected_model: TURBO_ID, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
      { gets: "no", by: "danywhere_server", has_words: true },
    );

    const text = visibleText();
    expect(text).toContain(TURBO_ON_SERVER);
    expect(text).not.toContain(LINE_USES);
    expectSame(button(TO_TURBO), null);
    expect(checkLine()).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("a model the Sharplight server gives them to uses them: no hint, no check", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_SERVICE,
      { gets: "yes", by: "sharplight_server", has_words: true },
    );

    const text = visibleText();
    expect(text).toContain(CANARY_USES);
    expect(text).not.toContain(LINE_NO_EFFECT);
    expectSame(checkLine(), null);
    expectSame(button(TO_TURBO), null);
    expectSame(button(SET_UP), null);
  });

  test("where the server doesn't say: that it isn't known, no buttons, the check on offer", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_SERVICE,
      { gets: "unknown", by: "sharplight_server", has_words: true },
    );

    const text = visibleText();
    expect(text).toContain(UNKNOWN);
    expectSame(button(TO_TURBO), null);
    expectSame(button(SET_UP), null);
    expect(checkLine()).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("without a provider but with a server for the check, the lists have an effect", async () => {
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...NOT_READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_SERVICE,
    );

    const text = visibleText();
    expect(text).toContain(LINE_WITH_LLM);
    expect(text).not.toContain(LINE_NO_EFFECT);
  });

  test("asks for the page's scope", async () => {
    await openAdvanced(
      {
        defaults: { selected_model: TURBO_ID, ...NOT_READY },
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["selected_model"],
            values: { selected_model: CANARY.id },
          },
        ],
      },
      [CANARY, TURBO],
      WORK_ADVANCED,
    );

    expect(callsOf("getWordListRecognition").slice(-1)[0]).toEqual([
      { kind: "profile", id: WORK },
    ]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await openAdvanced(
      { defaults: { selected_model: CANARY.id, ...READY } },
      [CANARY, TURBO],
      DEFAULTS_ADVANCED,
      ASKS_OPENAI,
      { gets: "unknown", by: "sharplight_server", has_words: true },
    );
    expect(visibleText()).toContain(
      "Ob Canary 1B v2 die Wortlisten beim Erkennen bekommt, ist nicht bekannt: Der Server sagt es nicht.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
