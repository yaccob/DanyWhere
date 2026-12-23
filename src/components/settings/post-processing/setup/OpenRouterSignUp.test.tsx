// DanyWhere: connecting OpenRouter for someone who has no account there yet
// (sidecar qa 2026-11-29_2005_auftrag-openrouter-registrierung). The card asks
// first whether there is an account: "No" shows the two steps, account and
// then allowing DanyWhere, with a button that opens the authorization page
// again, for example after it was closed, and moves on to the second step
// when the user comes back to DanyWhere. OpenRouter brings a new account
// from its sign-up back to the authorization page (read in its public script
// on 2026-12-23, not tried with a new account), so no text asks to come back
// and open the page again. ChatGPT's sign-in, which shares the waiting view,
// keeps that sentence. The texts describe what comes without quoting
// OpenRouter's buttons, which may change.
import { beforeEach, describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { act, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import {
  BROWSER_PAGE,
  answerStatus,
  notReady,
  setupSettings,
  signInStarts,
} from "@/test/postProcessSetupFixtures";
import { expectSame } from "@/test/same";

const FREE = /^Also to free services\./;
const NOT_KEPT =
  /^Only to a service that processes them and doesn't keep them\./;
const NONE = /^None of these/;

const QUESTION = "Do you already have an account at OpenRouter?";
const YES = "Yes, connect";
const NO = "No, create one";
const STEP_1 = "Create your account at OpenRouter";
const STEP_2 = "Allow DanyWhere";
const COME_BACK = "Once your account is ready, come back here.";
/** A line that shows only while the first step is under way. */
const WHILE_SIGNING_UP =
  "If OpenRouter shows you an API key, you don't need to copy it: DanyWhere gets its own.";
const FINISH = "Finish in the browser.";
const SIGNED_UP_FIRST = "If you had to sign up first";
const LOCALES = join(import.meta.dir, "../../../../i18n/locales");
// OpenRouter asked the user for a code by email before "Authorize" (Dev
// check of 2026-11-29); "may" keeps the sentence true if that changes.
const EMAIL_CODE =
  "OpenRouter may first send you a code by email to confirm it's you.";

const radio = (name: RegExp | string) => screen.getByRole("radio", { name });
const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The setup's page with the answers that lead to OpenRouter's free way, or
 * with `credit` to its way with credit. */
const toOpenRouter = async (credit = false) => {
  answerStatus(notReady());
  await renderPage(<PostProcessingSettings />, {
    settings: setupSettings(),
    scope: DEFAULTS_SCOPE,
  });
  if (credit) {
    await press(radio(NOT_KEPT));
    await press(radio(NONE));
    await press(radio(/^Top up once/));
  } else {
    await press(radio(FREE));
    await press(radio(NONE));
  }
};

/** DanyWhere's window loses the focus (the browser comes to the front) and
 * gets it back. */
const leaveAndComeBack = async () => {
  await act(async () => {
    window.dispatchEvent(new Event("blur"));
  });
  await act(async () => {
    window.dispatchEvent(new Event("focus"));
  });
  await settle();
};

/** OpenRouter's buttons and screens that DanyWhere's texts no longer quote. */
const QUOTES = ["Authorize", "I'll do this later", "You're all set"];

beforeEach(() => {
  setOsType("macos");
});

describe("post-processing setup: an OpenRouter account first", () => {
  test("the card asks whether there is an account, and quotes none of OpenRouter's buttons", async () => {
    await toOpenRouter();

    const text = visibleText();
    expect(text).toContain("Suggestion: OpenRouter, free");
    expect(text).toContain(
      "An account with OpenRouter, then allow DanyWhere access, done. Up to 50 dictations a day.",
    );
    expect(text).toContain(QUESTION);
    expect(button(YES)).not.toBeNull();
    expect(button(NO)).not.toBeNull();
    for (const quote of QUOTES) expect(text).not.toContain(quote);
    expect(rawTextIn()).toEqual([]);
  });

  test("Yes: the sign-in as before, waiting with Open the page again", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(YES)!);

    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
    const text = visibleText();
    expect(text).toContain("Waiting for the browser …");
    expect(button("Open the page again")).not.toBeNull();
    expect(text).toContain(FINISH);
    expect(text).not.toContain(SIGNED_UP_FIRST);
    expect(text).toContain(EMAIL_CODE);
    expect(text).not.toContain(STEP_1);
    expect(text).not.toContain(QUESTION);
  });

  test("No: the same sign-in, then the two steps with what to expect", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);

    // OpenRouter's authorization page leads a new user to its sign-up.
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
    const text = visibleText();
    expect(text).not.toContain(QUESTION);
    expect(text).toContain(STEP_1);
    expect(text).toContain(
      "Quickest: sign up with an account you already have, such as Google. That saves a password and a code by email.",
    );
    expect(text).toContain(
      "The free models need no payment method. If OpenRouter asks for one, you can skip that.",
    );
    expect(text).toContain(WHILE_SIGNING_UP);
    expect(text).not.toContain(COME_BACK);
    expect(text).toContain(STEP_2);
    // The code comes with step 2, not while signing up.
    expect(text).not.toContain(EMAIL_CODE);
    expect(button("Continue")).not.toBeNull();
    expect(button("Cancel")).not.toBeNull();
    expectSame(button("Open the page again"), null);
    for (const quote of QUOTES) expect(text).not.toContain(quote);
    expect(rawTextIn()).toEqual([]);
  });

  test("Continue opens the authorization page again and says what comes", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
    await press(button("Continue")!);

    expect(callsOf("reopenPostProcessSignIn")).toEqual([[]]);
    const text = visibleText();
    expect(text).toContain(
      "OpenRouter asks whether DanyWhere may use your account. Allow it, and DanyWhere connects by itself.",
    );
    expect(text).toContain(EMAIL_CODE);
    expect(text).not.toContain(WHILE_SIGNING_UP);
  });

  test("ChatGPT's sign-in still says what to do after signing up, and nothing about OpenRouter's code", async () => {
    answerStatus(notReady());
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(),
      scope: DEFAULTS_SCOPE,
    });
    await press(radio(FREE));
    await press(radio(/^ChatGPT/));
    signInStarts();
    await press(button("Continue with ChatGPT")!);

    const text = visibleText();
    expect(text).toContain("Waiting for the browser …");
    expect(text).toContain(
      "Finish in the browser. If you had to sign up first, press “Open the page again”.",
    );
    expect(text).not.toContain(EMAIL_CODE);
  });

  test("coming back to DanyWhere moves on to the second step", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
    expect(visibleText()).toContain(WHILE_SIGNING_UP);

    await leaveAndComeBack();

    const text = visibleText();
    expect(text).not.toContain(WHILE_SIGNING_UP);
    expect(text).toContain(
      "OpenRouter asks whether DanyWhere may use your account. Allow it, and DanyWhere connects by itself.",
    );
    // The first step stays named, done.
    expect(text).toContain(STEP_1);
    // Enter goes on at once.
    expectSame(document.activeElement, button("Continue"));
    expect(callsOf("reopenPostProcessSignIn")).toEqual([]);
  });

  test("a focus without leaving first moves nothing", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
    await settle();

    expect(visibleText()).toContain(WHILE_SIGNING_UP);
  });

  test("Cancel ends the two steps and asks again", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
    await press(button("Cancel")!);

    expect(callsOf("cancelPostProcessSignIn")).toEqual([[]]);
    const text = visibleText();
    expect(text).not.toContain(STEP_1);
    expect(text).toContain(QUESTION);
  });

  test("a failed sign-in of a new account tries again with the two steps", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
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
    expect(callsOf("startPostProcessSignIn")).toHaveLength(2);
    expect(visibleText()).toContain(STEP_1);
    expect(visibleText()).toContain(WHILE_SIGNING_UP);
  });

  test("the way with credit: the payment method for the top-up, and nothing sent before it", async () => {
    await toOpenRouter(true);

    const card = visibleText();
    expect(card).toContain("Suggestion: OpenRouter with credit");
    expect(card).toContain(
      "An account with OpenRouter, allow DanyWhere access, then top up once from $5.",
    );
    expect(card).toContain(
      "Until the account has credit, DanyWhere sends nothing.",
    );
    signInStarts();
    await press(button(NO)!);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "credit"],
    ]);
    const text = visibleText();
    expect(text).toContain(
      "Topping up needs a payment method. You can add it while signing up or later.",
    );
    expect(text).not.toContain("free models");
    for (const quote of QUOTES) expect(text).not.toContain(quote);
  });

  test("in German, without a key or placeholder left", async () => {
    await toOpenRouter();
    signInStarts();
    await press(button(NO)!);
    await switchTestLanguage("de");
    await settle();

    const text = visibleText();
    expect(text).toContain("Leg dein Konto bei OpenRouter an");
    expect(text).toContain("DanyWhere erlauben");
    expect(rawTextIn()).toEqual([]);
    const next = button("Weiter");
    expect(next).not.toBeNull();
    expect(isVisible(next!)).toBe(true);
  });

  test("no language asks OpenRouter's new user to come back and open the page again", () => {
    const languages = readdirSync(LOCALES).sort();
    expect(languages).toHaveLength(28);
    for (const language of languages) {
      const file = join(LOCALES, language, "translation.json");
      const setup = JSON.parse(readFileSync(file, "utf8")).settings
        .postProcessing.setup;
      const again: string = setup.signIn.reopen;
      expect([language, setup.signIn.waitingHint.includes(again)]).toEqual([
        language,
        false,
      ]);
      expect([language, setup.openrouter.newAccount.comeBack]).toEqual([
        language,
        undefined,
      ]);
      // ChatGPT's sentence is the short one and the advice about its button.
      const chatgpt: string = setup.chatgpt.waitingHint ?? "";
      expect([
        language,
        chatgpt.startsWith(setup.signIn.waitingHint),
        chatgpt.includes(again),
      ]).toEqual([language, true, true]);
    }
  });
});
