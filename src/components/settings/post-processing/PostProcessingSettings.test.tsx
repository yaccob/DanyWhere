// DanyWhere: the Post Process page ordered by When, With What, Prompts,
// Context and Limits (sidecar qa 2026-12-02_2350, V4). When and Limits:
// PostProcessMode.test.tsx; the setup's questions and cards:
// setup/PostProcessSetup.test.tsx. Here: the page's order, the connected
// setup as one line with "Change …", a profile's provider folded away while
// it follows the defaults, the prompts as rows, and the context's numbers
// in one row with the exceptions folded away.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { AppSettings, LLMPrompt, PromptOrderEntry } from "@/bindings";
import { PostProcessingSettings } from "./PostProcessingSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { STORED_SECRET } from "@/lib/storedSecret";
import { press, renderPage, settle } from "@/test/render";
import { recordScrolls } from "@/test/prototypes";
import {
  isVisible,
  rawTextIn,
  readableTexts,
  visibleText,
} from "@/test/visible";
import {
  answerLocalModels,
  answerRecipients,
  answerStatus,
  localModel,
  notReady,
  ready,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type { SettingsSpec } from "@/test/fixtures";
import { expectSame } from "@/test/same";
import { OpenManualProvider } from "@/hooks/useOpenManual";

const WORK = "profile_1795300000001";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

const renderWith = async (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<PostProcessingSettings />, {
    settings: setupSettings(null, spec, { finished: true }),
    scope,
    acceptWrites: true,
  });

// When (the mode) and Limits (the time limit) are the page Workflow's.
describe("the page in four sections", () => {
  test("With What, Prompts, Context, Collected Context", async () => {
    answerStatus(notReady());
    await renderWith();
    expect(
      screen
        .getAllByRole("heading", { level: 2 })
        .map((heading) => heading.textContent),
    ).toEqual([
      "With What",
      "Prompts",
      "Context from Earlier Dictations",
      "Pieces",
    ]);
    expect(rawTextIn()).toEqual([]);
  });
});

// Connected, the setup is one line (V4, "Womit"); "Change …" opens what
// the page showed before: the card, the questions again, the provider form.
describe("With What, connected", () => {
  const ANTHROPIC = ready({
    provider_id: "anthropic",
    model: "claude-haiku-5-5",
    way: { kind: "guided_key", provider: "anthropic" },
  });

  test("one line: connected, the model, Try it and Change …", async () => {
    answerStatus(ANTHROPIC);
    await renderWith();

    const text = visibleText();
    expect(text).toContain("Connected to “Anthropic”");
    expect(text).toContain("claude-haiku-5-5");
    expect(button("Try it")).not.toBeNull();
    const change = button("Change …")!;
    expect(change.getAttribute("aria-expanded")).toBe("false");
    expect(text).not.toContain("Model: claude-haiku-5-5");
    expectSame(button("Disconnect"), null);
    expectSame(button("Answer the questions again"), null);
    expect(text).not.toContain("API Key");
    expect(rawTextIn()).toEqual([]);
  });

  test("a way that picks its model says so in the line", async () => {
    answerStatus(ready());
    await renderWith();
    expect(visibleText()).toContain("Connected to “OpenRouter”");
    expect(visibleText()).toContain("DanyWhere picks the model.");
    expectSame(button("Credit"), null);
  });

  test("Change … opens the card, the questions again and Advanced", async () => {
    answerStatus(ANTHROPIC);
    await renderWith();

    await press(button("Change …")!);
    expect(button("Change …")!.getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain("Model: claude-haiku-5-5");
    expect(button("Disconnect")).not.toBeNull();
    expect(button("Answer the questions again")).not.toBeNull();
    // Try it once, not twice.
    expect(screen.getAllByRole("button", { name: "Try it" })).toHaveLength(1);

    await press(button("Advanced")!);
    expect(visibleText()).toContain("API Key");

    // Closing it again folds the provider form away too.
    await press(button("Change …")!);
    expect(visibleText()).not.toContain("API Key");
    expectSame(button("Disconnect"), null);
  });

  test("Try it in the line shows the sample under it", async () => {
    answerStatus(ANTHROPIC);
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "claude-haiku-5-5",
        millis: 2100,
      }),
    );
    await renderWith();
    await press(button("Try it")!);
    expect(callsOf("runPostProcessSample")).toHaveLength(1);
    expect(visibleText()).toContain(
      "Result: “So I'll send you that tomorrow, okay?”",
    );
    expect(button("Change …")!.getAttribute("aria-expanded")).toBe("false");
  });
});

