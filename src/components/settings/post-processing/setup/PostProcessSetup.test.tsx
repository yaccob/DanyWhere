// DanyWhere: the post-processing setup at the top of the page "Post Process"
// (sidecar qa 2026-11-26_1840, sections 4 to 6, and 2026-11-26_2250, 4.5).
// Questions anyone can answer come one after the other, the suggestion
// under them changes with the answers, and its button sets the way up: a
// sign-in through the browser (OpenRouter, ChatGPT), a guided key, or a
// server of one's own. Once set up, a card says what it is connected to and
// tries a sample sentence; today's provider settings wait under "Advanced"
// or "All providers …".
import { beforeEach, describe, expect, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { useNoticeStore } from "@/stores/noticeStore";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import {
  BROWSER_PAGE,
  BROWSER_PAGE_DE,
  GiB,
  answerLocalModel,
  answerRecipients,
  answerStatus,
  failed,
  lastAnswers,
  localModel,
  notReady,
  openedUrls,
  ready,
  readyLocal,
  setupSettings,
  signInStarts,
} from "@/test/postProcessSetupFixtures";
import type { AppSettings, SetupStatus } from "@/bindings";
import type { SetupAnswers } from "@/lib/postProcessSetup/questions";
import { runFailureAction } from "@/lib/postProcessSetup/actions";
import { asWindow } from "@/test/windows";
import { expectSame } from "@/test/same";

const WORK = "profile_1795300000001";

// DanyWhere (sidecar qa 2026-12-02_2350, V4): the setup is the section
// "With What" of the Post Process page.
const TITLE = "With What";
const Q1 = "1. Where may your texts go?";
const Q2 = "2. Do you already have one of these subscriptions?";
const Q3 = "3. How should it go on?";
const FREE = /^Also to free services\./;
const NOT_KEPT =
  /^Only to a service that processes them and doesn't keep them\./;
const NOWHERE = /^Nowhere\./;
const NONE = /^None of these/;
/** How many questions the intro promises: true for every way. */
const INTRO_COUNT = "One to three short questions";

// OpenRouter's card asks first whether there is an account; "Yes" is the
// sign-in as before (the "No" path: OpenRouterSignUp.test.tsx).
const CONNECT_OPENROUTER = "Yes, connect";
const CONTINUE_CHATGPT = "Continue with ChatGPT";
const SAMPLE_TEXT =
  "um so I'll send you that tomorrow comma okay question mark";

const radio = (name: RegExp | string) => screen.getByRole("radio", { name });
const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The page of the defaults with the setup's answers as kept and the
 * backend's status. */
const renderSetup = async (
  status: SetupStatus | (() => SetupStatus) = notReady(),
  answers: SetupAnswers | null = null,
  kept: { finished?: boolean; skipped?: boolean } = {},
) => {
  answerStatus(status);
  return renderPage(<PostProcessingSettings />, {
    settings: setupSettings(answers, {}, kept),
    scope: DEFAULTS_SCOPE,
  });
};

/** Opens the connected card, folded to one line on the page (V4);
 * `label` is "Change …" in the test's language. */
const openCard = async (label = "Change …") => {
  const change = button(label);
  if (change?.getAttribute("aria-expanded") === "false") await press(change);
};

const typeInto = async (field: HTMLElement, value: string) => {
  await act(async () => {
    fireEvent.change(field, { target: { value } });
  });
  await settle();
};

beforeEach(() => {
  setOsType("macos");
});

describe("post-processing setup: the questions", () => {
  test("the quick way: two answers and one button", async () => {
    await renderSetup();

    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain(Q1);
    expect(text).not.toContain(Q2);

    await press(radio(FREE));
    expect(visibleText()).toContain(Q2);
    // Alphabetically, each provider with the plans that count, "none" last.
    const options = screen
      .getAllByRole("radio")
      .map((option) => option.textContent ?? "");
    const subscriptions = options.slice(3);
    expect(subscriptions).toEqual([
      "ChatGPT Go, Plus, Pro, or Business",
      "Claude Max, Ultra, or Team",
      "Google AI Pro or Ultra",
      "Hugging Face PRO",
      "Ollama Pro or Max",
      "None of these",
    ]);

    await press(radio(NONE));
    const after = visibleText();
    expect(after).not.toContain(Q3);
    expect(after).toContain("Suggestion: OpenRouter, free");
    expect(after).toContain(
      "An account with OpenRouter, then allow DanyWhere access, done. Up to 50 dictations a day.",
    );
    // The hints for a new account come with "No, create one".
    expect(after).toContain("Do you already have an account at OpenRouter?");
    expect(after).not.toContain("“I'll do this later”");
    expect(lastAnswers()).toEqual({
      answers: {
        texts_may_go: "free_services",
        subscription: "none",
        next_step: null,
      },
      finished: false,
      skipped: false,
    });

    signInStarts();
    await press(button(CONNECT_OPENROUTER)!);
    // With the texts the browser shows after the callback.
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  // The intro promises a number that holds on every way: "Nowhere" asks
  // one question, "free services" or a subscription two, "doesn't keep
  // them" without a subscription three.
  test("the intro's number of questions holds for every way", async () => {
    await renderSetup();
    expect(visibleText()).toContain(
      "One to three short questions, and everything is set up.",
    );
    const questions = () => screen.getAllByRole("radiogroup").length;
    await press(radio(NOWHERE));
    expect(questions()).toBe(1);
    await press(radio(FREE));
    expect(questions()).toBe(2);
    await press(radio(NOT_KEPT));
    await press(radio(/^ChatGPT/));
    expect(questions()).toBe(2);
    await press(radio(NONE));
    expect(questions()).toBe(3);
  });

  test("texts that may not be kept, without a subscription: three questions", async () => {
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(NONE));

    expect(visibleText()).toContain(Q3);
    const steps = screen
      .getAllByRole("radio")
      .slice(9)
      .map((option) => option.textContent ?? "");
    expect(steps).toEqual([
      "Top up once from $5, without a subscription",
      "Free with Groq, with a key to copy",
      "On this computer (slower, needs a lot of memory)",
    ]);

    await press(radio(/^Top up once/));
    const text = visibleText();
    expect(text).toContain("Suggestion: OpenRouter with credit");
    expect(text).toContain(
      "DanyWhere picks a model that doesn't use your texts for training.",
    );
    expect(button(CONNECT_OPENROUTER)).not.toBeNull();
    expect(lastAnswers()?.answers).toEqual({
      texts_may_go: "not_kept",
      subscription: "none",
      next_step: "credit",
    });
    expect(rawTextIn()).toEqual([]);
  });

  // The answer "doesn't keep them" holds before the top-up too (sidecar qa
  // 2026-11-26_2250, D, H1): the sign-in says it is for credit, the free
  // models never come into it, and nothing goes out until there is credit.
  test("the way with credit: no free models before the top-up, and the sign-in says so", async () => {
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(NONE));
    await press(radio(/^Top up once/));

    const text = visibleText();
    expect(text).not.toContain("“I'll do this later”");
    expect(text).not.toContain("free models");
    expect(text).toContain(
      "Until the account has credit, DanyWhere sends nothing.",
    );
    signInStarts();
    await press(button(CONNECT_OPENROUTER)!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "credit"],
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  // The limit is the backend's (its offer: Sharplight's word, else the
  // memory rule), not the frontend's (sidecar qa 2026-12-04_1800, part D).
  // So no text names a fixed amount any more, only this computer's (user,
  // 2026-12-04 20:38): Sharplight judges per computer.
  test("8 GB: this computer is greyed out, with the reason", async () => {
    answerLocalModel(localModel({ unavailable: "too_little_memory" }));
    await renderSetup(notReady({ memory_bytes: 8 * GiB }));
    await press(radio(NOT_KEPT));
    await press(radio(NONE));

    const local = radio(/^On this computer/);
    expect(local.textContent).toBe(
      "On this computer: needs more memory than this Mac has (8 GB).",
    );
    expect(local.getAttribute("aria-disabled")).toBe("true");
    await press(local);
    expect(lastAnswers()?.answers?.next_step ?? null).toBeNull();
  });

  test("too little memory on Windows: this computer's amount, no fixed one", async () => {
    setOsType("windows");
    answerLocalModel(localModel({ unavailable: "too_little_memory" }));
    await renderSetup(notReady({ memory_bytes: 24 * GiB }));
    await press(radio(NOT_KEPT));
    await press(radio(NONE));

    expect(radio(/^On this computer/).textContent).toBe(
      "On this computer: needs more memory than this computer has (24 GB).",
    );
    expect(visibleText()).not.toContain("16 GB");
  });

  test("in German: it needs a lot of memory, no fixed amount", async () => {
    await switchTestLanguage("de");
    await renderSetup();
    await press(radio(/^Nur zu einem Dienst/));
    await press(radio(/^Keines davon/));
    expect(radio(/^Auf diesem Computer/).textContent).toBe(
      "Auf diesem Computer (langsamer, braucht viel Arbeitsspeicher)",
    );
  });

  test("in German, too little memory: this Mac's amount", async () => {
    await switchTestLanguage("de");
    answerLocalModel(localModel({ unavailable: "too_little_memory" }));
    await renderSetup(notReady({ memory_bytes: 8 * GiB }));
    await press(radio(/^Nur zu einem Dienst/));
    await press(radio(/^Keines davon/));
    // German puts a no-break space between the figure and "GB".
    expect(
      radio(/^Auf diesem Computer/).textContent?.replace(/\s+/g, " "),
    ).toBe(
      "Auf diesem Computer: braucht mehr Arbeitsspeicher, als dieser Mac hat (8 GB).",
    );
  });

  test("Groq: a guided key", async () => {
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(NONE));
    await press(radio(/^Free with Groq/));

    const text = visibleText();
    expect(text).toContain("Suggestion: a key from Groq");
    expect(text).toContain("Continue with Google");
    // The trial: creating the key asks for a check that a person clicks.
    expect(text).toContain("confirm with a click that you're a person");
    await press(button("Open GroqCloud")!);
    expect(openedUrls()).toEqual(["https://console.groq.com/keys"]);
  });

  test("nowhere, on 8 GB: not possible here, a server of one's own", async () => {
    answerLocalModel(localModel({ unavailable: "too_little_memory" }));
    answerStatus(notReady({ memory_bytes: 8 * GiB }));
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null),
      scope: DEFAULTS_SCOPE,
      acceptWrites: true,
    });
    await press(radio(NOWHERE));

    const text = visibleText();
    expect(text).not.toContain(Q2);
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "A model on this computer needs more memory than this Mac has (8 GB). A server of your own works, for example your company's.",
    );
    expect(text).not.toContain("16 GB");
    await press(button("Set up a server of your own")!);
    // The custom provider's form opens with it chosen, as under All
    // providers …: nothing is set up before an address is entered and
    // tried (sidecar qa 2026-11-26_2250, D, N9).
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([
      [DEFAULTS_SCOPE, "post_process_provider_id", "custom"],
    ]);
    // Its address and model are among today's settings.
    expect(visibleText()).toContain("Base URL");
  });

  test("nowhere, on 32 GB of an Intel Mac: no model of DanyWhere's own", async () => {
    await renderSetup(notReady({ memory_bytes: 32 * GiB }));
    await press(radio(NOWHERE));

    const text = visibleText();
    expect(text).toContain("On this computer: not on Intel Macs");
    expect(button("Set up a server of your own")).not.toBeNull();
  });

  test("changing the first answer drops the ones that no longer apply", async () => {
    await renderSetup(notReady(), {
      texts_may_go: "not_kept",
      subscription: "none",
      next_step: "credit",
    });
    expect(visibleText()).toContain(Q3);
    await press(radio(FREE));
    expect(visibleText()).not.toContain(Q3);
    expect(lastAnswers()?.answers).toEqual({
      texts_may_go: "free_services",
      subscription: "none",
      next_step: null,
    });
  });

  test("Later puts it off, and Set up brings the questions back", async () => {
    await renderSetup();
    await press(button("Later")!);
    expect(lastAnswers()).toEqual({
      answers: { texts_may_go: null, subscription: null, next_step: null },
      finished: false,
      skipped: true,
    });
    expect(visibleText()).toContain("Post-processing isn't set up yet.");
    expect(visibleText()).not.toContain(Q1);
    await press(button("Set up")!);
    expect(visibleText()).toContain(Q1);
  });

  test("All providers … shows today's settings", async () => {
    await renderSetup();
    expect(visibleText()).toContain("I know my way around:");
    expect(visibleText()).not.toContain("API Key");
    await press(button("All providers …")!);
    expect(visibleText()).toContain("API Key");
    expect(visibleText()).toContain("Provider");
  });

  test("a profile's page has no setup: it shows the profile's provider", async () => {
    answerStatus(notReady());
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {
        profiles: [{ id: WORK, name: "Work" }],
      }),
      scope: { kind: "profile", id: WORK },
    });
    expect(visibleText()).not.toContain(Q1);
    // Folded while it follows the defaults' provider (V4).
    expect(visibleText()).not.toContain("API Key");
    await press(screen.getByRole("button", { name: /^Provider/ }));
    expect(visibleText()).toContain("API Key");
  });
});

