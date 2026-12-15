// DanyWhere: the one-time offer to dictate on DanyWhere's server, for an
// installation from before it (the user's 298 b, points 2 and 4): a short
// text, "Sign in with Google" on the onboarding's way, "Later", and a box,
// off out of the box, that deletes the downloaded speech models once the
// person dictates on the server.
import { afterEach, describe, expect, mock, test } from "bun:test";
import { screen, waitFor } from "@testing-library/react";
import type {
  ServerKind,
  ServerOffer as Offer,
  ServerSignInState,
  ServerState,
} from "@/bindings";
import { ServerOffer } from "./ServerOffer";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { SUPPORTED_LANGUAGES, switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const CONSOLE = "https://account.danywhere.net";
const EMAIL = "anna@example.com";

const TITLE = "Dictate on DanyWhere's server";
const LINE =
  "Nothing to download. Your recordings go to DanyWhere's server, which sends the text back.";
const WHO_GETS_IN =
  "Sign in with Google. With an invitation you're in right away; without one, we have to let you in first.";
const BOX = "Delete the downloaded speech models (frees 1.6 GB)";
const WHEN = "Only once you dictate on the server.";
const LATER_HINT = "You can sign in later under App Settings › Server.";
const WITH_GOOGLE = "Sign in with Google";
const WAITING_FOR_BROWSER = "Waiting for the browser …";
const ALMOST = "Almost there";
const USE_COMPUTER = "Use this computer instead";
const YOU_RE_IN = "You're in";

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
});
const link = (status: ServerState["status"]): ServerState => ({
  status,
  server: status === "connected" ? "api.danywhere.net" : null,
  version: null,
  live_models: [],
  text_models: [],
  post_process_models: [],
  post_process_forwards: [],
  speech_models: null,
  reason: null,
});

const TWO_MODELS: Offer = { models: 2, size_mb: 1640, speech_here: "yes" };
// 172 a: on a computer that runs no speech models the offer says why.
const INTEL_MAC =
  "DanyWhere's speech models don't run on a Mac with an Intel processor.";
const WITHOUT_AVX2 =
  "DanyWhere's speech models need a processor with AVX2, which this computer lacks.";
const SERVER_ONLY =
  "Coming versions of DanyWhere will turn speech into text on a server only. The speech models already here keep working until then.";

const renderOffer = async ({
  offer = TWO_MODELS,
  kind = "danywhere",
}: { offer?: Offer; kind?: ServerKind } = {}) => {
  let signInNow = signedOut();
  let stateNow = link("off");
  mockCommand("getServerSignIn", async () => signInNow);
  mockCommand("getServerState", async () => stateNow);
  mockCommand("startServerSignIn", async (provider) => {
    signInNow = { ...signInNow, in_progress: provider };
    return ok(null);
  });
  const done = mock(() => {});
  const rendered = await renderPage(
    <ServerOffer offer={offer} onDone={done} serverRecheckMs={20} />,
    {
      settings: settingsWith({
        app: { onboarding_completed: true, server_kind: kind },
      }),
    },
  );
  return {
    ...rendered,
    done,
    says: (next: { signIn?: ServerSignInState; state?: ServerState }) => {
      if (next.signIn) signInNow = next.signIn;
      if (next.state) stateNow = next.state;
    },
  };
};

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });
const box = () => screen.queryByRole("checkbox") as HTMLInputElement | null;

/** Starts the sign-in from the offer, once its provider is known. */
const signIn = async () => {
  await waitFor(() =>
    expect(button(WITH_GOOGLE)?.hasAttribute("disabled")).toBe(false),
  );
  await press(button(WITH_GOOGLE)!);
};

afterEach(() => {
  localStorage.clear();
});

