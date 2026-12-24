// DanyWhere: signing in to a Sharplight server from the app, on the page
// Server (sidecar qa/2026-12-11_0131_auftrag-stufe-2-anmeldung-aus-der-app-bauen.md,
// interface in its out folder, schnittstelle.md). The server says what one
// signs in with (`get_server_sign_in`: Google, GitHub, whatever it names);
// each gets a button that signs in through the browser, and the account
// signed in is said with a way to sign out. The key pasted from the server's
// console stays as the way without a sign-in, but it is no setting any more:
// it lies in the sign-ins' file, written with its own command, and never
// comes back to the window. A DanyWhere server has none of this.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type {
  ServerKind,
  ServerSignInFailure,
  ServerSignInState,
  ServerState,
} from "@/bindings";
import { ServerSettings } from "./ServerSettings";
import { callsOf, emitEvent, err, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import { ownSelection } from "@/lib/ownSelection";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";
import { OLD_TABS, OLD_TABS_DE } from "@/test/postProcessSetupFixtures";

const FACTORY = "https://api.danywhere.net/v1";
const CONSOLE = "https://account.danywhere.net";
const EMAIL = "anna@example.com";

const WITH_GOOGLE = "Sign in with Google";
const WITH_GITHUB = "Sign in with GitHub";
const OR_KEY =
  "Without signing in: paste an access key from the server's console.";
const KEY_STORED = "Access key stored";
const REMOVE_KEY = "Remove access key";
const SIGN_OUT = "Sign out";
const WAITING = "Waiting for the browser …";
const REOPEN = "Open the page again";
const CANCEL = "Cancel";
const OPEN_CONSOLE = "Open the console";
const BROWSER_SUCCESS =
  "Done. You can close this window and go back to DanyWhere.";
const BROWSER_FAILURE = "That didn't work. Go back to DanyWhere and try again.";

/** What each failure says, in the order of the backend's codes. */
const FAILURES: [ServerSignInFailure, string][] = [
  ["cancelled", "The sign-in was cancelled."],
  ["timed_out", "The sign-in waited 30 minutes and has expired."],
  ["denied", "Access wasn't allowed."],
  [
    "not_unlocked",
    // The sentence a dictation's notice says too.
    "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.",
  ],
  ["expired", "Your sign-in to the server has expired: sign in again."],
  [
    "unreachable",
    "Couldn't reach the server or its sign-in. Check the connection and try again.",
  ],
  ["busy", "The server is busy right now."],
  [
    "misconfigured",
    "The server's sign-in isn't set up correctly: tell whoever runs the server.",
  ],
  ["failed", "The sign-in didn't work. Try again."],
];
const textOf = (failure: ServerSignInFailure) =>
  FAILURES.find(([code]) => code === failure)![1];

const OFFER = [
  { id: "google", name: "Google" },
  { id: "github", name: "GitHub" },
];

const nothing = (): ServerSignInState => ({
  providers: [],
  account: null,
  in_progress: null,
  key_stored: false,
  problem: null,
  console: null,
});

/**
 * The backend as the block meets it: `get_server_sign_in` answers what
 * `first` says, and the commands change it as the real ones would: a start
 * puts the provider in progress, a cancel takes it out, a sign-out forgets
 * the account, a key stored or removed says so. `says` changes the answer
 * from then on, as a finished sign-in does.
 */
const signIn = (first: Partial<ServerSignInState> = {}) => {
  let now: ServerSignInState = { ...nothing(), ...first };
  mockCommand("getServerSignIn", async () => now);
  mockCommand("getServerState", async () => idle);
  mockCommand("getServerModels", async () => []);
  mockCommand("startServerSignIn", async (provider) => {
    now = { ...now, in_progress: provider, problem: null };
    return { status: "ok", data: null };
  });
  mockCommand("cancelServerSignIn", async () => {
    now = { ...now, in_progress: null };
  });
  mockCommand("signOutOfServer", async () => {
    now = { ...now, account: null, problem: null };
    return { status: "ok", data: null };
  });
  mockCommand("setSharplightAccessKey", async (key) => {
    now = { ...now, key_stored: key !== "" };
    return { status: "ok", data: null };
  });
  return {
    says: (next: Partial<ServerSignInState>) => {
      now = { ...now, ...next };
    },
  };
};

const idle: ServerState = {
  status: "connecting",
  server: null,
  version: null,
  live_models: [],
  text_models: [],
  post_process_models: [],
  post_process_forwards: [],
  speech_models: null,
  reason: null,
};

type App = {
  server_kind?: ServerKind;
  sharplight_address?: string;
  sharplight_access_key?: string;
  server_address?: string;
  server_access_key?: string;
};

/** A Sharplight server chosen, at the address it comes with. */
const CHOSEN: App = {
  server_kind: "sharplight",
  sharplight_address: FACTORY,
};

const renderServer = async (app: App = CHOSEN) => {
  const result = await renderPage(<ServerSettings />, {
    settings: settingsWith({ app }),
  });
  await settle();
  return result;
};

const button = (name: string) =>
  screen.getByRole("button", { name }) as HTMLButtonElement;
const maybeButton = (name: string) =>
  screen.queryByRole("button", { name }) as HTMLButtonElement | null;
/** The sign-in buttons, as their names, in the order shown. */
const signInButtons = () =>
  screen
    .queryAllByRole("button")
    .map((element) => element.textContent?.trim() ?? "")
    .filter((name) => name.startsWith("Sign in with"));
const keyField = () => screen.getByLabelText("Access Key") as HTMLInputElement;
/** How often the page asked where the link stands. */
const asked = () => callsOf("getServerState").length;
const keyWrites = () => callsOf("setSharplightAccessKey").map(([key]) => key);
/** Every write of a setting the page could have made. */
const settingWrites = () => [
  ...callsOf("changeSharplightAddressSetting"),
  ...callsOf("changeServerAccessKeySetting"),
  ...callsOf("changeServerAddressSetting"),
];

const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    fireEvent.change(input, { target: { value } });
  });