describe("post-processing setup: signing in through the browser", () => {
  const toOpenRouter = async () => {
    await renderSetup();
    await press(radio(FREE));
    await press(radio(NONE));
    signInStarts();
    await press(button(CONNECT_OPENROUTER)!);
  };

  test("waits for the browser, with Open the page again and Cancel", async () => {
    await toOpenRouter();

    const text = visibleText();
    expect(text).toContain("Waiting for the browser …");
    expect(text).toContain("Open the page again");
    // An account is there: no hints for creating one.
    expect(text).not.toContain("Create your account at OpenRouter");
    await press(button("Open the page again")!);
    expect(callsOf("reopenPostProcessSignIn")).toEqual([[]]);

    await press(button("Cancel")!);
    expect(callsOf("cancelPostProcessSignIn")).toEqual([[]]);
    expect(visibleText()).not.toContain("Waiting for the browser …");
    expect(button(CONNECT_OPENROUTER)).not.toBeNull();
  });

  test("a finished sign-in shows the card and tries the sample", async () => {
    let status = notReady();
    answerStatus(() => status);
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "nvidia/nemotron-3.5-super-vl:free",
        millis: 7300,
      }),
    );
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null),
      scope: DEFAULTS_SCOPE,
    });
    await press(radio(FREE));
    await press(radio(NONE));
    signInStarts();
    await press(button(CONNECT_OPENROUTER)!);

    status = ready();
    await act(async () => {
      emitEvent("postProcessSignInFinished", {
        provider: "openrouter",
        ok: true,
        error: null,
        free_tier: true,
      });
    });
    await settle();

    const text = visibleText();
    expect(text).toContain("Connected to “OpenRouter”");
    expect(text).toContain("Free models, up to 50 dictations a day");
    expect(text).not.toContain("Waiting for the browser …");
    expect(callsOf("runPostProcessSample")).toEqual([[SAMPLE_TEXT]]);
    expect(text).toContain(`Sample text: “${SAMPLE_TEXT}”`);
    expect(text).toContain("Result: “So I'll send you that tomorrow, okay?”");
    expect(lastAnswers()?.finished).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("a sign-in that waited too long says so and can start again", async () => {
    await toOpenRouter();
    await act(async () => {
      emitEvent("postProcessSignInFinished", {
        provider: "openrouter",
        ok: false,
        error: "timed_out",
        free_tier: null,
      });
    });
    await settle();
    expect(visibleText()).toContain(
      "The sign-in waited 30 minutes and has expired.",
    );
    await press(button("Try again")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "free"],
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
  });

  test("ChatGPT: OpenAI's button, the notice before the first use", async () => {
    await renderSetup();
    await press(radio(FREE));
    await press(radio(/^ChatGPT/));

    const text = visibleText();
    expect(text).toContain("Suggestion: your ChatGPT plan");
    expect(text).toContain(
      "Eligible usage in this app uses your ChatGPT plan. Manage usage in your ChatGPT settings.",
    );
    expect(text).not.toContain("OpenAI doesn't describe");
    signInStarts();
    await press(button(CONTINUE_CHATGPT)!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
    ]);
  });

  test("ChatGPT for texts that may not be kept says what OpenAI doesn't describe", async () => {
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(/^ChatGPT/));
    expect(visibleText()).toContain(
      "OpenAI doesn't describe how it treats requests that your plan pays for.",
    );
  });

  test("ChatGPT not eligible: the account has no plan that counts", async () => {
    await renderSetup();
    await press(radio(FREE));
    await press(radio(/^ChatGPT/));
    signInStarts();
    await press(button(CONTINUE_CHATGPT)!);
    await act(async () => {
      emitEvent("postProcessSignInFinished", {
        provider: "chatgpt",
        ok: false,
        error: "not_eligible",
        free_tier: null,
      });
    });
    await settle();
    expect(visibleText()).toContain(
      "This ChatGPT account has no plan that DanyWhere can use",
    );
  });
});

