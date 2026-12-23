// DanyWhere: when a way of post-processing ends, its notice offers the next
// step instead of all the questions (sidecar qa 2026-11-26_1840, section 5,
// and 2026-11-26_2250, 4.5): set it up, top up, change the key's limit,
// manage the plan's usage, change the setup, sign in again. The reason comes
// from Rust as the notice's detail, so the action shows on notices from Rust.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { Notice, UpdateNotesShown } from "@/bindings";
import type { NavLocation } from "@/lib/navigation";
import { useNoticeStore } from "@/stores/noticeStore";
import { useNavigationRequest } from "@/stores/navigationRequestStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { Dialog } from "@/components/ui/Dialog";
import { WhatsNewGate } from "@/components/whats-new";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { mockIpc } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  BROWSER_PAGE,
  openedUrls,
  setupSettings,
  signInStarts,
} from "@/test/postProcessSetupFixtures";
import { NoticePanel } from "./NoticePanel";
import { expectSame } from "@/test/same";

const OPENROUTER = { providerId: "openrouter", provider: "OpenRouter" };
const CHATGPT = { providerId: "chatgpt", provider: "ChatGPT" };
const OPENAI = { providerId: "openai", provider: "OpenAI" };
const ANTHROPIC = { providerId: "anthropic", provider: "Anthropic" };
const GEMINI = { providerId: "gemini", provider: "Google Gemini" };

const failedWith = (reason: string, provider: object): Notice => ({
  code: "PostProcessFailed",
  level: "warning",
  source: "dictation",
  detail: JSON.stringify({ reason, ...provider }),
  cause: "person",
});

const showToast = async (shown: Notice) => {
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
  });
};

const button = (name: string) => screen.queryByRole("button", { name });
const POST_PROCESS_PAGE: NavLocation = {
  kind: "defaults",
  page: "postprocessing",
};