const leave = async (input: HTMLInputElement) => {
  await act(async () => {
    fireEvent.blur(input);
  });
  await settle();
};
const finished = async (
  provider: string,
  error: ServerSignInFailure | null,
) => {
  await act(async () => {
    emitEvent("serverSignInFinished", { provider, error });
  });
  await settle();
};

describe("signing in to a Sharplight server, on the page Server", () => {
  test("a server that offers no sign-in gets no buttons, and the key field is there as before", async () => {
    signIn();
    await renderServer();
    expect(signInButtons()).toEqual([]);
    expect(visibleText()).not.toContain(OR_KEY);
    expect(keyField().value).toBe("");
    expect(keyField().placeholder).toBe("");
    expect(rawTextIn()).toEqual([]);
  });

  test("without an answer about the sign-in the page shows its fields all the same", async () => {
    // The stand-in answers nothing (null) for a command no test set.
    mockCommand("getServerState", async () => idle);
    await renderServer();
    expect(signInButtons()).toEqual([]);
    expect(keyField().value).toBe("");
  });

  test("each provider the server offers gets its button, in the server's order, one it names itself too", async () => {
    signIn({
      providers: [...OFFER, { id: "company", name: "Company Login" }],
    });
    await renderServer();
    expect(signInButtons()).toEqual([
      WITH_GOOGLE,
      WITH_GITHUB,
      "Sign in with Company Login",
    ]);
    // The key stays as the way without a sign-in.
    expect(visibleText()).toContain(OR_KEY);
    expect(keyField()).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("a button signs in with the provider's id and the browser's texts, and the block waits with Open again and Cancel", async () => {
    signIn({ providers: OFFER });
    await renderServer();
    await press(button(WITH_GITHUB));
    expect(callsOf("startServerSignIn")).toEqual([
      [
        "github",
        { success: BROWSER_SUCCESS, failure: BROWSER_FAILURE, ...OLD_TABS },
      ],
    ]);
    expect(visibleText()).toContain(WAITING);
    expect(signInButtons()).toEqual([]);

    await press(button(REOPEN));
    expect(callsOf("reopenServerSignIn").length).toBe(1);

    await press(button(CANCEL));
    expect(callsOf("cancelServerSignIn").length).toBe(1);
    // Cancelled: the buttons are back.
    expect(signInButtons()).toEqual([WITH_GOOGLE, WITH_GITHUB]);
    expect(visibleText()).not.toContain(WAITING);
  });

  test("a sign-in in progress when the page opens is shown as waiting", async () => {
    signIn({ providers: OFFER, in_progress: "google" });
    await renderServer();
    expect(visibleText()).toContain(WAITING);
    expect(maybeButton(REOPEN)).toBeTruthy();
    expect(signInButtons()).toEqual([]);
  });

  test("when it is finished the block names the account and offers to sign out, and the page asks again where the link stands", async () => {
    const backend = signIn({ providers: OFFER });
    await renderServer();
    await press(button(WITH_GOOGLE));
    const before = asked();
    backend.says({
      in_progress: null,
      account: { provider: "google", email: EMAIL },
    });
    await finished("google", null);
    expect(visibleText()).toContain(`Signed in as ${EMAIL} with Google.`);
    expect(maybeButton(SIGN_OUT)).toBeTruthy();
    expect(signInButtons()).toEqual([]);
    expect(visibleText()).not.toContain(WAITING);
    expect(asked()).toBeGreaterThan(before);
    expect(rawTextIn()).toEqual([]);
  });

  test("an account without an e-mail address is named by its provider, also one the server no longer offers", async () => {
    signIn({ account: { provider: "github", email: null } });
    await renderServer();
    expect(visibleText()).toContain("Signed in with GitHub.");
    expect(rawTextIn()).toEqual([]);
  });

  test("signing out forgets the account, brings the buttons back and makes the page ask again", async () => {
    signIn({
      providers: OFFER,
      account: { provider: "google", email: EMAIL },
    });
    await renderServer();
    const before = asked();
    await press(button(SIGN_OUT));
    expect(callsOf("signOutOfServer").length).toBe(1);
    expect(visibleText()).not.toContain(EMAIL);
    expect(signInButtons()).toEqual([WITH_GOOGLE, WITH_GITHUB]);
    expect(asked()).toBeGreaterThan(before);
  });

  test("every way a sign-in fails is said in its own words, and a new start clears it", async () => {
    for (const [code, text] of FAILURES) {
      const backend = signIn({ providers: OFFER });
      const { unmount } = await renderServer();
      await press(button(WITH_GOOGLE));
      backend.says({ in_progress: null });
      await finished("google", code);
      expect(visibleText()).toContain(text);
      expect(signInButtons()).toEqual([WITH_GOOGLE, WITH_GITHUB]);
      expect(rawTextIn()).toEqual([]);
      // Trying again takes the sentence away.
      await press(button(WITH_GOOGLE));
      expect(visibleText()).not.toContain(text);
      unmount();
    }
  });

  test("a start the backend refuses is said, and no waiting follows", async () => {
    signIn({ providers: OFFER });
    mockCommand("startServerSignIn", async () => err("no browser"));
    await renderServer();
    await press(button(WITH_GOOGLE));
    expect(visibleText()).toContain(textOf("failed"));
    expect(visibleText()).not.toContain(WAITING);
    expect(visibleText()).not.toContain("no browser");
  });

  test("an account the server doesn't let in yet: the sentence, and a button that opens the server's console in the browser", async () => {
    signIn({
      providers: OFFER,
      account: { provider: "google", email: EMAIL },
      problem: "not_unlocked",
      console: CONSOLE,
    });
    await renderServer();
    expect(visibleText()).toContain(`Signed in as ${EMAIL} with Google.`);
    expect(visibleText()).toContain(textOf("not_unlocked"));
    await press(button(OPEN_CONSOLE));
    const opened = ipcCalls().filter(
      (call) => call.cmd === "plugin:opener|open_url",
    );
    expect(opened.length).toBe(1);
    expect(JSON.stringify(opened[0].args)).toContain(CONSOLE);
  });

  test("without the console's address there is no button for it", async () => {
    signIn({
      account: { provider: "google", email: EMAIL },
      problem: "not_unlocked",
    });
    await renderServer();
    expect(visibleText()).toContain(textOf("not_unlocked"));
    expectSame(maybeButton(OPEN_CONSOLE), null);
  });

  test("an expired sign-in is said, with the buttons to sign in again", async () => {
    signIn({ providers: OFFER, problem: "expired" });
    await renderServer();
    expect(visibleText()).toContain(textOf("expired"));
    expect(signInButtons()).toEqual([WITH_GOOGLE, WITH_GITHUB]);
  });

  test("a pasted key goes through its own command, never into the settings, and the field empties and says it is stored", async () => {
    signIn({ providers: OFFER });
    await renderServer();
    const before = asked();
    await type(keyField(), "  sl_7c41d0e9a2b84f16 ");
    await leave(keyField());
    expect(keyWrites()).toEqual(["sl_7c41d0e9a2b84f16"]);
    expect(settingWrites()).toEqual([]);
    expect(keyField().value).toBe("");
    expect(keyField().placeholder).toBe(KEY_STORED);
    expect(visibleText()).not.toContain("sl_7c41d0e9a2b84f16");
    // The link asks again with it at once.
    expect(asked()).toBeGreaterThan(before);
  });

  test('a pasted key is no text for "Add to Context", its eye open or not', async () => {
    signIn();
    await renderServer();
    await type(keyField(), "sl_made_up");
    for (const eye of ["Show Access Key", "Hide Access Key"]) {
      await press(screen.getByRole("button", { name: eye }));
      keyField().focus();
      keyField().select();
      expect(ownSelection()).toEqual({ kind: "secret" });
    }
  });

  test("a stored key: an empty field with a placeholder, leaving it empty stores nothing, and Remove takes the key away", async () => {
    signIn({ key_stored: true });
    await renderServer();
    expect(keyField().value).toBe("");
    expect(keyField().placeholder).toBe(KEY_STORED);
    await type(keyField(), "   ");
    await leave(keyField());
    expect(keyWrites()).toEqual([]);

    await press(button(REMOVE_KEY));
    expect(keyWrites()).toEqual([""]);
    expect(keyField().placeholder).toBe("");
    expectSame(maybeButton(REMOVE_KEY), null);
  });

  test("without a stored key there is nothing to remove", async () => {
    signIn();
    await renderServer();
    expectSame(maybeButton(REMOVE_KEY), null);
  });

  test("a key the settings still hold never shows", async () => {
    signIn();
    await renderServer({ ...CHOSEN, sharplight_access_key: "sl_old_secret" });
    expect(keyField().value).toBe("");
    expect(visibleText()).not.toContain("sl_old_secret");
  });

  test("a DanyWhere server has no sign-in, and its key stays a setting", async () => {
    signIn({ providers: OFFER, key_stored: true });
    await renderServer({
      server_kind: "danywhere",
      server_address: "wss://studio.example:8443",
      server_access_key: "dw-3f9a1c77e2b04d58",
    });
    expect(signInButtons()).toEqual([]);
    expect(visibleText()).not.toContain(OR_KEY);
    expect(keyField().value).toBe("dw-3f9a1c77e2b04d58");
    expect(keyField().placeholder).toBe("");
    expectSame(maybeButton(REMOVE_KEY), null);
  });

  test("in Hebrew the browser's pages are Hebrew and right to left", async () => {
    await switchTestLanguage("he");
    signIn({ providers: OFFER });
    await renderServer();
    const github = screen
      .getAllByRole("button")
      .find((element) => element.textContent?.includes("GitHub"));
    expect(github).toBeDefined();
    await press(github!);
    const [[provider, page]] = callsOf("startServerSignIn");
    expect(provider).toBe("github");
    expect(page.language).toBe("he");
    expect(page.rtl).toBe(true);
    expect(page.replaced).toBe(
      "הדף הזה שייך לניסיון קודם. ממשיכים בכרטיסייה החדשה יותר.",
    );
    expect(page.signed_in).toBe(
      "ההתחברות הזו הושלמה. אפשר לסגור את החלון הזה.",
    );
    expect(page.ended).toBe(
      "ההתחברות הזו הסתיימה. מתחילים אותה מחדש ב-DanyWhere.",
    );
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const backend = signIn({ providers: OFFER, key_stored: true });
    await renderServer();
    expect(signInButtons()).toEqual([]);
    const names = screen
      .queryAllByRole("button")
      .map((element) => element.textContent?.trim() ?? "");
    expect(names).toContain("Mit Google anmelden");
    expect(names).toContain("Mit GitHub anmelden");
    expect(
      (screen.getByLabelText("Zugangsschlüssel") as HTMLInputElement)
        .placeholder,
    ).toBe("Zugangsschlüssel gespeichert");

    await press(button("Mit GitHub anmelden"));
    expect(callsOf("startServerSignIn")).toEqual([
      [
        "github",
        {
          success:
            "Fertig. Du kannst dieses Fenster schließen und zu DanyWhere zurückkehren.",
          failure:
            "Das hat nicht geklappt. Geh zurück zu DanyWhere und versuch es noch einmal.",
          ...OLD_TABS_DE,
        },
      ],
    ]);
    backend.says({
      in_progress: null,
      account: { provider: "github", email: EMAIL },
      problem: "not_unlocked",
      console: CONSOLE,
    });
    await finished("github", "not_unlocked");
    const page = visibleText();
    expect(page).toContain(`Angemeldet als ${EMAIL} über GitHub.`);
    expect(page).toContain(
      "Der Server lässt dieses Konto nicht herein: Melde dich mit dem Konto an, das eingeladen wurde, oder bitte die Person, die dich eingeladen hat, um eine Einladung.",
    );
    expect(maybeButton("Konsole öffnen")).toBeTruthy();
    expect(maybeButton("Abmelden")).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});