// A failed sign-in doesn't hold up the rest of the setup (sidecar qa
// 2026-11-26_2250, D, H2): another answer, another way and Later work.
describe("post-processing setup: after a failed sign-in", () => {
  const chatgptFails = async (
    status: SetupStatus | (() => SetupStatus) = notReady(),
  ) => {
    await renderSetup(status);
    await press(radio(FREE));
    await press(radio(/^ChatGPT/));
    signInStarts();
    await press(button(CONTINUE_CHATGPT)!);
    await act(async () => {
      emitEvent("postProcessSignInFinished", {
        provider: "chatgpt",
        ok: false,
        error: "not_eligible",
        free_tier: null,
      });
    });
    await settle();
    expect(visibleText()).toContain(
      "This ChatGPT account has no plan that DanyWhere can use",
    );
  };

  test("another answer leads to another sign-in, which can start", async () => {
    await chatgptFails();
    await press(radio(NONE));

    expect(visibleText()).not.toContain("This ChatGPT account has no plan");
    const connect = button(CONNECT_OPENROUTER)!;
    expect(connect.hasAttribute("disabled")).toBe(false);
    await press(connect);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
    expect(visibleText()).toContain("Waiting for the browser …");
  });

  test("a guided key still leads to the card", async () => {
    let status = notReady({ provider_id: "anthropic" });
    await chatgptFails(() => status);
    await press(radio(/^Claude/));
    mockCommand("checkPostProcessKey", async () =>
      ok({ models: ["claude-haiku-5-5"], recommended: "claude-haiku-5-5" }),
    );
    mockCommand("applyPostProcessChoice", async () => {
      status = ready({
        provider_id: "anthropic",
        model: "claude-haiku-5-5",
        way: { kind: "guided_key", provider: "anthropic" },
      });
      return ok(null);
    });
    await typeInto(screen.getByLabelText("Key from Anthropic"), "sk-ant-test");
    await press(button("Check")!);

    expect(visibleText()).toContain("Connected to “Anthropic”");
  });

  test("Later still puts it off", async () => {
    await chatgptFails();
    await press(button("Later")!);
    expect(visibleText()).toContain("Post-processing isn't set up yet.");
    expect(visibleText()).not.toContain(Q1);
  });
});

// "Sign in again" from a notice starts a sign-in that the answers may not
// lead to, e.g. ChatGPT chosen under All providers (D, M6): the page shows
// its waiting all the same.
describe("post-processing setup: a sign-in the answers don't lead to", () => {
  const signInFromNotice = async () => {
    // The setup's page is in the settings window.
    asWindow("settings");
    await renderSetup(
      notReady({ provider_id: "chatgpt", readiness: "sign_in" }),
      {
        texts_may_go: "free_services",
        subscription: "none",
      },
    );
    signInStarts();
    await act(async () => {
      runFailureAction({ kind: "sign_in_again", provider: "chatgpt" });
    });
    await settle();
  };

  test("waits with Open the page again and Cancel", async () => {
    await signInFromNotice();

    const text = visibleText();
    expect(text).toContain("Sign-in with “ChatGPT”");
    expect(text).toContain("Waiting for the browser …");
    expect(
      screen.getAllByRole("button", { name: "Open the page again" }),
    ).toHaveLength(1);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
    ]);
    await press(button("Cancel")!);
    expect(callsOf("cancelPostProcessSignIn")).toEqual([[]]);
    expect(visibleText()).not.toContain("Waiting for the browser …");
    expect(rawTextIn()).toEqual([]);
  });

  test("a failed one says why and can start again", async () => {
    await signInFromNotice();
    await act(async () => {
      emitEvent("postProcessSignInFinished", {
        provider: "chatgpt",
        ok: false,
        error: "denied",
        free_tier: null,
      });
    });
    await settle();
    expect(visibleText()).toContain("Access wasn't allowed.");
    await press(button("Try again")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
      ["chatgpt", BROWSER_PAGE, null],
    ]);
  });
});