describe("a post-processing notice with its next step", () => {
  for (const reason of ["no-provider", "no-model", "no-api-key"]) {
    test(`${reason}: Set up opens the setup`, async () => {
      await showToast(failedWith(reason, OPENAI));
      await press(button("Set up")!);
      expect(useNavigationRequest.getState().requested).toEqual(
        POST_PROCESS_PAGE,
      );
      expect(rawTextIn()).toEqual([]);
    });
  }

  // The toast lies above a dialog, whose text a change of the page would
  // drop (`openLocation`).
  test("Set up leaves an open dialog and its page alone", async () => {
    await renderPage(
      <>
        <NoticePanel />
        <Dialog open title="Typing" closeLabel="Close" onOpenChange={() => {}}>
          <input />
        </Dialog>
      </>,
    );
    const shown = failedWith("no-provider", OPENAI);
    await act(async () => {
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    const before = usePostProcessSetupStore.getState();
    await press(button("Set up")!);
    expect(useNavigationRequest.getState().requested).toBeNull();
    expect(usePostProcessSetupStore.getState() === before).toBe(true);
  });

  test("Set up closes What's New and opens the setup", async () => {
    const news: UpdateNotesShown = {
      versions: [
        {
          version: "0.12.0",
          date: "2026-12-20",
          markdown: "## Headline\n\nNews.",
          english_instead: false,
        },
      ],
      folded: false,
      newest_has_note: true,
    };
    mockIpc("plugin:app|version", () => "0.12.0");
    mockCommand("getNewsAfterUpdate", async () => news);
    mockCommand("updateNewsSeen", async () => ok(null));
    await renderPage(
      <>
        <NoticePanel />
        <WhatsNewGate />
      </>,
      { settings: settingsWith() },
    );
    await settle();
    expect(screen.queryAllByRole("dialog").length).toBe(1);

    const shown = failedWith("no-provider", OPENAI);
    await act(async () => {
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    await press(button("Set up")!);
    await settle();
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    expect(useNavigationRequest.getState().requested).toEqual(
      POST_PROCESS_PAGE,
    );
  });

  test("Set up leaves both open when a protected dialog sits beside What's New", async () => {
    const news: UpdateNotesShown = {
      versions: [
        {
          version: "0.12.0",
          date: "2026-12-20",
          markdown: "## Headline\n\nNews.",
          english_instead: false,
        },
      ],
      folded: false,
      newest_has_note: true,
    };
    mockIpc("plugin:app|version", () => "0.12.0");
    mockCommand("getNewsAfterUpdate", async () => news);
    mockCommand("updateNewsSeen", async () => ok(null));
    await renderPage(
      <>
        <NoticePanel />
        <WhatsNewGate />
        <Dialog open title="Typing" closeLabel="Close" onOpenChange={() => {}}>
          <input />
        </Dialog>
      </>,
      { settings: settingsWith() },
    );
    await settle();
    expect(screen.queryAllByRole("dialog").length).toBe(2);

    const shown = failedWith("no-provider", OPENAI);
    await act(async () => {
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    const before = usePostProcessSetupStore.getState();
    await press(button("Set up")!);
    await settle();
    expect(screen.queryAllByRole("dialog").length).toBe(2);
    expect(callsOf("updateNewsSeen")).toEqual([]);
    expect(useNavigationRequest.getState().requested).toBeNull();
    expect(usePostProcessSetupStore.getState() === before).toBe(true);
  });

  test("free-daily-limit: the sentence, and Top up opens OpenRouter's credit", async () => {
    await showToast(failedWith("free-daily-limit", OPENROUTER));
    expect(visibleText()).toContain(
      "The free dictations at “OpenRouter” are used up for today (50 a day); go on tomorrow, or top up once.",
    );
    await press(button("Top up")!);
    expect(openedUrls()).toEqual(["https://openrouter.ai/settings/credits"]);
  });

  test("no-credit at OpenRouter: Top up", async () => {
    await showToast(failedWith("no-credit", OPENROUTER));
    await press(button("Top up")!);
    expect(openedUrls()).toEqual(["https://openrouter.ai/settings/credits"]);
  });

  test("key-limit: Change limit opens the keys at OpenRouter", async () => {
    await showToast(failedWith("key-limit", OPENROUTER));
    expect(visibleText()).toContain(
      "The key's spending limit at “OpenRouter” is reached; change it there.",
    );
    await press(button("Change limit")!);
    expect(openedUrls()).toEqual(["https://openrouter.ai/settings/keys"]);
  });

  // Only OpenRouter limits a key's spending; elsewhere limits are the
  // organization's or the project's, on the usage page (sidecar qa
  // 2026-11-26_2250, "Prüfung der Adressen").
  for (const [provider, url] of [
    [ANTHROPIC, "https://platform.claude.com/settings/spend-limits"],
    [GEMINI, "https://aistudio.google.com/usage"],
  ] as const) {
    test(`key-limit at ${provider.provider}: Manage usage opens its usage page`, async () => {
      await showToast(failedWith("key-limit", provider));
      expectSame(button("Change limit"), null);
      await press(button("Manage usage")!);
      expect(openedUrls()).toEqual([url]);
    });
  }

  test("plan-limit: Manage usage opens ChatGPT's usage", async () => {
    await showToast(failedWith("plan-limit", CHATGPT));
    expect(visibleText()).toContain(
      "Your plan's usage limit with “ChatGPT” is reached for now.",
    );
    await press(button("Manage usage")!);
    expect(openedUrls()).toEqual(["https://chatgpt.com/settings/usage"]);
  });

  test("plan-not-eligible: Change setup opens the questions", async () => {
    await showToast(failedWith("plan-not-eligible", CHATGPT));
    expect(visibleText()).toContain(
      "Your plan with “ChatGPT” doesn't include use in other apps.",
    );
    await press(button("Change setup")!);
    expect(useNavigationRequest.getState().requested).toEqual(
      POST_PROCESS_PAGE,
    );
  });

  test("sign-in-expired: Sign in again starts the sign-in", async () => {
    signInStarts();
    await showToast(failedWith("sign-in-expired", CHATGPT));
    expect(visibleText()).toContain(
      "The sign-in with “ChatGPT” has expired; sign in again.",
    );
    await press(button("Sign in again")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
    ]);
    expect(useNavigationRequest.getState().requested).toEqual(
      POST_PROCESS_PAGE,
    );
  });

  // The answers say which way the new sign-in is for (sidecar qa
  // 2026-11-26_2250, D, H1).
  test("sign-in-expired at OpenRouter: Sign in again keeps to the way with credit", async () => {
    signInStarts();
    await renderPage(<NoticePanel />, {
      settings: setupSettings({
        texts_may_go: "not_kept",
        subscription: "none",
        next_step: "credit",
      }),
    });
    await act(async () => {
      const shown = failedWith("sign-in-expired", OPENROUTER);
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    await press(button("Sign in again")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "credit"],
    ]);
  });

  // Before the setup was ever finished, the first dictation with an
  // instruction says so in plain words, not as a missing model of a provider
  // nobody chose (sidecar qa 2026-11-26_2250, D, M7).
  test("not-set-up: its own title, the sentence, and Set up", async () => {
    await showToast(failedWith("not-set-up", {}));
    const text = visibleText();
    expect(text).toContain("Post-Processing Not Set Up");
    expect(text).not.toContain("Without Post-Processing");
    expect(text).toContain("Post-processing isn't set up yet.");
    await press(button("Set up")!);
    expect(useNavigationRequest.getState().requested).toEqual(
      POST_PROCESS_PAGE,
    );
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere's own model whose file isn't there (not downloaded yet, or
  // deleted in Storage): the setup downloads it again.
  test("local-model-missing: the sentence, and Set up", async () => {
    await showToast(
      failedWith("local-model-missing", {
        providerId: "local",
        provider: "DanyWhere (local)",
        model: "gemma-4-12b",
      }),
    );
    expect(visibleText()).toContain(
      "The model on this computer isn't downloaded; set it up again under Post Process.",
    );
    await press(button("Set up")!);
    expect(useNavigationRequest.getState().requested).toEqual(
      POST_PROCESS_PAGE,
    );
    expect(rawTextIn()).toEqual([]);
  });

  // ChatGPT after Disconnect, or a session OpenAI no longer takes (D, M2).
  test("no-sign-in at ChatGPT: the sentence, and Sign in again", async () => {
    signInStarts();
    await showToast(failedWith("no-sign-in", CHATGPT));
    expect(visibleText()).toContain("You aren't signed in with “ChatGPT”.");
    expect(visibleText()).not.toContain("API key");
    await press(button("Sign in again")!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["chatgpt", BROWSER_PAGE, null],
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("free-busy and rate-limited: a sentence, no action", async () => {
    await showToast(failedWith("free-busy", OPENROUTER));
    expect(visibleText()).toContain(
      "The free models at “OpenRouter” are busy right now; try again in a moment.",
    );
    await act(async () => {
      const shown = failedWith("rate-limited", {
        providerId: "groq",
        provider: "Groq",
      });
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(visibleText()).toContain(
      "“Groq” limits how much may be sent per minute; wait a moment and dictate again.",
    );
    expectSame(button("Top up"), null);
    expectSame(button("Set up"), null);
  });

  test("a reason without a next step has no button", async () => {
    await showToast(failedWith("unreachable", OPENAI));
    expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual([
      "",
    ]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await showToast(failedWith("plan-limit", CHATGPT));
    expect(button("Nutzung verwalten")).not.toBeNull();
    await act(async () => {
      const shown = failedWith("no-api-key", OPENAI);
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(button("Einrichten")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);

    await act(async () => {
      const shown = failedWith("not-set-up", {});
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(visibleText()).toContain("Nachbearbeitung nicht eingerichtet");
    expect(visibleText()).toContain(
      "Die Nachbearbeitung ist noch nicht eingerichtet.",
    );
    await act(async () => {
      const shown = failedWith("no-sign-in", CHATGPT);
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(visibleText()).toContain(
      "Beim Anbieter „ChatGPT“ bist du nicht angemeldet.",
    );
    expect(button("Neu anmelden")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});