// A profile's page has no setup; its provider form is folded away while it
// follows the defaults' provider, and open where it has one of its own.
describe("With What on a profile's page", () => {
  const providerToggle = () =>
    screen.getByRole("button", { name: /^Provider/ });

  test("folded while it follows the defaults, with the provider beside it", async () => {
    answerStatus(notReady());
    await renderWith(
      {
        defaults: {
          post_process_provider_id: "anthropic",
          post_process_models: { anthropic: "claude-haiku-5-5" },
        },
        profiles: [{ id: WORK, name: "Work" }],
      },
      { kind: "profile", id: WORK },
    );
    expect(providerToggle().getAttribute("aria-expanded")).toBe("false");
    expect(visibleText()).toContain("Anthropic · claude-haiku-5-5");
    expect(visibleText()).not.toContain("API Key");
    expect(visibleText()).not.toContain("Improve Your Texts");

    await press(providerToggle());
    expect(providerToggle().getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain("API Key");
  });

  test("the provider's form says where the dictations go", async () => {
    answerStatus(notReady());
    answerRecipients();
    await renderWith(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_provider_id"],
            values: { post_process_provider_id: "groq" },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(visibleText()).toContain(
      "Your dictations go to “Groq”, United States, for post-processing.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("open by itself where the profile has a provider value of its own", async () => {
    answerStatus(notReady());
    await renderWith(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_provider_id"],
            values: { post_process_provider_id: "groq" },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(providerToggle().getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain("API Key");
  });
});

// DanyWhere (user, 2026-12-08, "93: a" and "92: a"): while a model of a
// DanyWhere server's own post-processes (`serverModelInUse`), a profile's
// page names the server above its provider, with the card the defaults'
// page shows, and says what the profile's provider is for then where it is
// ready: it steps in when the server doesn't post-process, or it isn't
// asked for dictations. Without such a model the page is as it was.
describe("With What on a profile's page, with a model of the DanyWhere server's own", () => {
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  const SERVER_MODEL = {
    ...SERVER,
    server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
  };
  const WAY_BACK = {
    server_post_processing_fallback: "profile_provider" as const,
  };
  const ON_SERVER = "On the server: Gemma 4 12B";
  const EVERY_PROFILE =
    "When a dictation is post-processed, the server does it with this model, in every profile.";
  const PROVIDER_ROW = "Anthropic · claude-haiku-5-5";
  /** A provider with its model and key: post-processing can run with it. */
  const READY = {
    post_process_provider_id: "anthropic",
    post_process_models: { anthropic: "claude-haiku-5-5" },
    post_process_api_keys: { anthropic: "sk-ant-test" },
  };
  /** The same without its key: not ready. */
  const WITHOUT_KEY = { ...READY, post_process_api_keys: {} };

  /** The page of the profile Work, which follows the defaults' provider. */
  const profilePage = async (
    app: Partial<AppSettings>,
    defaults: SettingsSpec["defaults"] = READY,
  ) => {
    answerStatus(notReady());
    // The app knows the model the server names by its id.
    answerLocalModels([localModel()]);
    return renderWith(
      { defaults, profiles: [{ id: WORK, name: "Work" }], app },
      { kind: "profile", id: WORK },
    );
  };

  test("names the server above the profile's provider", async () => {
    await profilePage(SERVER_MODEL);

    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(EVERY_PROFILE);
    // The profile's provider row stays, below it.
    expect(text).toContain(PROVIDER_ROW);
    expect(text.indexOf(ON_SERVER)).toBeLessThan(text.indexOf(PROVIDER_ROW));
    // No setup on a profile's page, as before.
    expect(text).not.toContain("Improve Your Texts");
    expect(text).not.toContain("No provider is set up besides the server.");
    expect(rawTextIn()).toEqual([]);
  });

  test("a ready provider that is the way back steps in", async () => {
    await profilePage({ ...SERVER_MODEL, ...WAY_BACK });

    const text = visibleText();
    expect(text).toContain(
      "“Anthropic” steps in when the server doesn't post-process.",
    );
    expect(text).not.toContain("isn't asked to post-process");
    expect(rawTextIn()).toEqual([]);
  });

  test("a ready provider without the way back isn't asked", async () => {
    const stored: Partial<AppSettings>[] = [
      {},
      { server_post_processing_fallback: "keep_text" },
    ];
    for (const fallback of stored) {
      await profilePage({ ...SERVER_MODEL, ...fallback });
      const text = visibleText();
      expect(text).toContain(
        "“Anthropic” isn't asked to post-process dictations while the server post-processes.",
      );
      expect(text).not.toContain("steps in when the server");
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("a provider that isn't ready gets neither sentence", async () => {
    await profilePage({ ...SERVER_MODEL, ...WAY_BACK }, WITHOUT_KEY);

    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(PROVIDER_ROW);
    expect(text).not.toContain("steps in when the server");
    expect(text).not.toContain("isn't asked to post-process");
  });

  test("the profile's own provider is the one named", async () => {
    answerStatus(notReady());
    answerLocalModels([localModel()]);
    await renderWith(
      {
        defaults: READY,
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: [
              "post_process_provider_id",
              "post_process_models",
              "post_process_api_keys",
            ],
            values: {
              post_process_provider_id: "groq",
              post_process_models: { groq: "llama-4-70b" },
              post_process_api_keys: { groq: "gsk-test" },
            },
          },
        ],
        app: { ...SERVER_MODEL, ...WAY_BACK },
      },
      { kind: "profile", id: WORK },
    );

    const text = visibleText();
    expect(text).toContain(
      "“Groq” steps in when the server doesn't post-process.",
    );
    expect(text).not.toContain("Anthropic steps in");
    expect(rawTextIn()).toEqual([]);
  });

  test("without a model of the server's in use the page is as before", async () => {
    const others: Partial<AppSettings>[] = [
      {},
      { ...SERVER, server_post_processing: { kind: "off" } },
      { ...SERVER, server_post_processing: { kind: "forward" } },
      { ...SERVER_MODEL, server_enabled: false },
      { ...SERVER_MODEL, server_address: "" },
    ];
    for (const app of others) {
      await profilePage({ ...app, ...WAY_BACK });
      const text = visibleText();
      expect(text).toContain(PROVIDER_ROW);
      expect(text).not.toContain("On the server");
      expect(text).not.toContain(EVERY_PROFILE);
      expect(text).not.toContain("steps in when the server");
      expect(text).not.toContain("isn't asked to post-process");
      cleanup();
    }
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await profilePage({ ...SERVER_MODEL, ...WAY_BACK });
    const text = visibleText();
    expect(text).toContain("Auf dem Server: Gemma 4 12B");
    expect(text).toContain(
      "„Anthropic“ springt ein, wenn der Server nicht nachbearbeitet.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// The prompts as rows (V4, "Prompts"): no text preview; the length instead,
// the warning as a badge, a pencil that opens the editor under the row.
describe("Prompts as rows", () => {
  const LONG = "Correct the punctuation. ".repeat(190).trim();
  const PROMPTS: LLMPrompt[] = [
    { id: "prompt_1795300000001", name: "Dictation (DE/EN)", prompt: LONG },
    {
      id: "prompt_1795300000002",
      name: "Old Style",
      prompt: "Improve this: ${output}",
    },
    { id: "prompt_1795300000003", name: "Short", prompt: "Fix typos." },
  ];
  const ORDER: PromptOrderEntry[] = [
    { id: "prompt_1795300000001", active: true },
    { id: "prompt_1795300000002", active: true },
    { id: "prompt_1795300000003", active: false },
  ];
  const withPrompts = () =>
    renderWith({
      defaults: { post_process_prompt_order: ORDER },
      app: { post_process_prompts: PROMPTS },
    });

  test("name, length and number, without the text", async () => {
    answerStatus(notReady());
    await withPrompts();

    const text = visibleText();
    expect(text).toContain("Dictation (DE/EN)");
    expect(text).toContain(`${LONG.length} characters`);
    expect(text).toContain("10 characters");
    expect(text).not.toContain("Correct the punctuation.");
    expect(text).not.toContain("Fix typos.");
    expect(
      screen.getByRole("checkbox", { name: "Active: Short" }),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("a prompt that runs alone carries a badge, not a box", async () => {
    answerStatus(notReady());
    await withPrompts();
    const RUNS_ALONE =
      "This prompt still contains ${output}, so it runs alone: while it is active, the other active prompts are left out.";
    expect(visibleText()).toContain("Runs alone");
    expect(visibleText()).not.toContain(RUNS_ALONE);
    const badge = screen.getByText("Runs alone");
    await act(async () => {
      fireEvent.pointerDown(badge);
    });
    await settle();
    expect(readableTexts().join(" ")).toContain(RUNS_ALONE);
  });

  test("the pencil opens the editor under its row", async () => {
    answerStatus(notReady());
    await withPrompts();
    await press(button("Edit “Short”")!);
    const label = screen.getByDisplayValue("Short");
    expect(isVisible(label)).toBe(true);
    expect(screen.getByDisplayValue("Fix typos.")).toBeTruthy();
    expect(button("Update Prompt")).not.toBeNull();
  });

  test("Active still changes the profile's order", async () => {
    answerStatus(notReady());
    await withPrompts();
    await press(screen.getByRole("checkbox", { name: "Active: Short" }));
    const writes = callsOf("setProfileValue").filter(
      ([, field]) => field === "post_process_prompt_order",
    );
    expect(writes).toHaveLength(1);
    expect(writes[0][2]).toEqual([
      { id: "prompt_1795300000001", active: true },
      { id: "prompt_1795300000002", active: true },
      { id: "prompt_1795300000003", active: true },
    ]);
  });

  // A typed place goes through the profile's order like Active does: the
  // order written is the one the list shows next.
  test("a typed place saves the order the list shows", async () => {
    answerStatus(notReady());
    await withPrompts();
    const place = screen.getByRole("textbox", {
      name: "Place of “Old Style”",
    }) as HTMLInputElement;
    expect(place.value).toBe("2");
    // Where the row stands when it is scrolled into view: in its new place,
    // which the page shows only once it saved the order.
    const scrolledAt: number[] = [];
    const stopRecording = recordScrolls((element) =>
      scrolledAt.push(
        [...document.querySelectorAll("li")].indexOf(element as HTMLLIElement),
      ),
    );
    try {
      await act(async () => {
        place.focus();
        fireEvent.change(place, { target: { value: "1" } });
        fireEvent.keyDown(place, { key: "Enter", code: "Enter" });
      });
      await settle();
    } finally {
      stopRecording();
    }
    expect(scrolledAt).toEqual([0]);
    const writes = callsOf("setProfileValue").filter(
      ([, field]) => field === "post_process_prompt_order",
    );
    expect(writes).toHaveLength(1);
    expect(writes[0][2]).toEqual([
      { id: "prompt_1795300000002", active: true },
      { id: "prompt_1795300000001", active: true },
      { id: "prompt_1795300000003", active: false },
    ]);
    const names = [...document.querySelectorAll("li span.truncate")].map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["Old Style", "Dictation (DE/EN)", "Short"]);
    const moved = screen.getByRole("textbox", {
      name: "Place of “Old Style”",
    }) as HTMLInputElement;
    expect(moved.value).toBe("1");
    expect(document.activeElement === moved).toBe(true);
  });

  test("German: Zeichen and Läuft allein", async () => {
    await switchTestLanguage("de");
    answerStatus(notReady());
    await withPrompts();
    expect(visibleText()).toContain(`${LONG.length} Zeichen`);
    expect(visibleText()).toContain("Läuft allein");
    expect(rawTextIn()).toEqual([]);
  });
});

// A page of the defaults speaks of the defaults where a profile's page
// speaks of the profile.
describe("the page's sentences name the layer it shows", () => {
  const PROFILE: Scope = { kind: "profile", id: WORK };
  const show = async (scope: Scope) => {
    cleanup();
    answerStatus(notReady());
    await renderWith(
      {
        defaults: {
          post_process_prompt_order: [
            { id: "prompt_1795300000001", active: false },
          ],
        },
        profiles: [{ id: WORK, name: "Work" }],
        app: {
          post_process_prompts: [
            { id: "prompt_1795300000001", name: "Grammar", prompt: "Fix it." },
          ],
        },
      },
      scope,
    );
  };
  const infoOf = async (title: string) => {
    const heading = screen.getByRole("heading", { level: 2, name: title });
    await act(async () => {
      fireEvent.pointerDown(
        within(heading.parentElement!).getByRole("button", {
          name: `More information ${title}`,
        }),
      );
    });
    await settle();
    return readableTexts().join(" ");
  };

  test("no prompt active", async () => {
    await show(DEFAULTS_SCOPE);
    expect(visibleText()).toContain(
      "No prompt is active in the defaults, so post-processing has nothing to do.",
    );
    expect(/this profile/i.test(visibleText())).toBe(false);
    await show(PROFILE);
    expect(visibleText()).toContain("No prompt is active in this profile");
  });

  test("the info beside Prompts", async () => {
    await show(DEFAULTS_SCOPE);
    const defaults = await infoOf("Prompts");
    expect(defaults).toContain(
      "is set here for every profile without a choice of its own",
    );
    expect(defaults).not.toContain("belongs to the profile");
    await show(PROFILE);
    expect(await infoOf("Prompts")).toContain("belongs to the profile");
  });

  test("the info beside Pieces names no profile on either page", async () => {
    for (const scope of [DEFAULTS_SCOPE, PROFILE]) {
      await show(scope);
      const info = await infoOf("Pieces");
      expect(info).toContain("to whatever provider post-processes it");
      expect(info).not.toContain("the profile uses");
    }
  });
});

// The context's three numbers in one row, the privacy note behind an "i",
// the exceptions and window titles folded away unless they need something.
describe("Context", () => {
  const CONTEXT = "Context from Earlier Dictations";
  // It names both places earlier dictations can come from (sidecar qa
  // 2026-12-08_1554, part A).
  const PRIVACY =
    "Earlier dictations from the same window go to the post-processing provider along with the current one, including dictations that were never post-processed. With “the Same App” chosen, so do dictations from the app's other windows. The History marks every entry that went out this way.";
  // Its name ends with the excluded apps, when there are any.
  const exceptions = () =>
    screen.getByRole("button", { name: /^Exceptions and Window Titles/ });

  test("the privacy note is behind the title's info", async () => {
    answerStatus(notReady());
    await renderWith();
    expect(visibleText()).not.toContain(PRIVACY);
    const heading = screen.getByRole("heading", { level: 2, name: CONTEXT });
    const info = within(heading.parentElement!).getByRole("button", {
      name: `More information ${CONTEXT}`,
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    await settle();
    expect(readableTexts().join(" ")).toContain(PRIVACY);
  });

  test("the three numbers show in one row", async () => {
    answerStatus(notReady());
    await renderWith();
    const age = screen.getByDisplayValue("10");
    const row = age.closest("[data-context-limits]")!;
    expect(row).not.toBeNull();
    expect(within(row as HTMLElement).getByDisplayValue("3")).toBeTruthy();
    expect(within(row as HTMLElement).getByDisplayValue("4000")).toBeTruthy();
    const text = visibleText(row);
    expect(text).toContain("Age Limit");
    expect(text).toContain("Earlier Dictations");
    expect(text).toContain("Characters");
  });

  test("exceptions and window titles are folded away", async () => {
    answerStatus(notReady());
    await renderWith();
    expect(exceptions().getAttribute("aria-expanded")).toBe("false");
    expect(visibleText()).not.toContain("Excluded Apps");
    await press(exceptions());
    expect(exceptions().getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain("Excluded Apps");
  });

  test("open by itself when an app waits for Allow …", async () => {
    answerStatus(notReady());
    mockCommand("getWindowTitleAccess", async () => ({
      supported: true,
      accessibility: false,
      apps: [
        {
          bundle_id: "com.apple.Terminal",
          name: "Terminal",
          running: true,
          status: "not_asked",
        },
      ],
    }));
    await renderWith();
    expect(exceptions().getAttribute("aria-expanded")).toBe("true");
    expect(button("Allow…")).not.toBeNull();
  });

  test("a profile's own excluded apps open it on the profile's page", async () => {
    answerStatus(notReady());
    await renderWith(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["context_excluded_apps"],
            values: { context_excluded_apps: ["Signal"] },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );
    expect(exceptions().getAttribute("aria-expanded")).toBe("true");
  });
});

// Where earlier dictations come from (sidecar qa 2026-12-08_1554, part A;
// the user's "86: a"): the same window, as before, or the same app with all
// its windows. A value of the profile like the section's other four; the
// same window out of the box.
describe("Context: where earlier dictations come from", () => {
  const ROW = "Earlier Dictations From";
  const WINDOW = "the Same Window";
  const APP = "the Same App";
  const HINT =
    "Then dictations from other windows of this app go along too, for example from another tab, chat or document.";
  const NO_TITLES =
    "On this system, DanyWhere so far only knows the titles of its own windows, so dictations into other apps have no context.";
  const work: SettingsSpec = { profiles: [{ id: WORK, name: "Work" }] };
  const inWork: Scope = { kind: "profile", id: WORK };

  /** The writes of the place, as `set_profile_value` got them. */
  const placeWrites = () =>
    callsOf("setProfileValue").filter(([, field]) => field === "context_scope");
  /** How often `text` shows on the page. */
  const shown = (text: string) => visibleText().split(text).length - 1;
  /** The selection that shows `name`, or the entry `name` of the open
   * list; null where neither is. */
  const shownOrOffered = (name: string): HTMLElement | null =>
    screen
      .queryAllByRole("combobox")
      .find((field) => field.textContent === name) ??
    screen.queryByRole("option", { name });

  test("the section's first row, the same window out of the box", async () => {
    answerStatus(notReady());
    await renderWith();
    const text = visibleText();
    const row = text.indexOf(ROW);
    expect(row).toBeGreaterThan(
      text.indexOf("Context from Earlier Dictations"),
    );
    expect(row).toBeLessThan(text.indexOf("Age Limit"));
    expect(shownOrOffered(WINDOW)).not.toBeNull();
    expectSame(shownOrOffered(APP), null);
    expect(shown(HINT)).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("the same app is chosen for the defaults, and says what goes along", async () => {
    answerStatus(notReady());
    await renderWith();
    await press(shownOrOffered(WINDOW)!);
    await press(shownOrOffered(APP)!);
    expect(placeWrites()).toEqual([[DEFAULTS_SCOPE, "context_scope", "app"]]);
    expect(shownOrOffered(APP)).not.toBeNull();
    expect(shown(HINT)).toBe(1);
    expect(rawTextIn()).toEqual([]);
  });

  test("a profile takes the same app as a value of its own", async () => {
    answerStatus(notReady());
    await renderWith(work, inWork);
    expect(shown(HINT)).toBe(0);
    await press(shownOrOffered(WINDOW)!);
    await press(shownOrOffered(APP)!);
    expect(placeWrites()).toEqual([[inWork, "context_scope", "app"]]);
    const text = visibleText();
    expect(shown(HINT)).toBe(1);
    expect(text).toContain(`Default: ${WINDOW}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("under the defaults, a profile with the same app shows its own choice", async () => {
    answerStatus(notReady());
    await renderWith({
      profiles: [
        {
          id: WORK,
          name: "Work",
          own: ["context_scope"],
          values: { context_scope: "app" },
        },
      ],
    });
    expect(shownOrOffered(WINDOW)).not.toBeNull();
    expect(shownOrOffered(APP)).not.toBeNull();
    expect(shown(HINT)).toBe(1);
    expect(placeWrites()).toEqual([]);
  });

  test("free, with what is known, where only DanyWhere's own windows are captured", async () => {
    answerStatus(notReady());
    mockCommand("getWindowTitleAccess", async () => ({
      supported: false,
      accessibility: false,
      apps: [],
    }));
    await renderWith();
    const choice = shownOrOffered(WINDOW)!;
    expect(choice.hasAttribute("disabled")).toBe(false);
    expect(shown(NO_TITLES)).toBe(1);
    await press(choice);
    expect(shownOrOffered(APP)).not.toBeNull();
  });

  test("where every app's windows are captured nothing is said of it", async () => {
    answerStatus(notReady());
    mockCommand("getWindowTitleAccess", async () => ({
      supported: true,
      accessibility: true,
      apps: [],
    }));
    await renderWith();
    expect(shownOrOffered(WINDOW)!.hasAttribute("disabled")).toBe(false);
    expect(shown(NO_TITLES)).toBe(0);
  });

  test("in German", async () => {
    answerStatus(notReady());
    await switchTestLanguage("de");
    await renderWith({ defaults: { context_scope: "app" } });
    const text = visibleText();
    expect(text).toContain("Frühere Diktate aus");
    expect(shownOrOffered("derselben App")).not.toBeNull();
    expect(text).toContain(
      "Dann gehen auch Diktate aus anderen Fenstern dieser App mit, etwa aus einem anderen Tab, Chat oder Dokument.",
    );
    await press(shownOrOffered("derselben App")!);
    expect(shownOrOffered("demselben Fenster")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// A model on this computer by its name wherever a profile's value is
// summarised (sidecar qa 2026-12-04_1255): the line of a profile that
// deviates under the defaults and a profile's "Default: …" read the id.
describe("a model on this computer by its name in the profiles' lines", () => {
  const spec: SettingsSpec = {
    defaults: {
      post_process_provider_id: "local",
      post_process_models: { local: "gemma-4-12b" },
    },
    profiles: [
      {
        id: WORK,
        name: "Work",
        ownEntries: { post_process_models: { own: ["local"] } },
        values: { post_process_models: { local: "gemma-4-4b" } },
      },
    ],
  };

  test("under the defaults, the profile that deviates names its model", async () => {
    answerStatus(notReady());
    answerLocalModels([localModel({ downloaded: true }), smallModel()]);
    await renderWith(spec);
    await press(button("All providers …")!);
    const text = visibleText();
    expect(text).toContain("Work");
    expect(text).toContain("Gemma 4 4B");
    expect(text).not.toContain("gemma-4-4b");
    expect(rawTextIn()).toEqual([]);
  });

  test("in the profile, Default names the defaults' model", async () => {
    answerStatus(notReady());
    answerLocalModels([localModel({ downloaded: true }), smallModel()]);
    await renderWith(spec, { kind: "profile", id: WORK });
    const text = visibleText();
    expect(text).toContain("Default: Gemma 4 12B");
    expect(text).not.toContain("gemma-4-12b");
    expect(rawTextIn()).toEqual([]);
  });
});

// The settings the window gets hold a mark in place of a stored key
// (`danywhere_core::settings::secrets`): the field shows it as dots, and
// only what the person typed is ever written.
describe("a stored API key the window knows only as a mark", () => {
  const MARK = `${STORED_SECRET}a1b2c3d4e5f60718`;
  const keyField = () =>
    document.querySelector<HTMLInputElement>('input[type="password"]')!;
  const keyWrites = () =>
    callsOf("setProfileEntry")
      .filter(([, field]) => field === "post_process_api_keys")
      .map(([, , provider, key]) => [provider, key]);

  const renderOwnKey = () =>
    renderWith(
      {
        profiles: [
          {
            id: WORK,
            name: "Work",
            own: ["post_process_provider_id", "post_process_api_keys"],
            values: {
              post_process_provider_id: "groq",
              post_process_api_keys: { groq: MARK },
            },
          },
        ],
      },
      { kind: "profile", id: WORK },
    );

  const leave = async (input: HTMLInputElement) => {
    await act(async () => {
      fireEvent.blur(input);
    });
    await settle();
  };
  const type = (input: HTMLInputElement, value: string) =>
    act(async () => {
      fireEvent.change(input, { target: { value } });
    });

  test("left as it is, nothing is written", async () => {
    answerStatus(notReady());
    await renderOwnKey();
    expect(keyField().value).toBe(MARK);
    await leave(keyField());
    expect(keyWrites()).toEqual([]);
  });

  test("a key typed after the dots is that key alone", async () => {
    answerStatus(notReady());
    await renderOwnKey();
    await type(keyField(), `${MARK}gsk-new`);
    await leave(keyField());
    expect(keyWrites()).toEqual([["groq", "gsk-new"]]);
  });

  test("emptied, the key goes", async () => {
    answerStatus(notReady());
    await renderOwnKey();
    await type(keyField(), "");
    await leave(keyField());
    expect(keyWrites()).toEqual([["groq", ""]]);
  });
});

// DanyWhere: the "?" next to the title Prompts opens the manual's chapter on
// prompts, in the manual's window
// (`OpenManualProvider`), beside the group's info button, on the page of the
// Defaults and on a profile's page alike.
describe("the manual's chapter from Prompts", () => {
  const NAME = "Open the manual: Prompts";
  const CHAPTER = "how-it-works/prompts/";

  const renderInSettingsWindow = async (scope: Scope = DEFAULTS_SCOPE) => {
    const opened: (string | undefined)[] = [];
    answerStatus(notReady());
    await renderPage(
      <OpenManualProvider value={(page) => opened.push(page)}>
        <PostProcessingSettings />
      </OpenManualProvider>,
      {
        settings: setupSettings(
          null,
          { profiles: [{ id: WORK, name: "Work" }] },
          { finished: true },
        ),
        scope,
        acceptWrites: true,
      },
    );
    return opened;
  };

  /** The group's title, Prompts, as a heading. */
  const promptsTitle = () => screen.getByRole("heading", { name: "Prompts" });

  test("a button next to the title opens the chapter, beside the info button", async () => {
    const opened = await renderInSettingsWindow();

    const help = screen.getByRole("button", { name: NAME });
    expect(promptsTitle().parentElement?.contains(help)).toBe(true);
    expect(help.getAttribute("title")).toBe(NAME);
    // The info button about the group stays.
    expect(
      screen.getAllByRole("button", { name: /^More information:? Prompts$/u }),
    ).toHaveLength(1);

    await press(help);

    expect(opened).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("on a profile's page too", async () => {
    const opened = await renderInSettingsWindow({ kind: "profile", id: WORK });

    await press(screen.getByRole("button", { name: NAME }));

    expect(opened).toEqual([CHAPTER]);
  });

  test("names the chapter in German", async () => {
    await switchTestLanguage("de");
    const opened = await renderInSettingsWindow();

    await press(
      screen.getByRole("button", { name: "Handbuch öffnen: Prompts" }),
    );

    expect(opened).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    answerStatus(notReady());
    await renderWith();

    expect(promptsTitle()).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});