describe("post-processing setup: a guided key", () => {
  const toClaude = async () => {
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(/^Claude/));
  };

  test("steps with links, a field, a check button, then the sample", async () => {
    let status = notReady({ provider_id: "anthropic" });
    answerStatus(() => status);
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null),
      scope: DEFAULTS_SCOPE,
    });
    await press(radio(NOT_KEPT));
    await press(radio(/^Claude/));

    const text = visibleText();
    expect(text).toContain("Suggestion: a key from Anthropic");
    expect(text).toContain("Link your plan's API credits in claude.ai.");
    expect(text).toContain("you don't need to add a card");
    // A key of another organization has none of the plan's credits.
    expect(text).toContain(
      "Create a key in the Claude Console, in the organization you linked.",
    );
    await press(button("Open the Console")!);
    expect(openedUrls()).toEqual(["https://platform.claude.com/settings/keys"]);

    const check = button("Check")!;
    expect(check.hasAttribute("disabled")).toBe(true);
    mockCommand("checkPostProcessKey", async () =>
      ok({
        models: ["claude-haiku-5-5", "claude-sonnet-5-5"],
        recommended: "claude-haiku-5-5",
      }),
    );
    mockCommand("applyPostProcessChoice", async () => {
      status = ready({
        provider_id: "anthropic",
        model: "claude-haiku-5-5",
        way: { kind: "guided_key", provider: "anthropic" },
      });
      return ok(null);
    });
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "claude-haiku-5-5",
        millis: 640,
      }),
    );
    await typeInto(
      screen.getByLabelText("Key from Anthropic"),
      "  sk-ant-test  ",
    );
    await press(button("Check")!);

    expect(callsOf("checkPostProcessKey")).toEqual([
      ["anthropic", "sk-ant-test"],
    ]);
    expect(callsOf("applyPostProcessChoice")).toEqual([
      [
        {
          provider_id: "anthropic",
          model: "claude-haiku-5-5",
          api_key: "sk-ant-test",
          effort: null,
        },
      ],
    ]);
    expect(callsOf("runPostProcessSample")).toEqual([[SAMPLE_TEXT]]);
    const after = visibleText();
    expect(after).toContain("Connected to “Anthropic”");
    expect(after).toContain("Model: claude-haiku-5-5");
    expect(after).toContain("Result: “So I'll send you that tomorrow, okay?”");
    expect(lastAnswers()?.finished).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("a check that times out says how long it waited", async () => {
    await toClaude();
    mockCommand("checkPostProcessKey", async () =>
      failed("timeout", {
        providerId: "anthropic",
        provider: "Anthropic",
        seconds: 30,
      }),
    );
    await typeInto(screen.getByLabelText("Key from Anthropic"), "sk-ant-slow");
    await press(button("Check")!);
    expect(visibleText()).toContain(
      "“Anthropic” didn't answer within the time limit (30 s).",
    );
    expect(visibleText()).not.toContain("{");
  });

  test("a refused key says why and keeps nothing", async () => {
    await toClaude();
    mockCommand("checkPostProcessKey", async () => failed("key-refused"));
    await typeInto(screen.getByLabelText("Key from Anthropic"), "sk-ant-wrong");
    await press(button("Check")!);
    expect(visibleText()).toContain("“Anthropic” refused the API key.");
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
  });

  test("Hugging Face: a token with the permission for Inference Providers", async () => {
    await renderSetup();
    await press(radio(FREE));
    await press(radio(/^Hugging Face/));
    expect(visibleText()).toContain("“Make calls to Inference Providers”");
    expect(screen.queryByLabelText("Key from Hugging Face")).not.toBeNull();
  });
});

// DanyWhere: where the text goes, one sentence below the choice
// (`danywhere_core::words_go`; user, 2026-12-16): the suggestion names the
// provider and its country, and so does the card once it is connected.
describe("post-processing setup: where the text goes", () => {
  test("the suggestion of a guided key says where the dictations go", async () => {
    answerRecipients();
    await renderSetup();
    await press(radio(NOT_KEPT));
    await press(radio(NONE));
    await press(radio(/^Free with Groq/));
    expect(visibleText()).toContain(
      "Your dictations go to “Groq”, United States, for post-processing.",
    );
    expect(callsOf("getPostProcessGoes").map(([, id]) => id)).toContain("groq");
  });

  test("the connected card says it, OpenRouter without a country", async () => {
    answerRecipients();
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    expect(visibleText()).toContain(
      "Your dictations go to “OpenRouter” for post-processing. “OpenRouter” passes them on to other providers.",
    );
  });

  test("the model on this computer: they stay here", async () => {
    answerRecipients();
    answerLocalModel(localModel({ downloaded: true }));
    await renderSetup(readyLocal());
    expect(visibleText()).toContain(
      "Your dictations stay on this computer for post-processing.",
    );
  });
});

