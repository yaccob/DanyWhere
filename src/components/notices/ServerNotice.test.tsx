// DanyWhere: the notice "Server Didn't Transcribe" (a DanyWhere server set
// in the settings didn't answer or couldn't run a recording, and this
// computer transcribed instead) offers the way to the page Server, where
// the reason and the settings are (sidecar
// qa/2026-12-08_1220_auftrag-server-seite-verlauf-und-menue-bauen.md). The
// tray's line about the server asks the window for the same page.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { Notice } from "@/bindings";
import type { NavLocation } from "@/lib/navigation";
import { useNoticeStore } from "@/stores/noticeStore";
import {
  listenForPageRequests,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";
import { emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { NoticePanel } from "./NoticePanel";
import { expectSame } from "@/test/same";

const SERVER_PAGE: NavLocation = { kind: "application", page: "server" };

const serverDidNotTranscribe: Notice = {
  code: "ServerDidNotTranscribe",
  level: "warning",
  source: "model",
  detail: null,
  cause: "person",
};

const showToast = async (shown: Notice) => {
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
  });
};

const button = (name: string) => screen.queryByRole("button", { name });

describe("the notice that the server didn't transcribe", () => {
  test("says what happened, and its button opens the page Server", async () => {
    await showToast(serverDidNotTranscribe);
    const toast = visibleText();
    expect(toast).toContain("Server Didn't Transcribe");
    expect(toast).toContain(
      "The server didn't answer or couldn't do it, so this computer transcribed instead.",
    );
    expect(useNavigationRequest.getState().requested).toBeNull();

    const open = button("Open Server Settings");
    expect(open === null).toBe(false);
    await press(open!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await showToast(serverDidNotTranscribe);
    expect(visibleText()).toContain("Server hat nicht transkribiert");
    const open = button("Server-Einstellungen öffnen");
    expect(open === null).toBe(false);
    await press(open!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("another notice about the model has no such button", async () => {
    await showToast({
      code: "ModelLoadFailed",
      level: "error",
      source: "model",
      detail: null,
      cause: "app",
    });
    expectSame(button("Open Server Settings"), null);
  });
});

// DanyWhere: on a computer with the dictation's model the server's failure
// costs nothing, and the notice still says why it failed and what helps,
// in the sentence the page Server, the tray's and the footer's line and a
// dictation without the model's files read (lib/serverNeeded.ts).
const didNotTranscribe = (detail: string | null): Notice => ({
  ...serverDidNotTranscribe,
  detail,
});
const HERE = "This computer transcribed the dictation instead.";

describe("the notice that the server didn't transcribe, by its reason", () => {
  const cases: [string, string, string][] = [
    [
      "sign_in_expired",
      "Your sign-in to the server has expired: sign in again.",
      "Sign In",
    ],
    [
      "not_unlocked",
      "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.",
      "Open Server Settings",
    ],
    // The server's sign-in can't work as it is set up: the page Server's
    // sentence, never "not let in".
    [
      "sign_in_misconfigured",
      "The server's sign-in isn't set up correctly: tell whoever runs the server.",
      "Open Server Settings",
    ],
    [
      "busy",
      "The server is busy: try again in a moment.",
      "Open Server Settings",
    ],
    [
      "unreachable",
      "The server can't be reached: check the connection; on a hotel's or a company's network, sign in to the network in the browser first.",
      "Open Server Settings",
    ],
    [
      "key_refused",
      "The server doesn't accept the access key: check it on the page Server.",
      "Open Server Settings",
    ],
    [
      "unknown",
      "The server can't take this dictation right now.",
      "Open Server Settings",
    ],
  ];
  for (const [id, sentence, action] of cases) {
    test(`${id}: names it, says that this computer wrote the text, and leads on`, async () => {
      await showToast(didNotTranscribe(id));
      const toast = visibleText();
      expect(toast).toContain("Server Didn't Transcribe");
      expect(toast).toContain(`${sentence} ${HERE}`);
      expect(toast).not.toContain("didn't answer or couldn't do it");
      // The id itself never shows (where it is no word of the sentence).
      if (!sentence.includes(id)) expect(toast).not.toContain(id);
      const next = button(action);
      expect(next === null).toBe(false);
      await press(next!);
      expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
      expect(rawTextIn()).toEqual([]);
    });
  }

  test("in Japanese, without a space between the sentences", async () => {
    await switchTestLanguage("ja");
    await showToast(didNotTranscribe("busy"));
    expect(visibleText()).toContain(
      "しばらくしてからもう一度お試しください。代わりにこのコンピュータ",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: a dictation without a local speech model, which the server
// can't take: the recording goes to History, and the notice says why, by
// the reason's id in its detail (branch feat/dictate-without-local-model).
const serverNeeded = (detail: string | null): Notice => ({
  code: "ServerNeededForDictation",
  level: "error",
  source: "dictation",
  detail,
  cause: "person",
});
const NEEDED_GENERAL =
  "This computer has no speech model of its own, so this dictation can't be transcribed now. The recording is kept in History: transcribe it again there once the server works, or download a speech model under Models.";

// Signed out, what helps is to sign in (finding 3 of the sidecar's
// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md).
const NEEDED_SIGN_IN =
  "This computer has no speech model of its own, so this dictation can't be transcribed now. Open the server settings and sign in; the recording is kept in History, where you can transcribe it again afterwards.";

describe("the notice that a dictation needs the server", () => {
  test("names the reason, says what to do, and opens the page Server", async () => {
    await showToast(serverNeeded("unreachable"));
    const toast = visibleText();
    expect(toast).toContain("Server Can't Be Reached");
    expect(toast).toContain(
      `The server can't be reached: check the connection; on a hotel's or a company's network, sign in to the network in the browser first. ${NEEDED_GENERAL}`,
    );
    // The id itself never shows.
    expect(toast).not.toContain("unreachable");
    const open = button("Open Server Settings");
    expect(open === null).toBe(false);
    await press(open!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("signed out, it says so in its title and leads to the sign-in", async () => {
    await showToast(serverNeeded("not_signed_in"));
    const toast = visibleText();
    expect(toast).toContain("Signed Out of the Server");
    expect(toast).not.toContain("Server Needed for Dictation");
    expect(toast).toContain(
      `You aren't signed in to the server: sign in again. ${NEEDED_SIGN_IN}`,
    );
    expect(toast).not.toContain("not_signed_in");
    const signIn = button("Sign In");
    expect(signIn === null).toBe(false);
    await press(signIn!);
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);
    expect(rawTextIn()).toEqual([]);
  });

  test("a reason this app doesn't know reads as the server not taking it", async () => {
    await showToast(serverNeeded("something_new"));
    const toast = visibleText();
    expect(toast).toContain(
      `The server can't take this dictation right now. ${NEEDED_GENERAL}`,
    );
    expect(toast).not.toContain("something_new");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await showToast(serverNeeded("busy"));
    const toast = visibleText();
    expect(toast).toContain("Server ausgelastet");
    expect(toast).toContain(
      "Der Server ist ausgelastet: Versuche es gleich noch einmal. Dieser Computer hat kein eigenes Sprachmodell",
    );
    expect(button("Server-Einstellungen öffnen") === null).toBe(false);
  });
});

describe("a page asked for from outside the window", () => {
  test("the tray's line about the server asks for the page Server, and the window is told", async () => {
    const unlisten = await listenForPageRequests();
    expect(useNavigationRequest.getState().requested).toBeNull();
    await act(async () => {
      emitEvent("showSettingsPage", { page: "server", window_was_shown: true });
    });
    await settle();
    expect(useNavigationRequest.getState().requested).toEqual(SERVER_PAGE);

    // Once nobody listens any more, a request changes nothing.
    useNavigationRequest.getState().done();
    unlisten();
    await act(async () => {
      emitEvent("showSettingsPage", { page: "server", window_was_shown: true });
    });
    expect(useNavigationRequest.getState().requested).toBeNull();
  });
});