describe("the offer to dictate on DanyWhere's server", () => {
  test("it says what the server does and marks itself shown", async () => {
    await renderOffer();
    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain(LINE);
    expect(text).toContain(WHO_GETS_IN);
    expect(text).toContain(LATER_HINT);
    expect(callsOf("serverOfferShown").length).toBe(1);
    expect(rawTextIn()).toEqual([]);
  });

  // The footer gives the hint whatever its two buttons leave; a button that
  // shrinks breaks "Mit Google anmelden" over two lines (sidecar qa
  // 2026-12-12_2022, finding 1). happy-dom lays nothing out, so this reads
  // the classes that keep a button whole.
  test("its two buttons keep their words on one line", async () => {
    await renderOffer();
    const wrapping = [button("Later")!, button(WITH_GOOGLE)!]
      .filter(
        ({ className }) =>
          !/(^|\s)whitespace-nowrap(\s|$)/.test(className) ||
          !/(^|\s)shrink-0(\s|$)/.test(className),
      )
      .map(({ textContent }) => textContent);
    expect(wrapping).toEqual([]);
  });

  // "… unter App-Einstellungen › Server." broke with "›" at the start of
  // the second line: a line may break neither before nor after it.
  test("the hint's place never breaks beside ›, in any language", async () => {
    const NO_BREAK = /[  ⁠]/;
    const breakable: string[] = [];
    for (const { code } of SUPPORTED_LANGUAGES) {
      await switchTestLanguage(code);
      const { unmount } = await renderOffer();
      const text = document.body.textContent ?? "";
      const at = text.indexOf("›");
      if (at < 0) breakable.push(`${code}: no ›`);
      else if (!NO_BREAK.test(text[at - 1]) || !NO_BREAK.test(text[at + 1]))
        breakable.push(`${code}: ${text.slice(at - 12, at + 10)}`);
      unmount();
    }
    expect(breakable).toEqual([]);
  });

  test("the box names what it frees, says when, and is off", async () => {
    await renderOffer();
    expect(box()).not.toBeNull();
    expect(box()!.checked).toBe(false);
    expect(visibleText()).toContain(BOX);
    expect(visibleText()).toContain(WHEN);
  });

  test("without downloaded models there is no box", async () => {
    await renderOffer({
      offer: { models: 0, size_mb: 0, speech_here: "yes" },
    });
    expectSame(box(), null);
    expect(visibleText()).not.toContain(WHEN);
  });

  test("Later ends the offer and signs in nowhere", async () => {
    const { done } = await renderOffer();
    await press(button("Later")!);
    expect(done).toHaveBeenCalledTimes(1);
    expect(callsOf("startServerSignIn")).toEqual([]);
    expect(callsOf("changeServerKindSetting")).toEqual([]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([]);
  });

  test("Sign in with Google takes the onboarding's way and sends the box", async () => {
    const { done } = await renderOffer();
    await press(box()!);
    await signIn();
    expect(callsOf("changeServerKindSetting")).toEqual([["sharplight"]]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([[true]]);
    expect(callsOf("removeModelsOnceOnServer")).toEqual([[true]]);
    expect(callsOf("startServerSignIn").map(([provider]) => provider)).toEqual([
      "google",
    ]);
    await waitFor(() => expect(visibleText()).toContain(WAITING_FOR_BROWSER));
    expect(done).not.toHaveBeenCalled();
  });

  test("a box left empty is sent as such", async () => {
    await renderOffer();
    await signIn();
    expect(callsOf("removeModelsOnceOnServer")).toEqual([[false]]);
  });

  test("a Sharplight server chosen already keeps its kind", async () => {
    await renderOffer({ kind: "sharplight" });
    await signIn();
    expect(callsOf("changeServerKindSetting")).toEqual([]);
    expect(callsOf("changeServerEnabledSetting")).toEqual([[true]]);
  });

  test("not let in yet, this computer's way puts the kind back and keeps the models", async () => {
    const { done, says } = await renderOffer();
    await press(box()!);
    await signIn();
    says({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    await press(button(USE_COMPUTER)!);
    expect(callsOf("changeServerKindSetting")).toEqual([
      ["sharplight"],
      ["danywhere"],
    ]);
    expect(callsOf("removeModelsOnceOnServer")).toEqual([[true], [false]]);
    expect(done).toHaveBeenCalledTimes(1);
  });

  test("on an Intel Mac it says why, and that the models here keep working until then", async () => {
    await renderOffer({ offer: { ...TWO_MODELS, speech_here: "intel_mac" } });
    await waitFor(() => expect(visibleText()).toContain(INTEL_MAC));
    expect(visibleText()).toContain(SERVER_ONLY);
    expect(visibleText()).toContain(TITLE);
    expect(rawTextIn()).toEqual([]);
  });

  test("on a processor without AVX2 it says its own reason", async () => {
    await renderOffer({
      offer: { ...TWO_MODELS, speech_here: "without_avx2" },
    });
    await waitFor(() => expect(visibleText()).toContain(WITHOUT_AVX2));
    expect(visibleText()).toContain(SERVER_ONLY);
  });

  test("where speech models run it says nothing of it", async () => {
    await renderOffer();
    await waitFor(() => expect(visibleText()).toContain(TITLE));
    expect(visibleText()).not.toContain(SERVER_ONLY);
    expect(visibleText()).not.toContain(INTEL_MAC);
  });

  test("where no speech model runs, not let in yet, there is no way to this computer", async () => {
    const { says } = await renderOffer({
      offer: { ...TWO_MODELS, speech_here: "intel_mac" },
    });
    await signIn();
    says({ signIn: notLetIn() });
    await waitFor(() => expect(visibleText()).toContain(ALMOST));
    expectSame(button(USE_COMPUTER), null);
  });

  test("let in, it chooses the server's model and Continue ends the offer", async () => {
    const { done, says } = await renderOffer();
    await signIn();
    says({ signIn: letIn(), state: link("connected") });
    await waitFor(() => expect(visibleText()).toContain(YOU_RE_IN));
    await waitFor(() => expect(callsOf("chooseServerModel").length).toBe(1));
    await press(button("Continue")!);
    expect(done).toHaveBeenCalledTimes(1);
    expect(callsOf("changeServerKindSetting")).toEqual([["sharplight"]]);
  });
});