describe("post-processing setup: connected", () => {
  test("the card: try it, credit, disconnect, Advanced", async () => {
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "nvidia/nemotron-3.5-super-vl:free",
        millis: 7300,
      }),
    );
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    await openCard();

    const text = visibleText();
    expect(text).toContain("Connected to “OpenRouter”");
    expect(text).not.toContain(Q1);
    // Today's provider settings wait under Advanced.
    expect(text).not.toContain("API Key");
    await press(button("Try it")!);
    expect(callsOf("runPostProcessSample")).toEqual([[SAMPLE_TEXT]]);
    expect(visibleText()).toContain(
      "7.3 s with nvidia/nemotron-3.5-super-vl:free",
    );

    await press(button("Credit")!);
    expect(openedUrls()).toEqual(["https://openrouter.ai/settings/credits"]);

    await press(button("Advanced")!);
    expect(visibleText()).toContain("API Key");

    // Disconnect forgets the key here only (D, N16).
    expect(visibleText()).toContain(
      "OpenRouter keeps the key “DanyWhere” among your API keys until you delete it there.",
    );
    await press(button("Disconnect")!);
    expect(callsOf("disconnectPostProcessSignIn")).toEqual([["openrouter"]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a sample that fails names the reason", async () => {
    mockCommand("runPostProcessSample", async () => failed("free-busy"));
    await renderSetup(ready());
    await press(button("Try it")!);
    const text = visibleText();
    expect(text).toContain("The sample didn't work.");
    expect(text).toContain(
      "The free models at “OpenRouter” are busy right now",
    );
  });

  // The reason's own values come in the failure's detail (D, M4).
  test("a sample that fails with a status says it, not the raw detail", async () => {
    mockCommand("runPostProcessSample", async () =>
      failed("status", {
        providerId: "openrouter",
        provider: "OpenRouter",
        status: 503,
      }),
    );
    await renderSetup(ready());
    await press(button("Try it")!);
    const text = visibleText();
    expect(text).toContain("“OpenRouter” answered with HTTP status 503.");
    expect(text).not.toContain("{");
  });

  test("a sample that fails otherwise shows the error, not the raw detail", async () => {
    mockCommand("runPostProcessSample", async () =>
      failed("other", {
        providerId: "openrouter",
        provider: "OpenRouter",
        error: "connection reset",
      }),
    );
    await renderSetup(ready());
    await press(button("Try it")!);
    expect(visibleText()).toContain("Error: connection reset");
    expect(visibleText()).not.toContain("{");
  });

  test("OpenRouter with credit, not topped up yet: Top up and I've topped up", async () => {
    mockCommand("refreshOpenrouterConnection", async () =>
      ok({
        free_tier: true,
        limit_usd: 10,
        free_models: [],
        checked_at: 1795300000,
      }),
    );
    await renderSetup(ready(), {
      texts_may_go: "not_kept",
      subscription: "none",
      next_step: "credit",
    });
    expect(visibleText()).toContain(
      "No credit yet: DanyWhere sends nothing until you top up.",
    );
    expect(visibleText()).not.toContain("free models");
    await press(button("Top up")!);
    expect(openedUrls()).toEqual(["https://openrouter.ai/settings/credits"]);
    await press(button("I've topped up")!);
    expect(callsOf("refreshOpenrouterConnection")).toEqual([[]]);
    expect(visibleText()).toContain("OpenRouter doesn't show any credit yet.");
  });

  // The free way keeps to the free models on an account that has credit
  // (D, M1); the way with credit names its model once there is credit.
  test("the free way on an account with credit still says free models", async () => {
    await renderSetup(
      ready({ way: { kind: "openrouter", free_tier: false, limit_usd: 10 } }),
      { texts_may_go: "free_services", subscription: "none" },
    );
    await openCard();
    const text = visibleText();
    expect(text).toContain("Free models, up to 50 dictations a day");
    expect(text).not.toContain("With credit");
  });

  test("the way with credit, topped up: a model without training", async () => {
    await renderSetup(
      ready({ way: { kind: "openrouter", free_tier: false, limit_usd: 10 } }),
      { texts_may_go: "not_kept", subscription: "none", next_step: "credit" },
    );
    await openCard();
    const text = visibleText();
    expect(text).toContain("With credit, a model without training");
    expect(text).not.toContain("Free models");
  });

  test("ChatGPT: Using ChatGPT plan, and Manage usage", async () => {
    await renderSetup(
      ready({
        provider_id: "chatgpt",
        model: "gpt-6.2-sol",
        way: { kind: "chatgpt_plan", plan: "Plus", email: null },
      }),
    );
    await openCard();
    const text = visibleText();
    expect(text).toContain("Connected to “ChatGPT”");
    expect(text).toContain("Using ChatGPT plan");
    expect(text).toContain("Plan: Plus");
    await press(button("Manage usage")!);
    expect(openedUrls()).toEqual(["https://chatgpt.com/settings/usage"]);
    await press(button("Disconnect")!);
    expect(callsOf("disconnectPostProcessSignIn")).toEqual([["chatgpt"]]);
  });

  // OpenAI's guidelines: when revoking fails, say so and where the user can
  // check the access (sidecar qa 2026-11-26_2250, D, Nachtrag N).
  test("ChatGPT: a sign-out OpenAI didn't confirm says so, with its settings", async () => {
    mockCommand("disconnectPostProcessSignIn", async () =>
      ok({ revoke_confirmed: false }),
    );
    await renderSetup(
      ready({
        provider_id: "chatgpt",
        model: "gpt-6.2-sol",
        way: { kind: "chatgpt_plan", plan: null, email: null },
      }),
    );
    await openCard();
    await press(button("Disconnect")!);
    expect(raisedNotices()).toEqual([
      "Sign-Out Not Confirmed by OpenAI | DanyWhere has forgotten the sign-in here. You can check DanyWhere's access in your ChatGPT settings.",
    ]);
    const notice = useNoticeStore.getState().local[0];
    expect(notice.kept).toBe(true);
    expect(notice.action?.label).toBe("ChatGPT Settings");
    await act(async () => notice.action!.onClick());
    expect(openedUrls()).toEqual(["https://chatgpt.com/settings/usage"]);
  });

  test("ChatGPT: a confirmed sign-out raises nothing", async () => {
    for (const confirmed of [true, null]) {
      mockCommand("disconnectPostProcessSignIn", async () =>
        ok({ revoke_confirmed: confirmed }),
      );
      await renderSetup(
        ready({
          provider_id: "chatgpt",
          model: "gpt-6.2-sol",
          way: { kind: "chatgpt_plan", plan: null, email: null },
        }),
      );
      await openCard();
      await press(button("Disconnect")!);
      expect(raisedNotices()).toEqual([]);
      cleanup();
    }
  });

  // A failure is said, not swallowed (D, N8).
  test("a Disconnect that fails says so", async () => {
    mockCommand("disconnectPostProcessSignIn", async () =>
      err("the vault is locked"),
    );
    await renderSetup(ready());
    await openCard();
    await press(button("Disconnect")!);
    expect(raisedNotices()).toEqual(["Not Disconnected | the vault is locked"]);
  });

  test("Open the page again that fails says so", async () => {
    await renderSetup();
    await press(radio(FREE));
    await press(radio(NONE));
    signInStarts();
    await press(button(CONNECT_OPENROUTER)!);
    mockCommand("reopenPostProcessSignIn", async () =>
      err("no sign-in is waiting"),
    );
    await press(button("Open the page again")!);
    expect(raisedNotices()).toEqual([
      "Page Not Opened Again | no sign-in is waiting",
    ]);
  });

  test("I've topped up that can't reach OpenRouter says why", async () => {
    mockCommand("refreshOpenrouterConnection", async () =>
      failed("unreachable", {
        providerId: "openrouter",
        provider: "OpenRouter",
      }),
    );
    await renderSetup(ready(), {
      texts_may_go: "not_kept",
      subscription: "none",
      next_step: "credit",
    });
    await press(button("I've topped up")!);
    const text = visibleText();
    expect(text).toContain(
      "Couldn't ask OpenRouter about the credit. “OpenRouter” couldn't be reached.",
    );
    expect(text).not.toContain("OpenRouter doesn't show any credit yet.");
  });

  test("a status the backend can't give leaves the questions", async () => {
    mockCommand("getPostProcessSetupStatus", async () => {
      throw new Error("the backend is gone");
    });
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null),
      scope: DEFAULTS_SCOPE,
    });
    expect(visibleText()).toContain(Q1);
  });

  // The card shows for any provider that is ready, also with a key the user
  // pasted long before the setup, so removing it asks a second click (D,
  // N14).
  test("a key of one's own: Disconnect removes the key after a second click", async () => {
    await renderSetup(
      ready({
        provider_id: "anthropic",
        model: "claude-haiku-5-5",
        way: { kind: "guided_key", provider: "anthropic" },
      }),
    );
    await openCard();
    expect(visibleText()).toContain("Connected to “Anthropic”");
    await press(button("Disconnect")!);
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    expectSame(button("Disconnect"), null);
    await press(button("Click again to remove the key")!);
    expect(callsOf("applyPostProcessChoice")).toEqual([
      [{ provider_id: "anthropic", model: null, api_key: "", effort: null }],
    ]);
  });

  test("a key of one's own: taking it away asks before it replaces a changed workflow", async () => {
    await renderSetup(
      ready({
        provider_id: "anthropic",
        model: "claude-haiku-5-5",
        way: { kind: "guided_key", provider: "anthropic" },
      }),
    );
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: ["default"],
      follows: [],
      undo: null,
    }));
    const choice = {
      provider_id: "anthropic",
      model: null,
      api_key: "",
      effort: null,
    };
    const removeKey = async () => {
      await press(button("Disconnect")!);
      await press(button("Click again to remove the key")!);
    };
    await openCard();
    await removeKey();
    expect(callsOf("getWorkflowsReplacedBy")).toEqual([
      [[{ kind: "apply_post_process_choice", choice }]],
    ]);
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    // A no leaves the key where it is.
    await act(async () => useWorkflowGuard.getState().asked!.answer(false));
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    expect(raisedNotices()).toEqual([]);

    await removeKey();
    await act(async () => useWorkflowGuard.getState().asked!.answer(true));
    expect(callsOf("applyPostProcessChoice")).toEqual([[choice]]);
  });

  test("a key of one's own: the second click is asked again after leaving the button", async () => {
    await renderSetup(
      ready({
        provider_id: "anthropic",
        model: "claude-haiku-5-5",
        way: { kind: "guided_key", provider: "anthropic" },
      }),
    );
    await openCard();
    await press(button("Disconnect")!);
    await act(async () => {
      fireEvent.blur(button("Click again to remove the key")!);
    });
    expect(button("Disconnect")).not.toBeNull();
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
  });

  test("a server of one's own has nothing to disconnect", async () => {
    await renderSetup(
      ready({
        provider_id: "custom",
        model: "llama3.2",
        way: { kind: "own_server" },
      }),
    );
    await openCard();
    expect(visibleText()).toContain("Model: llama3.2");
    expect(button("Try it")).not.toBeNull();
    expectSame(button("Disconnect"), null);
  });

  test("Answer the questions again brings them back with the answers kept", async () => {
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    await openCard();
    await press(button("Answer the questions again")!);
    expect(visibleText()).toContain(Q1);
    expect(radio(FREE).getAttribute("aria-checked")).toBe("true");
    expect(radio(NONE).getAttribute("aria-checked")).toBe("true");
    await press(button("Keep the current setup")!);
    expect(visibleText()).toContain("Connected to “OpenRouter”");
  });

  // Questions opened again and left without an answer don't stay open for
  // the next visit (D, N15).
  test("leaving the page closes the questions opened again", async () => {
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    await openCard();
    await press(button("Answer the questions again")!);
    expect(visibleText()).toContain(Q1);

    cleanup();
    await settle();
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    expect(visibleText()).toContain("Connected to “OpenRouter”");
    expect(visibleText()).not.toContain(Q1);
  });

  // The answers describe the way in use, so keeping it takes back what was
  // answered meanwhile (D, M6).
  test("Keep the current setup takes back the answers given meanwhile", async () => {
    await renderSetup(ready(), {
      texts_may_go: "free_services",
      subscription: "none",
    });
    await openCard();
    await press(button("Answer the questions again")!);
    await press(radio(NOT_KEPT));
    expect(lastAnswers()?.answers?.texts_may_go).toBe("not_kept");

    await press(button("Keep the current setup")!);
    expect(lastAnswers()).toEqual({
      answers: {
        texts_may_go: "free_services",
        subscription: "none",
        next_step: null,
      },
      finished: true,
      skipped: false,
    });
    await press(button("Answer the questions again")!);
    expect(radio(FREE).getAttribute("aria-checked")).toBe("true");
  });
});

