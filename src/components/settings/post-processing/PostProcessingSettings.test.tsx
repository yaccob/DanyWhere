// DanyWhere: the Post Process page ordered by When, With What, Prompts,
// Context and Limits (sidecar qa 2026-12-02_2350, V4). When and Limits:
// PostProcessMode.test.tsx; the setup's questions and cards:
// setup/PostProcessSetup.test.tsx. Here: the page's order, the connected
// setup as one line with "Change …", a profile's provider folded away while
// it follows the defaults, the prompts as rows, and the context's numbers
// in one row with the exceptions folded away.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { LLMPrompt, PromptOrderEntry } from "@/bindings";
import { PostProcessingSettings } from "./PostProcessingSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import {
  isVisible,
  rawTextIn,
  readableTexts,
  visibleText,
} from "@/test/visible";
import {
  answerLocalModels,
  answerStatus,
  localModel,
  notReady,
  ready,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type { SettingsSpec } from "@/test/fixtures";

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

describe("the page in five sections", () => {
  test("When, With What, Prompts, Context, Limits", async () => {
    answerStatus(notReady());
    await renderWith();
    expect(
      screen
        .getAllByRole("heading", { level: 2 })
        .map((heading) => heading.textContent),
    ).toEqual([
      "When",
      "With What",
      "Prompts",
      "Context from Earlier Dictations",
      "Limits",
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
    expect(text).toContain("Connected to Anthropic");
    expect(text).toContain("claude-haiku-5-5");
    expect(button("Try it")).not.toBeNull();
    const change = button("Change …")!;
    expect(change.getAttribute("aria-expanded")).toBe("false");
    expect(text).not.toContain("Model: claude-haiku-5-5");
    expect(button("Disconnect")).toBeNull();
    expect(button("Answer the questions again")).toBeNull();
    expect(text).not.toContain("API Key");
    expect(rawTextIn()).toEqual([]);
  });

  test("a way that picks its model says so in the line", async () => {
    answerStatus(ready());
    await renderWith();
    expect(visibleText()).toContain("Connected to OpenRouter");
    expect(visibleText()).toContain("DanyWhere picks the model.");
    expect(button("Credit")).toBeNull();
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
    expect(button("Disconnect")).toBeNull();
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

  test("German: Zeichen and Läuft allein", async () => {
    await switchTestLanguage("de");
    answerStatus(notReady());
    await withPrompts();
    expect(visibleText()).toContain(`${LONG.length} Zeichen`);
    expect(visibleText()).toContain("Läuft allein");
    expect(rawTextIn()).toEqual([]);
  });
});

// The context's three numbers in one row, the privacy note behind an "i",
// the exceptions and window titles folded away unless they need something.
describe("Context", () => {
  const CONTEXT = "Context from Earlier Dictations";
  const PRIVACY =
    "Earlier dictations from the same window go to the post-processing provider along with the current one, including dictations that were never post-processed. The History marks every entry that went out this way.";
  // Its name ends with the excluded apps, when there are any.
  const exceptions = () =>
    screen.getByRole("button", { name: /^Exceptions and Window Titles/ });

  test("the privacy note is behind the title's info", async () => {
    answerStatus(notReady());
    await renderWith();
    expect(visibleText()).not.toContain(PRIVACY);
    const heading = screen.getByRole("heading", { level: 2, name: CONTEXT });
    const info = within(heading.parentElement!).getByRole("button", {
      name: "More information",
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