// DanyWhere (user, 2026-12-08): with a DanyWhere server in use and a model
// of its own chosen, the server post-processes for every profile, also for
// one without a provider (the core's `post_process_place::needs_no_provider`).
// The page then says that post-processing is set up and who does it, by the
// settings alone; a provider of one's own can still be set up, and a ready
// one keeps its card below, whose "Try it" and "Disconnect" mean the
// provider.
describe("post-processing setup: a model of the DanyWhere server's own", () => {
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  const SERVER_MODEL = {
    ...SERVER,
    server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
  };
  const ON_SERVER = "On the server: Gemma 4 12B";
  // The card's sentence holds in every mode, Never included (user,
  // 2026-12-08, "109: a"): it says who post-processes when a dictation is
  // post-processed, not that every dictation is.
  const EVERY_PROFILE =
    "When a dictation is post-processed, the server does it with this model, in every profile.";
  const NO_PROVIDER = "No provider is set up besides the server.";
  const NOT_SET_UP = "Post-processing isn't set up yet.";

  /** The page of the defaults with these settings of the server's. */
  const renderWithServer = async (
    app: Partial<AppSettings>,
    status: SetupStatus = notReady(),
    kept: { finished?: boolean; skipped?: boolean } = {},
    answers: SetupAnswers | null = null,
  ) => {
    // The app knows the model the server names by its id.
    answerLocalModel(localModel());
    answerStatus(status);
    return renderPage(<PostProcessingSettings />, {
      settings: setupSettings(answers, { app }, kept),
      scope: DEFAULTS_SCOPE,
    });
  };
  /** Whether the page has this button (a boolean, never an element in an
   * `expect`: its failure would print the whole DOM). */
  const has = (name: string) => button(name) !== null;
  /** Settings of the server's that name no model of its own in use. */
  const NO_SERVER_MODEL: Partial<AppSettings>[] = [
    { ...SERVER, server_post_processing: { kind: "off" } },
    { ...SERVER, server_post_processing: { kind: "forward" } },
    { ...SERVER_MODEL, server_enabled: false },
    { ...SERVER_MODEL, server_address: "" },
  ];

  test("without a provider: it is set up, and says who post-processes", async () => {
    await renderWithServer(SERVER_MODEL);

    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(EVERY_PROFILE);
    // Neither the questions nor "isn't set up yet" stand there as the state.
    expect(text).not.toContain(Q1);
    expect(text).not.toContain(NOT_SET_UP);
    expect(text).not.toContain(INTRO_COUNT);
    expect(has("Later")).toBe(false);
    // Nothing of the provider's: no sample, nothing to disconnect.
    expect(has("Try it")).toBe(false);
    expect(has("Disconnect")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  // A Sharplight server post-processes the same way: in use at its own
  // address, as it comes DanyWhere's own, with the switch on.
  test("a model of a Sharplight server's own counts the same, and a DanyWhere server's address doesn't stand in for its own", async () => {
    const SHARPLIGHT_MODEL: Partial<AppSettings> = {
      server_kind: "sharplight",
      sharplight_address: "https://api.danywhere.net/v1",
      server_enabled: true,
      server_post_processing: { kind: "model", id: "gemma-4-12b" },
    };
    await renderWithServer(SHARPLIGHT_MODEL);
    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(EVERY_PROFILE);
    expect(text).not.toContain(Q1);
    expect(text).not.toContain(NOT_SET_UP);
    expect(rawTextIn()).toEqual([]);
    cleanup();
    await settle();

    // Without its own address, or switched off, it is no server in use.
    for (const app of [
      { ...SHARPLIGHT_MODEL, ...SERVER, sharplight_address: "" },
      { ...SHARPLIGHT_MODEL, server_enabled: false },
    ]) {
      await renderWithServer(app);
      expect(visibleText()).not.toContain(ON_SERVER);
      expect(visibleText()).toContain(Q1);
      cleanup();
      await settle();
    }
  });

  test("a provider of one's own can still be set up: the button opens the questions", async () => {
    await renderWithServer(SERVER_MODEL);

    expect(visibleText()).toContain(NO_PROVIDER);
    const setUp = button("Set up")!;
    // It is offered, not asked for.
    expect(setUp.className).not.toContain("bg-background-ui");
    await press(setUp);
    const text = visibleText();
    expect(text).toContain(Q1);
    expect(text).toContain(ON_SERVER);
    expect(text).not.toContain(NO_PROVIDER);
    // Later closes them again, and the page still says who post-processes.
    await press(button("Later")!);
    expect(visibleText()).not.toContain(Q1);
    expect(visibleText()).toContain(ON_SERVER);
    expect(visibleText()).toContain(NO_PROVIDER);
    expect(visibleText()).not.toContain(NOT_SET_UP);
    expect(rawTextIn()).toEqual([]);
  });

  test("put off with Later before: set up all the same", async () => {
    await renderWithServer(SERVER_MODEL, notReady(), { skipped: true });

    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).not.toContain(NOT_SET_UP);
    expect(text).toContain(NO_PROVIDER);
    // All providers … is still the way for those who know theirs.
    await press(button("All providers …")!);
    expect(visibleText()).toContain("API Key");
  });

  test("a model the app doesn't know goes by its short name made readable", async () => {
    await renderWithServer({
      ...SERVER,
      server_post_processing: { kind: "model", id: "ministral-3-14b" },
    });

    // Never the bare alias (253 a).
    expect(visibleText()).toContain("On the server: Ministral 3 14B");
    expect(visibleText()).not.toContain("ministral-3-14b");
    expect(rawTextIn()).toEqual([]);
  });

  test("with a ready provider: its card stays below, with Try it and Disconnect for the provider", async () => {
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "nvidia/nemotron-3.5-super-vl:free",
        millis: 7300,
      }),
    );
    await renderWithServer(
      SERVER_MODEL,
      ready(),
      {},
      {
        texts_may_go: "free_services",
        subscription: "none",
      },
    );

    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(EVERY_PROFILE);
    expect(text).toContain("Connected to “OpenRouter”");
    expect(text.indexOf(ON_SERVER)).toBeLessThan(
      text.indexOf("Connected to “OpenRouter”"),
    );
    expect(text).not.toContain(NO_PROVIDER);
    expect(text).not.toContain(Q1);
    // The sample asks the provider, as without a server.
    await press(button("Try it")!);
    expect(callsOf("runPostProcessSample")).toEqual([[SAMPLE_TEXT]]);
    expect(visibleText()).toContain(
      "7.3 s with nvidia/nemotron-3.5-super-vl:free",
    );
    await openCard();
    await press(button("Disconnect")!);
    expect(callsOf("disconnectPostProcessSignIn")).toEqual([["openrouter"]]);
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere (sidecar qa 2026-12-09_1342, 1 a): the setup's status is read
  // again whenever the settings change, as the card Instruction Shortcuts
  // reads it. A provider chosen under "All providers …" while the page is
  // open shows its card at once, with the server as without it, and "No
  // provider of your own is set up." doesn't stay over fields that are
  // ready (it did until the page was left, 2026-12-09 13:37).
  test("a provider chosen under All providers … while the page is open: its card shows at once", async () => {
    const cases: [string, Partial<AppSettings>][] = [
      ["with the server's model", SERVER_MODEL],
      ["without a server", {}],
    ];
    for (const [name, app] of cases) {
      let status = notReady();
      answerLocalModel(localModel());
      answerStatus(() => status);
      await renderPage(<PostProcessingSettings />, {
        settings: setupSettings(null, { app }),
        scope: DEFAULTS_SCOPE,
        acceptWrites: true,
      });
      expect(visibleText()).not.toContain("Connected to “Anthropic”");

      await press(button("All providers …")!);
      // The backend's status once Anthropic's model and key are there.
      status = ready({
        provider_id: "anthropic",
        model: "claude-sonnet-5-5",
        way: null,
      });
      const provider = screen.getByRole("combobox", { name: "Provider" });
      expect(provider.textContent).toBe("OpenAI");
      await press(provider);
      await press(screen.getByRole("option", { name: "Anthropic" }));

      const text = visibleText();
      expect([name, text.includes("Connected to “Anthropic”")]).toEqual([
        name,
        true,
      ]);
      expect([name, text.includes(NO_PROVIDER)]).toEqual([name, false]);
      expect([name, text.includes(Q1)]).toEqual([name, false]);
      expect([name, text.includes(ON_SERVER)]).toEqual([
        name,
        app === SERVER_MODEL,
      ]);
      cleanup();
      await settle();
    }
  });

  // Without a model of the server's in use nothing changes: as it comes,
  // handed on to the profile's provider, the server switched off, or no
  // address.
  test("without a model of the server's in use: the questions, as before", async () => {
    for (const app of NO_SERVER_MODEL) {
      await renderWithServer(app);
      const text = visibleText();
      expect(text).toContain(Q1);
      expect(text).toContain(INTRO_COUNT);
      expect(text).not.toContain("On the server");
      expect(text).not.toContain(NO_PROVIDER);
      expect(has("Later")).toBe(true);
      cleanup();
      await settle();
    }
  });

  test("without a model of the server's in use, put off: one line and Set up, as before", async () => {
    for (const app of NO_SERVER_MODEL) {
      await renderWithServer(app, notReady(), { skipped: true });
      const text = visibleText();
      expect(text).toContain(NOT_SET_UP);
      expect(text).not.toContain(Q1);
      expect(text).not.toContain("On the server");
      expect(text).not.toContain(NO_PROVIDER);
      expect(button("Set up")?.className ?? "").toContain("bg-background-ui");
      cleanup();
      await settle();
    }
  });

  test("without a model of the server's in use, a ready provider: its card alone, as before", async () => {
    for (const app of NO_SERVER_MODEL) {
      await renderWithServer(app, ready());
      const text = visibleText();
      expect(text).toContain("Connected to “OpenRouter”");
      expect(text).not.toContain("On the server");
      expect(has("Try it")).toBe(true);
      cleanup();
      await settle();
    }
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderWithServer(SERVER_MODEL);

    const text = visibleText();
    expect(text).toContain("Auf dem Server: Gemma 4 12B");
    expect(text).toContain(
      "Wird ein Diktat nachbearbeitet, macht das der Server mit diesem Modell, in jedem Profil.",
    );
    expect(text).toContain("Neben dem Server ist kein Anbieter eingerichtet.");
    expect(text).not.toContain(
      "Die Nachbearbeitung ist noch nicht eingerichtet.",
    );
    expect(button("Einrichten")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  // A Latin name in a sentence written from right to left is a run of its
  // own (`ownRunIn` of src/lib/bidi.ts), so the sentence keeps its order.
  test("in Hebrew and Arabic the model's name is a run of its own", async () => {
    const run = `${String.fromCodePoint(0x2068)}Gemma 4 12B${String.fromCodePoint(0x2069)}`;
    for (const language of ["he", "ar"]) {
      await switchTestLanguage(language);
      await renderWithServer(SERVER_MODEL);
      expect(document.body.textContent).toContain(run);
      expect(rawTextIn()).toEqual([]);
      cleanup();
      await settle();
    }
    // Written from left to right, the name goes in as it is.
    await switchTestLanguage("en");
    await renderWithServer(SERVER_MODEL);
    expect(document.body.textContent).not.toContain(
      String.fromCodePoint(0x2068),
    );
  });

  // DanyWhere (user, 2026-12-08, "92: a"): under the server's card, the
  // provider's card says what the provider is for then, by the setting
  // `server_post_processing_fallback`: it steps in when the server doesn't
  // post-process, or it isn't asked to post-process dictations (user,
  // 2026-12-08, "107: a": the LLM check of the word lists asks it for a
  // dictation even then, so the sentence names the post-processing). What
  // the card offers otherwise (the sample, Disconnect) stays.
  const WAY_BACK = {
    server_post_processing_fallback: "profile_provider" as const,
  };
  const STEPS_IN =
    "“OpenRouter” steps in when the server doesn't post-process.";
  const NOT_ASKED =
    "“OpenRouter” isn't asked to post-process dictations while the server post-processes.";
  const ANSWERS: SetupAnswers = {
    texts_may_go: "free_services",
    subscription: "none",
  };
  /** How often `part` stands in what the page shows. */
  const times = (part: string) => visibleText().split(part).length - 1;

  test("a ready provider that is the way back: its card says that it steps in", async () => {
    await renderWithServer(
      { ...SERVER_MODEL, ...WAY_BACK },
      ready(),
      {},
      ANSWERS,
    );

    // Folded to one line, as the page shows it.
    const text = visibleText();
    expect(times(STEPS_IN)).toBe(1);
    expect(text).not.toContain(NOT_ASKED);
    expect(text.indexOf(ON_SERVER)).toBeLessThan(
      text.indexOf("Connected to “OpenRouter”"),
    );
    expect(text.indexOf("Connected to “OpenRouter”")).toBeLessThan(
      text.indexOf(STEPS_IN),
    );
    // Open as well, and what the card offers stays.
    await openCard();
    expect(times(STEPS_IN)).toBe(1);
    expect(has("Try it")).toBe(true);
    expect(has("Disconnect")).toBe(true);
    expect(has("Answer the questions again")).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("a ready provider without the way back: its card says that it isn't asked", async () => {
    const stored: Partial<AppSettings>[] = [
      // As it comes: the text as dictated.
      {},
      { server_post_processing_fallback: "keep_text" },
    ];
    for (const fallback of stored) {
      await renderWithServer(
        { ...SERVER_MODEL, ...fallback },
        ready(),
        {},
        ANSWERS,
      );
      expect(times(NOT_ASKED)).toBe(1);
      expect(visibleText()).not.toContain(STEPS_IN);
      await openCard();
      expect(times(NOT_ASKED)).toBe(1);
      expect(has("Try it")).toBe(true);
      expect(has("Disconnect")).toBe(true);
      expect(rawTextIn()).toEqual([]);
      cleanup();
      await settle();
    }
  });

  test("the model on this computer is named as its card names it", async () => {
    await renderWithServer(
      {
        ...SERVER,
        server_post_processing: { kind: "model", id: "ministral-3-14b" },
        ...WAY_BACK,
      },
      readyLocal(),
    );

    const text = visibleText();
    expect(text).toContain("On the server: Ministral 3 14B");
    expect(text).toContain("On this computer: Gemma 4 12B");
    expect(text).toContain(
      "“Gemma 4 12B” steps in when the server doesn't post-process.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("without a provider of one's own: no provider's card, and neither sentence", async () => {
    await renderWithServer({ ...SERVER_MODEL, ...WAY_BACK });

    const text = visibleText();
    expect(text).toContain(ON_SERVER);
    expect(text).toContain(NO_PROVIDER);
    expect(text).not.toContain("steps in when the server");
    expect(text).not.toContain("isn't asked to post-process");
    expect(has("Try it")).toBe(false);
  });

  test("without a model of the server's in use, the provider's card says neither", async () => {
    for (const app of NO_SERVER_MODEL) {
      await renderWithServer({ ...app, ...WAY_BACK }, ready(), {}, ANSWERS);
      expect(visibleText()).toContain("Connected to “OpenRouter”");
      expect(visibleText()).not.toContain("steps in when the server");
      expect(visibleText()).not.toContain("isn't asked to post-process");
      await openCard();
      expect(visibleText()).not.toContain("steps in when the server");
      expect(visibleText()).not.toContain("isn't asked to post-process");
      cleanup();
      await settle();
    }
  });

  test("the provider's two sentences in German", async () => {
    await switchTestLanguage("de");
    await renderWithServer({ ...SERVER_MODEL, ...WAY_BACK }, ready());
    expect(visibleText()).toContain(
      "„OpenRouter“ springt ein, wenn der Server nicht nachbearbeitet.",
    );
    expect(rawTextIn()).toEqual([]);
    cleanup();
    await settle();

    await renderWithServer(SERVER_MODEL, ready());
    expect(visibleText()).toContain(
      "„OpenRouter“ wird für die Nachbearbeitung von Diktaten nicht gefragt, solange der Server nachbearbeitet.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("in Hebrew the provider's name is a run of its own in its sentence", async () => {
    const run = `${String.fromCodePoint(0x2068)}OpenRouter${String.fromCodePoint(0x2069)}`;
    await switchTestLanguage("he");
    await renderWithServer({ ...SERVER_MODEL, ...WAY_BACK }, ready());
    expect(document.body.textContent).toContain(run);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("post-processing setup in German", () => {
  test("the questions and the buttons in plain words", async () => {
    await switchTestLanguage("de");
    await renderSetup();
    expect(visibleText()).toContain("Womit");
    expect(visibleText()).toContain("1. Wohin dürfen deine Texte?");
    await press(radio(/^Auch zu Gratisdiensten\./));
    expect(visibleText()).toContain("2. Hast du schon eines dieser Abos?");
    expect(radio(/^ChatGPT/).textContent).toBe(
      "ChatGPT Go, Plus, Pro oder Business",
    );
    await press(radio(/^Keines davon/));
    expect(visibleText()).toContain("Vorschlag: OpenRouter, gratis");
    expect(button("Ja, verbinden")).not.toBeNull();
    expect(button("Nein, anlegen")).not.toBeNull();
    await press(radio(/^ChatGPT/));
    expect(button("Mit ChatGPT fortfahren")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
    // The browser's texts after the callback are German too.
    signInStarts();
    await press(button("Mit ChatGPT fortfahren")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE_DE, null],
    ]);
  });

  test("the card says Nutzung verwalten", async () => {
    await switchTestLanguage("de");
    await renderSetup(
      ready({
        provider_id: "chatgpt",
        model: "gpt-6.2-sol",
        way: { kind: "chatgpt_plan", plan: "Plus", email: null },
      }),
    );
    await openCard("Ändern …");
    expect(visibleText()).toContain("Läuft über dein ChatGPT-Abo");
    expect(button("Nutzung verwalten")).not.toBeNull();
    expect(button("Ausprobieren")).not.toBeNull();
    expect(button("Trennen")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// What happens while the page isn't connected yet but shows nothing wrong.
describe("post-processing setup: the page around it", () => {
  test("without an answer from the backend the questions still come", async () => {
    mockCommand(
      "getPostProcessSetupStatus",
      async () => null as unknown as SetupStatus,
    );
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null),
      scope: DEFAULTS_SCOPE,
    });
    expect(visibleText()).toContain(Q1);
    expect(isVisible(screen.getByText(Q1))).toBe(true);
  });

  test("a “?” next to With What opens the manual's chapter", async () => {
    answerStatus(notReady());
    const opened: (string | undefined)[] = [];
    await renderPage(
      <OpenManualProvider value={(page) => opened.push(page)}>
        <PostProcessingSettings />
      </OpenManualProvider>,
      { settings: setupSettings(null), scope: DEFAULTS_SCOPE },
    );
    const help = screen.getByRole("button", {
      name: "Open the manual: Setting Up Post-Processing",
    });
    const title = screen.getByRole("heading", { name: TITLE });
    expect(title.parentElement?.contains(help)).toBe(true);
    await press(help);
    expect(opened).toEqual(["how-it-works/post-processing/"]);
    expect(rawTextIn()).toEqual([]);
  });
});
