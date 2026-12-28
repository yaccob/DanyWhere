// DanyWhere: the page Server of the application settings, right after
// General (sidecar qa/2026-12-08_1220_auftrag-server-seite-verlauf-und-menue-bauen.md).
// A DanyWhere server is another computer that transcribes instead of this
// one and shows the words while the user dictates. Until 0.9.5 its address
// and access key were a row of the Debug page; the page shows them to
// everyone, with a switch that turns the server off without deleting them,
// where the link stands, what the server offers, and for every speech model
// the settings chose who transcribes with it now. The link comes and goes by
// itself, so the page asks again and again while it shows. Between what the
// server offers and the speech models stands the group "Post-Processing on
// the Server" (a row of the Debug page until 2026-12-08), which the page
// hands what the backend said: the page's question is the only one.
import { afterEach, describe, expect, spyOn, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type {
  DictationPlace,
  HistoryEntry,
  ServerFallback,
  ServerKind,
  ServerModel,
  ServerModelPlace,
  ServerNeeded,
  ServerPostProcessing,
  ServerSignInState,
  ServerState,
  ServerStatus,
  VersionStep,
} from "@/bindings";
import { SettingsPage } from "../../SettingsPage";
import { DebugSettings } from "../debug/DebugSettings";
import { timeOfDay } from "../history/historyDays";
import { ServerSettings } from "./ServerSettings";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { useModelStore } from "@/stores/modelStore";
import { formatDateTime } from "@/utils/dateFormat";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { STORED_SECRET } from "@/lib/storedSecret";
import { ownSelection } from "@/lib/ownSelection";
import { expectSame, expectSameList } from "@/test/same";

const TITLE = "DanyWhere Server";
const ABOUT =
  "A DanyWhere server transcribes instead of this computer and shows the words while you dictate, with the speech models it offers. When it doesn't answer, this computer does it as before, and a notice says so.";
const WHERE_FROM =
  "You need an address and an access key from someone who runs a DanyWhere server.";
const USE = "Use Server";

const ADDRESS = "wss://studio.example:8443";
const KEY = "dw-3f9a1c77e2b04d58";
/** What the window gets in place of a stored key. */
const MARK = `${STORED_SECRET}5c0d9e7a21b4f630`;
/** The settings with a server set. */
const SET = { server_address: ADDRESS, server_access_key: KEY };

// What the server says of itself.
const SERVER = "Studio";
const VERSION = "0.9.5";

// The server names its models by their ids in the catalog; the app lists
// its own under "<repository>/<file>" and has a name for each. The app calls
// the second one by another name than the catalog does ("Whisper Large v3
// Turbo"), the third it doesn't list, the fourth no catalog knows.
const PREVIEW_MODEL = "nemotron-3.5-asr-streaming-0.6b";
const ULTRA = "parakeet-ultra";
const ULTRA_NAME = "Parakeet Ultra";
const TURBO = "whisper-large-v3-turbo";
const TURBO_NAME = "Whisper Turbo";
const CANARY = "canary-1b-v2";
const CANARY_CATALOG_NAME = "Canary 1B v2";
const UNKNOWN = "studio-own-model-2";
/** The id the app knows a model of the catalog under. */
const appId = (catalogId: string) =>
  `handy-computer/${catalogId}-gguf/${catalogId}-Q8_0.gguf`;
/** A file of the user's in the models folder. */
const OWN_FILE = "my-finetune.gguf";

const WORK = "profile_1795300000001";
const PRIVATE = "profile_1795300000002";

const CONNECTING = "Connecting…";
const CONNECTED = `Connected to ${SERVER} (version ${VERSION}).`;
const SHOWS_WORDS = "It shows the words while you dictate.";
const transcribesWith = (models: string) => `It transcribes with: ${models}.`;
const OFFERS_NOTHING = "It offers no speech model.";
const NOT_THROUGH_SERVER =
  "Word lists and “Translate to English” don't go along through the server yet.";
// The sentences a dictation's notice says too (errors.serverNeededReason).
const UNREACHABLE =
  "The server can't be reached: check the connection; on a hotel's or a company's network, sign in to the network in the browser first.";
const UNKNOWN_KEY =
  "The server doesn't accept the access key: check it on the page Server.";
const TOO_MANY_SESSIONS =
  "This access key has too many connections open on the server.";
const OTHER_VERSION = "The server speaks another version than this DanyWhere.";
const INVALID_ADDRESS =
  "This is no address. It looks like ws://server:8443 or wss://server.";
const NOT_A_SERVER =
  "Something answers at this address, but it is no DanyWhere server.";
const OFF = "Off. This computer transcribes.";
const UNENCRYPTED =
  "This connection isn't encrypted: the audio and the access key cross the network in the open. Use wss:// or a VPN.";

const OFFERS = "What It Offers";
const MODELS = "Your Speech Models";

// The group between those two, and its two choices.
const POST_PROCESSING = "Post-Processing on the Server";
const WHO = "Post-processed by";
const FALLBACK = "If the server doesn't post-process";

const state = (
  status: ServerStatus,
  session: Partial<ServerState> = {},
): ServerState => ({
  status,
  server: null,
  version: null,
  live_models: [],
  text_models: [],
  // What the server post-processes with is the page's group
  // "Post-Processing on the Server".
  post_process_models: [],
  post_process_forwards: [],
  speech_models: null,
  reason: null,
  ...session,
});

/** A session with the server, which shows words with `live` and writes
 * text with `text`. */
const connected = (live: string[], text: string[]): ServerState =>
  state("connected", {
    server: SERVER,
    version: VERSION,
    live_models: live,
    text_models: text,
  });

/** A model of the app's list that is the catalog's `catalogId`. */
const listedModel = (catalogId: string, name: string) =>
  modelInfo(appId(catalogId), name, {
    source: {
      HuggingFace: {
        repo_id: `handy-computer/${catalogId}-gguf`,
        revision: "main",
      },
    },
  });

/** A speech model the settings chose, and who transcribes with it now. */
const chosen = (
  model: string,
  place: ServerModelPlace,
  by: { defaults?: boolean; profiles?: string[] } = { defaults: true },
): ServerModel => ({
  model,
  place,
  defaults: by.defaults ?? false,
  profiles: by.profiles ?? [],
});

/**
 * The app as the page meets it: the backend answers `first` when the page
 * asks where the link stands and `models` when it asks who transcribes, and
 * the model store lists the app's models (unless `listed` is false). `says`
 * changes the answers from then on.
 */
const backend = async (
  first: ServerState,
  {
    listed = true,
    models = [],
  }: { listed?: boolean; models?: ServerModel[] } = {},
) => {
  let now = first;
  let chosenNow = models;
  mockCommand("getServerState", async () => now);
  mockCommand("getServerModels", async () => chosenNow);
  mockCommand("getAvailableModels", () =>
    ok(
      listed
        ? [
            listedModel(ULTRA, ULTRA_NAME),
            listedModel(TURBO, TURBO_NAME),
            modelInfo(OWN_FILE, "My Finetune", { is_custom: true }),
          ]
        : [],
    ),
  );
  await useModelStore.getState().initialize();
  await settle();
  return {
    says: (next: ServerState, nextModels: ServerModel[] = chosenNow) => {
      now = next;
      chosenNow = nextModels;
    },
  };
};

type App = {
  server_address?: string;
  server_access_key?: string;
  server_enabled?: boolean;
  server_kind?: ServerKind;
  sharplight_address?: string;
  sharplight_access_key?: string;
  server_post_processing?: ServerPostProcessing;
  server_post_processing_fallback?: ServerFallback;
};

/** The page, with the application's settings `app`. Unless a test says how
 * often the page asks again, it doesn't within the test. */
const renderServer = (
  app: App = {},
  { recheckMs, spec = {} }: { recheckMs?: number; spec?: SettingsSpec } = {},
) =>
  renderPage(<ServerSettings recheckMs={recheckMs} />, {
    settings: settingsWith({ ...spec, app }),
  });

const field = (label: string) =>
  screen.getByLabelText(label) as HTMLInputElement;
const addressField = () => field("Address");
const keyField = () => field("Access Key");
const theSwitch = (name = USE) =>
  screen.getByRole("checkbox", { name }) as HTMLInputElement;

/** The line that says where the link stands; null while the page says
 * nothing of a link. */
const stateLine = () =>
  document.querySelector<HTMLElement>("[data-server-state]");
const stateText = () => stateLine()?.textContent ?? null;
/** What the line's dot says: "connected", "connecting", "down" or "off". */
const stateKind = () => stateLine()?.dataset.serverState ?? null;

/** The rows under a group's title, as their texts; null without the group. */
const rowsOf = (title: string): string[] | null => {
  const heading = screen.queryByRole("heading", { name: title });
  if (!heading) return null;
  const group = heading.closest<HTMLElement>("[data-server-group]");
  if (!group) return null;
  return [...group.querySelectorAll("li")].map(
    (row) => row.textContent?.trim() ?? "",
  );
};

/** How often the page asked the backend where the link stands. */
const asked = () => callsOf("getServerState").length;
const askedModels = () => callsOf("getServerModels").length;

/** The writes of the settings, as the values sent. */
const addressWrites = () =>
  callsOf("changeServerAddressSetting").map(([address]) => address);
const keyWrites = () =>
  callsOf("changeServerAccessKeySetting").map(([key]) => key);
const switchWrites = () =>
  callsOf("changeServerEnabledSetting").map(([enabled]) => enabled);

/** Types `value` into `input`, in place of what it held. */
const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    fireEvent.change(input, { target: { value } });
  });

/** Leaves `input`, as a click elsewhere or the Tab key does. */
const leave = async (input: HTMLInputElement) => {
  await act(async () => {
    fireEvent.blur(input);
  });
  await settle();
};

/** Presses Enter in `input`, which has the focus as it would while a
 * person types. */
const pressEnterIn = async (input: HTMLInputElement) => {
  await act(async () => {
    input.focus();
  });
  await act(async () => {
    fireEvent.keyDown(input, { key: "Enter" });
  });
  await settle();
};

/** A time between two questions that nothing else in the window waits for,
 * so `heldRechecks` knows the page's timer by it. */
const HELD_MS = 86_399_000;

let letGo: (() => void) | undefined;
afterEach(() => {
  letGo?.();
  letGo = undefined;
});

/**
 * Holds the timer of a page rendered with `recheckMs: HELD_MS`: it runs out
 * when the test says so and never by the clock, so no test depends on how
 * fast the computer is just now.
 */
const heldRechecks = () => {
  const waiting = new Map<unknown, () => void>();
  const realSet = globalThis.setTimeout;
  const realClear = globalThis.clearTimeout;
  const set = spyOn(globalThis, "setTimeout").mockImplementation(((
    run: () => void,
    ms?: number,
    ...rest: unknown[]
  ) => {
    const timer = (realSet as (...args: unknown[]) => unknown)(
      run,
      ms,
      ...rest,
    );
    if (ms === HELD_MS) waiting.set(timer, run);
    return timer;
  }) as unknown as typeof setTimeout);
  const clear = spyOn(globalThis, "clearTimeout").mockImplementation(((
    timer?: Parameters<typeof clearTimeout>[0],
  ) => {
    waiting.delete(timer);
    realClear(timer);
  }) as typeof clearTimeout);
  letGo = () => {
    for (const timer of waiting.keys()) {
      realClear(timer as Parameters<typeof clearTimeout>[0]);
    }
    set.mockRestore();
    clear.mockRestore();
  };
  /** The time is over: the page renders and starts to ask, and no answer
   * has come yet. */
  const runOut = () => {
    // One timer at a time: the page never asks twice over.
    expect(waiting.size).toBe(1);
    const [[timer, run]] = waiting;
    waiting.delete(timer);
    realClear(timer as Parameters<typeof clearTimeout>[0]);
    act(run);
  };
  return {
    /** How many timers of the page are running. */
    running: () => waiting.size,
    runOut,
    /** The time is over, and the page has its answers. */
    next: async () => {
      runOut();
      await settle();
    },
  };
};

describe("the page Server", () => {
  test("as it comes: the switch is on, both fields are empty, and the page says what a server is and where one comes from", async () => {
    await backend(state("off"));
    await renderServer();
    const page = visibleText();
    expect(page).toContain(TITLE);
    // Said on the page itself, not behind an info button.
    expect(page).toContain(ABOUT);
    expect(page).toContain(WHERE_FROM);
    expect(theSwitch().checked).toBe(true);
    expect(addressField().value).toBe("");
    expect(keyField().value).toBe("");
    expect(addressField().placeholder).toBe("ws://server:8443");
    // No server is set: nothing of a link, an offer or the models.
    expectSame(stateLine(), null);
    expect(rowsOf(OFFERS)).toBeNull();
    expect(rowsOf(MODELS)).toBeNull();
    expect(page).not.toContain(UNENCRYPTED);
    // It asked all the same: the backend says whether a server is set.
    expect(asked()).toBeGreaterThan(0);
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    expect(switchWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the stored address and access key are in the fields, the key unreadable until its eye is clicked", async () => {
    await backend(state("connecting"));
    await renderServer(SET);
    expect(addressField().value).toBe(ADDRESS);
    expect(addressField().type).toBe("text");
    expect(keyField().value).toBe(KEY);
    expect(keyField().type).toBe("password");
    expect(visibleText()).not.toContain(KEY);

    await press(screen.getByRole("button", { name: "Show Access Key" }));
    expect(keyField().type).toBe("text");
    expect(keyField().value).toBe(KEY);
    // Showing it stores nothing.
    expect(keyWrites()).toEqual([]);
    // Shown and selected, it is still no text for "Add to Context"; the
    // address is.
    keyField().focus();
    keyField().select();
    expect(ownSelection()).toEqual({ kind: "secret" });
    addressField().focus();
    addressField().select();
    expect(ownSelection()).toEqual({ kind: "selected", text: ADDRESS });
    // One that carries a password or a key is none either.
    for (const address of [
      "wss://anna:made-up@server.example",
      "anna:made-up@server.example:8765",
      "https://server.example/v1?key=made-up",
    ]) {
      fireEvent.change(addressField(), { target: { value: address } });
      addressField().select();
      expect(ownSelection()).toEqual({ kind: "secret" });
    }
    fireEvent.change(addressField(), { target: { value: ADDRESS } });

    await press(screen.getByRole("button", { name: "Hide Access Key" }));
    expect(keyField().type).toBe("password");
    expectSame(screen.queryByRole("button", { name: "Hide Access Key" }), null);
    expect(rawTextIn()).toEqual([]);
  });

  // The settings the window gets hold a mark in place of the stored key
  // (`danywhere_core::settings::secrets`); the eye asks for the key itself.
  test("a stored key the window knows only as a mark: the eye asks for it, and hiding it forgets it", async () => {
    await backend(state("connecting"));
    mockCommand("getServerAccessKey", async () => KEY);
    await renderServer({ server_address: ADDRESS, server_access_key: MARK });
    expect(keyField().value).toBe(MARK);
    expect(keyField().type).toBe("password");
    expect(callsOf("getServerAccessKey")).toEqual([]);

    await press(screen.getByRole("button", { name: "Show Access Key" }));
    expect(callsOf("getServerAccessKey").length).toBe(1);
    expect(keyField().type).toBe("text");
    expect(keyField().value).toBe(KEY);

    // Left as shown: the same key, nothing stored.
    await leave(keyField());
    expect(keyWrites()).toEqual([]);

    await press(screen.getByRole("button", { name: "Hide Access Key" }));
    expect(keyField().type).toBe("password");
    expect(keyField().value).toBe(MARK);
    expect(document.body.innerHTML).not.toContain(KEY);

    // Shown again: asked again, as nothing kept it.
    await press(screen.getByRole("button", { name: "Show Access Key" }));
    expect(callsOf("getServerAccessKey").length).toBe(2);
    expect(keyField().value).toBe(KEY);
    expect(keyWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a stored key's mark left in its field never overwrites the key", async () => {
    await backend(state("connecting"));
    await renderServer({ server_address: ADDRESS, server_access_key: MARK });

    await leave(keyField());
    await pressEnterIn(keyField());
    await type(addressField(), "wss://other.example:8443");
    await leave(addressField());
    expect(keyWrites()).toEqual([]);

    // A key typed after the dots is that key alone.
    await type(keyField(), `${MARK}dw-new-key`);
    await leave(keyField());
    expect(keyWrites()).toEqual(["dw-new-key"]);
  });

  test("a key shown and then replaced stores the new key", async () => {
    await backend(state("connecting"));
    mockCommand("getServerAccessKey", async () => KEY);
    await renderServer({ server_address: ADDRESS, server_access_key: MARK });
    await press(screen.getByRole("button", { name: "Show Access Key" }));
    await type(keyField(), "dw-replaced");
    await leave(keyField());
    expect(keyWrites()).toEqual(["dw-replaced"]);

    await type(keyField(), "");
    await leave(keyField());
    expect(keyWrites()).toEqual(["dw-replaced", ""]);
  });

  test("leaving the address field stores a new address without the spaces around it, and nothing when it is the same", async () => {
    await backend(state("off"));
    await renderServer();

    await type(addressField(), `  ${ADDRESS} `);
    // Typing alone stores nothing.
    expect(addressWrites()).toEqual([]);
    await leave(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);
    expect(addressField().value).toBe(ADDRESS);
    expect(keyWrites()).toEqual([]);
    // The application's setting: no profile gets a value of its own.
    expect(callsOf("setProfileValue")).toEqual([]);

    await leave(addressField());
    await type(addressField(), ` ${ADDRESS}  `);
    await leave(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);
    expect(addressField().value).toBe(ADDRESS);

    // Emptied: no server.
    await type(addressField(), "  ");
    await leave(addressField());
    expect(addressWrites()).toEqual([ADDRESS, ""]);
    expect(addressField().value).toBe("");
  });

  test("leaving the key field stores a new access key the same way", async () => {
    await backend(state("connecting"));
    await renderServer({ server_address: ADDRESS });

    await type(keyField(), ` ${KEY}  `);
    expect(keyWrites()).toEqual([]);
    await leave(keyField());
    expect(keyWrites()).toEqual([KEY]);
    expect(keyField().value).toBe(KEY);
    expect(keyField().type).toBe("password");
    expect(addressWrites()).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([]);

    await leave(keyField());
    await type(keyField(), `  ${KEY} `);
    await leave(keyField());
    expect(keyWrites()).toEqual([KEY]);

    await type(keyField(), "");
    await leave(keyField());
    expect(keyWrites()).toEqual([KEY, ""]);
  });

  test("Enter stores what a field holds", async () => {
    await backend(state("off"));
    await renderServer();

    await type(addressField(), ADDRESS);
    await pressEnterIn(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);

    await type(keyField(), KEY);
    await pressEnterIn(keyField());
    expect(keyWrites()).toEqual([KEY]);

    // Nothing new in the field: Enter stores nothing.
    await pressEnterIn(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);
  });

  test("an address the backend refuses goes back to what it was, and a notice says why", async () => {
    await backend(state("off"));
    mockCommand("changeServerAddressSetting", async () => {
      // A turn of the event loop later, as every answer of the backend.
      await new Promise((resolve) => setTimeout(resolve, 0));
      return err("the settings file can't be written");
    });
    await renderServer();

    await type(addressField(), ADDRESS);
    await leave(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);
    expect(addressField().value).toBe("");
    expect(raisedNotices().join("\n")).toContain(
      "the settings file can't be written",
    );
  });

  test("the switch turns the server off and on again, and neither the address nor the access key is touched", async () => {
    const app = await backend(connected([PREVIEW_MODEL], [ULTRA]));
    mockCommand("changeServerEnabledSetting", async (enabled) => {
      app.says(enabled ? connected([PREVIEW_MODEL], [ULTRA]) : state("off"));
      return ok(null);
    });
    await renderServer(SET);
    expect(theSwitch().checked).toBe(true);
    expect(stateText()).toBe(CONNECTED);

    await press(theSwitch());
    expect(switchWrites()).toEqual([false]);
    expect(theSwitch().checked).toBe(false);
    // What was typed stays, on the page and in the settings.
    expect(addressField().value).toBe(ADDRESS);
    expect(keyField().value).toBe(KEY);
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([]);
    // The page asked at once what holds now, and says it.
    expect(stateText()).toBe(OFF);
    expect(stateKind()).toBe("off");
    expect(rowsOf(OFFERS)).toBeNull();
    expect(rowsOf(MODELS)).toBeNull();

    await press(theSwitch());
    expect(switchWrites()).toEqual([false, true]);
    expect(theSwitch().checked).toBe(true);
    expect(stateText()).toBe(CONNECTED);
    expect(rawTextIn()).toEqual([]);
  });

  test("switched off with a server stored: it says so, and that this computer transcribes", async () => {
    await backend(state("off"));
    await renderServer({ ...SET, server_enabled: false });
    expect(theSwitch().checked).toBe(false);
    expect(addressField().value).toBe(ADDRESS);
    expect(keyField().value).toBe(KEY);
    expect(stateText()).toBe(OFF);
    expect(stateKind()).toBe("off");
    expect(rawTextIn()).toEqual([]);
  });

  test("switched off without an address there is nothing to say of a link", async () => {
    await backend(state("off"));
    await renderServer({ server_enabled: false });
    expect(theSwitch().checked).toBe(false);
    expectSame(stateLine(), null);
  });

  test("with a server set, it says where the link stands", async () => {
    const cases: [ServerStatus, string, string][] = [
      ["connecting", CONNECTING, "connecting"],
      ["unreachable", UNREACHABLE, "down"],
      ["unknown_key", UNKNOWN_KEY, "down"],
      ["too_many_sessions", TOO_MANY_SESSIONS, "down"],
      ["other_version", OTHER_VERSION, "down"],
      ["invalid_address", INVALID_ADDRESS, "down"],
      ["not_a_server", NOT_A_SERVER, "down"],
    ];
    for (const [status, line, kind] of cases) {
      await backend(state(status));
      const { unmount } = await renderServer(SET);
      expect(stateText()).toBe(line);
      expect(stateKind()).toBe(kind);
      // Without a session the server offers nothing to list.
      expect(rowsOf(OFFERS)).toBeNull();
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("connected, it names the server, and lists what the server offers", async () => {
    const cases: [string[], string[], string[]][] = [
      [[PREVIEW_MODEL], [], [SHOWS_WORDS]],
      [[], [ULTRA], [transcribesWith(ULTRA_NAME), NOT_THROUGH_SERVER]],
      [
        [PREVIEW_MODEL],
        [ULTRA, TURBO],
        [
          SHOWS_WORDS,
          transcribesWith(`${ULTRA_NAME} and ${TURBO_NAME}`),
          NOT_THROUGH_SERVER,
        ],
      ],
      [[], [], [OFFERS_NOTHING]],
    ];
    for (const [live, text, rows] of cases) {
      await backend(connected(live, text));
      const { unmount } = await renderServer(SET);
      expect(stateText()).toBe(CONNECTED);
      expect(stateKind()).toBe("connected");
      expect(rowsOf(OFFERS)).toEqual(rows);
      // No id of the catalog shows, nor one of the app's.
      expect(visibleText()).not.toContain(ULTRA);
      expect(visibleText()).not.toContain(PREVIEW_MODEL);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a model the app doesn't list is called as the catalog calls it, one no catalog knows by the server's id", async () => {
    await backend(connected([], [TURBO, CANARY, UNKNOWN]));
    await renderServer(SET);
    expect(rowsOf(OFFERS)).toEqual([
      transcribesWith(`${TURBO_NAME}, ${CANARY_CATALOG_NAME}, and ${UNKNOWN}`),
      NOT_THROUGH_SERVER,
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("while the app lists no model, the catalog's names stand in", async () => {
    await backend(connected([], [ULTRA]), { listed: false });
    await renderServer(SET);
    expect(rowsOf(OFFERS)).toEqual([
      transcribesWith("Parakeet Ultra"),
      NOT_THROUGH_SERVER,
    ]);
  });

  test("an address that sends audio and key in the open to another computer gets a warning, and stops nothing", async () => {
    const open = [
      "ws://studio.example:8443",
      "studio.example:8443",
      "ws://192.168.1.20:9000",
    ];
    for (const address of open) {
      await backend(connected([PREVIEW_MODEL], [ULTRA]));
      const { unmount } = await renderServer({
        server_address: address,
        server_access_key: KEY,
      });
      expect(visibleText()).toContain(UNENCRYPTED);
      // A hint: the link is there all the same.
      expect(stateText()).toBe(CONNECTED);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
    const fine = [
      ADDRESS,
      "ws://127.0.0.1:18443",
      "ws://localhost:8443",
      "ws://[::1]:8443",
    ];
    for (const address of fine) {
      await backend(connected([PREVIEW_MODEL], [ULTRA]));
      const { unmount } = await renderServer({
        server_address: address,
        server_access_key: KEY,
      });
      expect(visibleText()).not.toContain(UNENCRYPTED);
      unmount();
    }
  });

  test("the warning follows the stored address, and goes while the server is switched off", async () => {
    await backend(state("connecting"));
    const { unmount } = await renderServer({ server_access_key: KEY });
    expect(visibleText()).not.toContain(UNENCRYPTED);
    await type(addressField(), "ws://studio.example:8443");
    // Typed, not stored yet: nothing is sent anywhere.
    expect(visibleText()).not.toContain(UNENCRYPTED);
    await leave(addressField());
    expect(visibleText()).toContain(UNENCRYPTED);
    unmount();

    await backend(state("off"));
    await renderServer({
      server_address: "ws://studio.example:8443",
      server_access_key: KEY,
      server_enabled: false,
    });
    expect(visibleText()).not.toContain(UNENCRYPTED);
  });

  test("it says for every speech model the settings chose who transcribes with it now, and why", async () => {
    const spec: SettingsSpec = {
      profiles: [
        { id: WORK, name: "Work" },
        { id: PRIVATE, name: "Private" },
      ],
    };
    await backend(connected([PREVIEW_MODEL], [ULTRA]), {
      models: [
        chosen(appId(ULTRA), "server", { defaults: true, profiles: [WORK] }),
        chosen(appId(TURBO), "not_offered", { profiles: [PRIVATE] }),
        chosen(OWN_FILE, "not_asked", { profiles: [WORK, PRIVATE] }),
      ],
    });
    await renderServer(SET, { spec });
    expect(rowsOf(MODELS)).toEqual([
      `${ULTRA_NAME} (Defaults and profile “Work”): the server transcribes.`,
      `${TURBO_NAME} (profile “Private”): this computer transcribes, because the server doesn't offer this model.`,
      `My Finetune (profile “Work” and profile “Private”): this computer transcribes, because it is a model file of your own, which no server knows.`,
    ]);
    // Names, never ids: neither a profile's nor a model's.
    expect(visibleText()).not.toContain(WORK);
    expect(visibleText()).not.toContain(appId(ULTRA));
    expect(rawTextIn()).toEqual([]);
  });

  test("without a session every model is this computer's, and the page says that the server is why", async () => {
    await backend(state("unreachable"), {
      models: [chosen(appId(ULTRA), "no_session")],
    });
    await renderServer(SET);
    expect(stateText()).toBe(UNREACHABLE);
    expect(rowsOf(MODELS)).toEqual([
      `${ULTRA_NAME} (Defaults): this computer transcribes, because there is no connection to the server.`,
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a chosen model the app no longer lists is named by its id rather than left out", async () => {
    await backend(connected([], [ULTRA]), {
      models: [chosen("gone-model.gguf", "not_asked")],
    });
    await renderServer(SET);
    expect(rowsOf(MODELS)).toEqual([
      "gone-model.gguf (Defaults): this computer transcribes, because it is a model file of your own, which no server knows.",
    ]);
  });

  test("after a save the page asks at once what holds now", async () => {
    const app = await backend(state("off"));
    // The backend takes the address, and its link starts to dial.
    mockCommand("changeServerAddressSetting", async () => {
      app.says(state("connecting"), [chosen(appId(ULTRA), "no_session")]);
      return ok(null);
    });
    mockCommand("changeServerAccessKeySetting", async () => {
      app.says(connected([PREVIEW_MODEL], [ULTRA]), [
        chosen(appId(ULTRA), "server"),
      ]);
      return ok(null);
    });
    await renderServer();
    expectSame(stateLine(), null);
    const before = asked();
    const beforeModels = askedModels();

    await type(addressField(), ADDRESS);
    await leave(addressField());
    expect(asked()).toBeGreaterThan(before);
    expect(askedModels()).toBeGreaterThan(beforeModels);
    expect(stateText()).toBe(CONNECTING);
    expect(rowsOf(MODELS)).toEqual([
      `${ULTRA_NAME} (Defaults): this computer transcribes, because there is no connection to the server.`,
    ]);

    await type(keyField(), KEY);
    await leave(keyField());
    expect(stateText()).toBe(CONNECTED);
    expect(rowsOf(OFFERS)).toEqual([
      SHOWS_WORDS,
      transcribesWith(ULTRA_NAME),
      NOT_THROUGH_SERVER,
    ]);
    expect(rowsOf(MODELS)).toEqual([
      `${ULTRA_NAME} (Defaults): the server transcribes.`,
    ]);
  });

  test("the link comes and goes by itself: the page asks again and again while it shows", async () => {
    const app = await backend(state("connecting"), {
      models: [chosen(appId(ULTRA), "no_session")],
    });
    const rechecks = heldRechecks();
    const { unmount } = await renderServer(SET, { recheckMs: HELD_MS });
    expect(stateText()).toBe(CONNECTING);
    const first = asked();
    for (let time = 1; time <= 3; time += 1) {
      await rechecks.next();
      expect(asked()).toBe(first + time);
    }

    app.says(connected([PREVIEW_MODEL], []), [chosen(appId(ULTRA), "server")]);
    await rechecks.next();
    expect(stateText()).toBe(CONNECTED);
    expect(rowsOf(MODELS)).toEqual([
      `${ULTRA_NAME} (Defaults): the server transcribes.`,
    ]);

    app.says(state("unreachable"), [chosen(appId(ULTRA), "no_session")]);
    await rechecks.next();
    expect(stateText()).toBe(UNREACHABLE);
    expect(rowsOf(OFFERS)).toBeNull();

    // Gone from the screen: no timer runs, and nothing is asked.
    const last = asked();
    const lastModels = askedModels();
    unmount();
    await settle();
    expect(rechecks.running()).toBe(0);
    expect(asked()).toBe(last);
    expect(askedModels()).toBe(lastModels);
  });

  test("closed at the very moment it is about to ask again, the page asks no more", async () => {
    await backend(state("connecting"));
    const rechecks = heldRechecks();
    const { unmount } = await renderServer(SET, { recheckMs: HELD_MS });
    const last = asked();
    const lastModels = askedModels();

    rechecks.runOut();
    unmount();
    await settle();
    expect(asked()).toBe(last);
    expect(askedModels()).toBe(lastModels);
    expect(rechecks.running()).toBe(0);
  });

  test("closed while an answer is under way, the page sets no timer when it comes", async () => {
    await backend(state("connecting"));
    const rechecks = heldRechecks();
    const { unmount } = await renderServer(SET, { recheckMs: HELD_MS });
    const last = asked();
    let answer: (now: ServerState) => void = () => {};
    mockCommand(
      "getServerState",
      () => new Promise<ServerState>((resolve) => (answer = resolve)),
    );
    await rechecks.next();
    expect(asked()).toBe(last + 1);
    expect(rechecks.running()).toBe(0);

    unmount();
    answer(state("connecting"));
    await settle();
    expect(rechecks.running()).toBe(0);
    expect(asked()).toBe(last + 1);
  });

  test("without an answer the page shows its fields and nothing of a link", async () => {
    mockCommand("getServerState", async () => {
      throw new Error("no such command");
    });
    mockCommand("getServerModels", async () => {
      throw new Error("no such command");
    });
    await renderServer(SET);
    expectSame(stateLine(), null);
    expect(rowsOf(OFFERS)).toBeNull();
    expect(rowsOf(MODELS)).toBeNull();
    expect(addressField().value).toBe(ADDRESS);
    expect(keyField().value).toBe(KEY);
    expect(theSwitch().checked).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const spec: SettingsSpec = { profiles: [{ id: WORK, name: "Arbeit" }] };
    await backend(connected([PREVIEW_MODEL], [ULTRA, TURBO]), {
      models: [
        chosen(appId(ULTRA), "server"),
        chosen(appId(TURBO), "not_offered", { profiles: [WORK] }),
      ],
    });
    const { unmount } = await renderServer(
      { server_address: "ws://studio.example:8443", server_access_key: KEY },
      { spec },
    );
    const page = visibleText();
    expect(page).toContain("DanyWhere Server");
    expect(page).toContain(
      "Ein DanyWhere Server transkribiert statt dieses Computers und zeigt die Worte, während du diktierst, mit den Sprachmodellen, die er anbietet. Antwortet er nicht, macht es dieser Computer wie bisher, und ein Hinweis sagt es.",
    );
    expect(page).toContain(
      "Du brauchst Adresse und Zugangsschlüssel von jemandem, der einen DanyWhere Server betreibt.",
    );
    expect(theSwitch("Server verwenden").checked).toBe(true);
    expect(field("Adresse").value).toBe("ws://studio.example:8443");
    expect(field("Zugangsschlüssel").value).toBe(KEY);
    expect(
      screen.getByRole("button", { name: "Zugangsschlüssel anzeigen" }),
    ).toBeTruthy();
    expect(stateText()).toBe(`Verbunden mit ${SERVER} (Version ${VERSION}).`);
    expect(page).toContain(
      "Diese Verbindung ist nicht verschlüsselt: Ton und Zugangsschlüssel gehen offen über das Netz. Nimm wss:// oder ein VPN.",
    );
    expect(rowsOf("Was er anbietet")).toEqual([
      "Er zeigt die Worte, während du diktierst.",
      `Er transkribiert mit: ${ULTRA_NAME} und ${TURBO_NAME}.`,
      "Wortlisten und „Ins Englische übersetzen“ gehen über den Server noch nicht mit.",
    ]);
    expect(rowsOf("Deine Sprachmodelle")).toEqual([
      `${ULTRA_NAME} (Grundeinstellungen): Der Server transkribiert.`,
      `${TURBO_NAME} (Profil „Arbeit“): Dieser Computer transkribiert, weil der Server dieses Modell nicht anbietet.`,
    ]);
    expect(rawTextIn()).toEqual([]);
    unmount();

    await backend(state("off"));
    await renderServer({ ...SET, server_enabled: false });
    expect(stateText()).toBe("Aus. Dieser Computer transkribiert.");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the page Server in the settings window", () => {
  test("is the application settings' page Server, with its path above it", async () => {
    await backend(state("off"));
    await renderPage(
      <SettingsPage
        location={{ kind: "application", page: "server" }}
        onNavigate={() => {}}
      />,
    );
    const page = visibleText();
    expect(page).toContain("App Settings");
    expect(page).toContain(TITLE);
    expect(page).toContain(WHERE_FROM);
    expect(theSwitch().checked).toBe(true);
    expect(addressField().value).toBe("");
    expect(rawTextIn()).toEqual([]);
  });

  test("the Debug page has no row for the server any more, nor one for its post-processing", async () => {
    await backend(state("off"));
    // What the page's other rows ask the backend for.
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
    }));
    await renderPage(
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />,
    );
    const page = visibleText();
    expect(page).toContain("Hardware Acceleration");
    expect(page).toContain("Keep Mic Open Between Transcriptions");
    expect(page).not.toContain(TITLE);
    expectSame(screen.queryByLabelText("Address"), null);
    expectSame(screen.queryByLabelText("Access Key"), null);
    // The post-processing on the server went to the page Server too.
    expect(page).not.toContain(POST_PROCESSING);
    expect(screen.queryAllByRole("group", { name: WHO }).length).toBe(0);
    expect(screen.queryAllByRole("group", { name: FALLBACK }).length).toBe(0);
    // So nothing there asks where the link stands, nor who transcribes.
    expect(asked()).toBe(0);
    expect(askedModels()).toBe(0);
  });
});

// DanyWhere: the group "Post-Processing on the Server" (the settings
// `server_post_processing` and `server_post_processing_fallback`), a row of
// the Debug page until 2026-12-08. The user's decisions: a group of its own
// after "What It Offers" and before "Your Speech Models" ("72: a"); without
// a server in use it stays, its two choices locked, what is stored readable
// ("73: a"); and its sentence "No server is set." stands only while no
// address is stored, where the page says nothing else of a server ("100:
// a"). What the group itself says and sends:
// ../ServerPostProcessing.test.tsx.
describe("Post-Processing on the Server, on the page Server", () => {
  const NO_SERVER = "No server is set.";
  const HERE = "The configured provider, from this computer";
  const FORWARD = "The configured provider, through the server";
  const KEEP_TEXT = "Insert the text as dictated";
  const PROFILE_PROVIDER = "Use the configured provider, with a warning";
  // The server names its post-processing models by ids; the app has a name
  // for those it could run itself.
  const GEMMA = "gemma-4-12b";
  const GEMMA_NAME = "Gemma 4 12B";
  const GEMMA_ON_SERVER = `${GEMMA_NAME} on the server`;
  const offersModels = (models: string) =>
    `The server post-processes with: ${models}.`;
  const OFFERS_NO_POST_PROCESSING = "The server offers no post-processing.";
  const NO_SESSION = "No connection to the server right now.";
  const MODEL_NOTE =
    "The dictation goes to the server; no other provider gets it.";

  /** A session with a server that also post-processes with `models`. */
  const postProcessing = (models: string[]): ServerState => ({
    ...connected([PREVIEW_MODEL], [ULTRA]),
    post_process_models: models,
  });

  /** The page's groups from top to bottom, by their titles. */
  const groups = () =>
    screen
      .getAllByRole("heading", { level: 2 })
      .map((heading) => heading.textContent?.trim());

  /** One of the group's two choices, by its label. */
  const choice = (label: string) => screen.getByRole("group", { name: label });
  /** A choice's field, which shows what is chosen. */
  const picked = (label: string) =>
    within(choice(label)).getByRole("combobox") as HTMLButtonElement;
  /** The entries of a choice's open list; none while it is closed. */
  const entries = (label: string) =>
    within(choice(label)).queryAllByRole("option");
  /** Opens the choice `label` and takes the entry `name`. */
  const choose = async (label: string, name: string) => {
    await press(picked(label));
    const found = entries(label).find(
      (button) => button.textContent?.trim() === name,
    );
    if (!found) throw new Error(`“${label}” has no entry “${name}”`);
    await press(found);
  };
  /** What the group says right above its two choices; null while it says
   * nothing. */
  const groupLine = () =>
    choice(WHO).parentElement?.previousElementSibling?.textContent ?? null;

  const whoWrites = () =>
    callsOf("changeServerPostProcessingSetting").map(([value]) => value);
  const fallbackWrites = () =>
    callsOf("changeServerPostProcessingFallbackSetting").map(
      ([value]) => value,
    );

  /** History is empty: the page has no group "Last Dictation". */
  const noDictation = () =>
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );

  test("is a group of its own, after what the server offers and before the speech models", async () => {
    noDictation();
    await backend(postProcessing([GEMMA]), {
      models: [chosen(appId(ULTRA), "server")],
    });
    await renderServer(SET);
    expect(groups()).toEqual([
      TITLE,
      OFFERS,
      "Dictate With",
      POST_PROCESSING,
      MODELS,
    ]);
    // The page hands it what the backend said of the server.
    expect(groupLine()).toBe(offersModels(GEMMA_NAME));
    expect(picked(WHO).textContent).toContain(HERE);
    expect(picked(WHO).disabled).toBe(false);
    await press(picked(WHO));
    expect(entries(WHO).map((button) => button.textContent?.trim())).toEqual([
      HERE,
      GEMMA_ON_SERVER,
    ]);
    // No id shows, only the model's name.
    expect(visibleText()).not.toContain(GEMMA);
    expect(rawTextIn()).toEqual([]);
  });

  test("stands there whether a session is open or not, and whether a server is set or not", async () => {
    noDictation();
    // No session: nothing of an offer above it.
    await backend(state("unreachable"), {
      models: [chosen(appId(ULTRA), "no_session")],
    });
    const unreachable = await renderServer(SET);
    expect(groups()).toEqual([TITLE, POST_PROCESSING, MODELS]);
    expect(groupLine()).toBe(NO_SESSION);
    unreachable.unmount();

    // Switched off: no offer and no models, and the group still. The page
    // says "off" above it, the group nothing.
    await backend(state("off"));
    const off = await renderServer({ ...SET, server_enabled: false });
    expect(groups()).toEqual([TITLE, POST_PROCESSING]);
    expect(stateText()).toBe(OFF);
    expect(groupLine()).toBeNull();
    off.unmount();

    // No server set at all: the page says nothing of a link, the group
    // that none is set.
    await backend(state("off"));
    await renderServer();
    expect(groups()).toEqual([TITLE, POST_PROCESSING]);
    expect(stateText()).toBeNull();
    expect(groupLine()).toBe(NO_SERVER);
    expect(rawTextIn()).toEqual([]);
  });

  test("the page asks where the link stands once for itself and the group", async () => {
    noDictation();
    await backend(postProcessing([GEMMA]));
    await renderServer({
      ...SET,
      server_post_processing: { kind: "model", id: GEMMA },
    });
    expect(groupLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    // One question, and the page's: the group has none of its own.
    expect(asked()).toBe(1);
    expect(askedModels()).toBe(1);
  });

  test("the group follows the page's question as the link comes and goes, and asks none of its own", async () => {
    noDictation();
    const app = await backend(state("connecting"));
    const rechecks = heldRechecks();
    const { unmount } = await renderServer(
      { ...SET, server_post_processing: { kind: "model", id: GEMMA } },
      { recheckMs: HELD_MS },
    );
    expect(groupLine()).toBe(`${NO_SESSION} ${MODEL_NOTE}`);
    expect(picked(WHO).textContent).toContain(
      `${GEMMA_ON_SERVER} (not offered right now)`,
    );

    app.says(postProcessing([GEMMA]));
    await rechecks.next();
    expect(groupLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    expect(picked(WHO).textContent).not.toContain("not offered");

    app.says(postProcessing([]));
    await rechecks.next();
    expect(groupLine()).toBe(`${OFFERS_NO_POST_PROCESSING} ${MODEL_NOTE}`);
    // Every question for the link came with the page's question for the
    // models: none was the group's own.
    expect(asked()).toBe(askedModels());

    // Gone from the screen: no timer runs, and nothing is asked.
    const last = asked();
    unmount();
    await settle();
    expect(rechecks.running()).toBe(0);
    expect(asked()).toBe(last);
  });

  test("after a choice is stored the page asks at once what holds now, and the group says it", async () => {
    noDictation();
    const app = await backend(postProcessing([GEMMA]));
    // By the time the choice is stored, the server offers the model no more.
    mockCommand("changeServerPostProcessingSetting", async () => {
      app.says(postProcessing([]));
      return ok(null);
    });
    mockCommand("changeServerPostProcessingFallbackSetting", async () => {
      app.says(state("unreachable"));
      return ok(null);
    });
    await renderServer(SET);
    expect(groupLine()).toBe(offersModels(GEMMA_NAME));
    const before = asked();
    const beforeModels = askedModels();

    await choose(WHO, GEMMA_ON_SERVER);
    expect(whoWrites()).toEqual([{ kind: "model", id: GEMMA }]);
    // One more question, the page's, without waiting for its two seconds.
    expect(asked()).toBe(before + 1);
    expect(askedModels()).toBe(beforeModels + 1);
    expect(groupLine()).toBe(`${OFFERS_NO_POST_PROCESSING} ${MODEL_NOTE}`);
    expect(picked(WHO).textContent).toContain(
      `${GEMMA_ON_SERVER} (not offered right now)`,
    );

    await choose(FALLBACK, PROFILE_PROVIDER);
    expect(fallbackWrites()).toEqual(["profile_provider"]);
    expect(asked()).toBe(before + 2);
    expect(askedModels()).toBe(beforeModels + 2);
    // The page says it too, right above.
    expect(stateText()).toBe(UNREACHABLE);
    expect(groupLine()).toBe(NO_SESSION);
    // The application's settings: no profile gets a value of its own.
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("with the switch off it stays, both choices locked, what is stored readable, and without its sentence", async () => {
    noDictation();
    await backend(state("off"));
    await renderServer({
      ...SET,
      server_enabled: false,
      server_post_processing: { kind: "model", id: GEMMA },
      server_post_processing_fallback: "profile_provider",
    });
    expect(groups()).toEqual([TITLE, POST_PROCESSING]);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(WHO).textContent).toContain(GEMMA_ON_SERVER);
    expect(picked(WHO).textContent).not.toContain("not offered");
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(picked(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
    // A locked choice doesn't open.
    await press(picked(WHO));
    expectSameList(entries(WHO), []);
    await press(picked(FALLBACK));
    expectSameList(entries(FALLBACK), []);
    // The page says where the link stands right above; the group has no
    // sentence of its own, and "no server is set" would be wrong here.
    expect(stateText()).toBe(OFF);
    expect(groupLine()).toBeNull();
    expect(visibleText()).not.toContain(NO_SERVER);
    expect(visibleText()).not.toContain(GEMMA);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("without an address it is locked likewise and says that no server is set, whatever the switch says", async () => {
    noDictation();
    // The switch on, as it comes.
    await backend(state("off"));
    const on = await renderServer({
      server_post_processing: { kind: "forward" },
    });
    expect(theSwitch().checked).toBe(true);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(WHO).textContent).toContain(FORWARD);
    expect(picked(WHO).textContent).not.toContain("not offered");
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(picked(FALLBACK).textContent).toContain(KEEP_TEXT);
    // The page says nothing of a link here, so the sentence stands alone.
    expect(stateText()).toBeNull();
    expect(groupLine()).toBe(NO_SERVER);
    expect(rawTextIn()).toEqual([]);
    on.unmount();

    // The switch off: nothing stored, and what holds is readable.
    await backend(state("off"));
    const off = await renderServer({ server_enabled: false });
    expect(theSwitch().checked).toBe(false);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(WHO).textContent).toContain(HERE);
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(picked(FALLBACK).textContent).toContain(KEEP_TEXT);
    expect(stateText()).toBeNull();
    expect(groupLine()).toBe(NO_SERVER);
    off.unmount();

    // An address of blanks alone is none.
    await backend(state("off"));
    await renderServer({ server_address: "   " });
    expect(picked(WHO).disabled).toBe(true);
    expect(groupLine()).toBe(NO_SERVER);
    expect(rawTextIn()).toEqual([]);
  });

  test("switching the server off locks the choices at once, and on again opens them", async () => {
    noDictation();
    const app = await backend(postProcessing([GEMMA]));
    mockCommand("changeServerEnabledSetting", async (enabled) => {
      app.says(enabled ? postProcessing([GEMMA]) : state("off"));
      return ok(null);
    });
    await renderServer({
      ...SET,
      server_post_processing: { kind: "model", id: GEMMA },
    });
    expect(picked(WHO).disabled).toBe(false);
    expect(picked(FALLBACK).disabled).toBe(false);
    expect(groupLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);

    await press(theSwitch());
    expect(switchWrites()).toEqual([false]);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(picked(WHO).textContent).toContain(GEMMA_ON_SERVER);
    expect(groupLine()).toBeNull();
    expect(visibleText()).not.toContain(NO_SERVER);
    // Locking stores nothing: what was chosen waits for the next time.
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);

    await press(theSwitch());
    expect(switchWrites()).toEqual([false, true]);
    expect(picked(WHO).disabled).toBe(false);
    expect(picked(FALLBACK).disabled).toBe(false);
    expect(groupLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("emptying the address locks them too, and the sentence comes and goes with the stored address", async () => {
    noDictation();
    const app = await backend(postProcessing([GEMMA]));
    mockCommand("changeServerAddressSetting", async (address) => {
      app.says(address === "" ? state("off") : postProcessing([GEMMA]));
      return ok(null);
    });
    await renderServer(SET);
    expect(picked(WHO).disabled).toBe(false);
    expect(groupLine()).toBe(offersModels(GEMMA_NAME));

    await type(addressField(), "  ");
    // Typed, not stored yet: the server is still in use.
    expect(picked(WHO).disabled).toBe(false);
    expect(visibleText()).not.toContain(NO_SERVER);
    await leave(addressField());
    expect(addressWrites()).toEqual([""]);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(groupLine()).toBe(NO_SERVER);

    // An address again: open, and the sentence is gone.
    await type(addressField(), ADDRESS);
    expect(groupLine()).toBe(NO_SERVER);
    await leave(addressField());
    expect(addressWrites()).toEqual(["", ADDRESS]);
    expect(picked(WHO).disabled).toBe(false);
    expect(groupLine()).toBe(offersModels(GEMMA_NAME));
    expect(visibleText()).not.toContain(NO_SERVER);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    noDictation();
    await backend(postProcessing([GEMMA]), {
      models: [chosen(appId(ULTRA), "server")],
    });
    const { unmount } = await renderServer(SET);
    expect(groups()).toEqual([
      "DanyWhere Server",
      "Was er anbietet",
      "Diktieren mit",
      "Nachbearbeitung auf dem Server",
      "Deine Sprachmodelle",
    ]);
    expect(rawTextIn()).toEqual([]);
    unmount();

    await backend(state("off"));
    const off = await renderServer({
      ...SET,
      server_enabled: false,
      server_post_processing: { kind: "model", id: GEMMA },
    });
    expect(groups()).toEqual([
      "DanyWhere Server",
      "Nachbearbeitung auf dem Server",
    ]);
    const who = within(
      screen.getByRole("group", { name: "Nachbearbeitet von" }),
    ).getByRole("combobox") as HTMLButtonElement;
    expect(who.disabled).toBe(true);
    expect(who.textContent).toContain(`${GEMMA_NAME} auf dem Server`);
    expect(who.textContent).not.toContain("gerade nicht im Angebot");
    expect(stateText()).toBe("Aus. Dieser Computer transkribiert.");
    expect(visibleText()).not.toContain("Es ist kein Server eingetragen.");
    expect(rawTextIn()).toEqual([]);
    off.unmount();

    // No address stored: the sentence, right above the two choices.
    await backend(state("off"));
    await renderServer({
      server_post_processing: { kind: "model", id: GEMMA },
    });
    expect(
      screen.getByRole("group", { name: "Nachbearbeitet von" }).parentElement
        ?.previousElementSibling?.textContent ?? null,
    ).toBe("Es ist kein Server eingetragen.");
    expect(stateText()).toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the page's last group answers "did my last dictation go to the
// server?" with the sentence History shows for that dictation (`stepLine`),
// so that both say it in the same words.
describe("Last Dictation, on the page Server", () => {
  const LAST = "Last Dictation";
  const NO_SERVER = "No server was in use for it.";

  /** A time of day, today or `daysAgo` days ago, in seconds. */
  const at = (hours: number, minutes: number, daysAgo = 0): number => {
    const day = new Date();
    day.setDate(day.getDate() - daysAgo);
    day.setHours(hours, minutes, 0, 0);
    return Math.floor(day.getTime() / 1000);
  };

  /** A dictation made at `timestamp` (seconds, as an entry keeps it), whose
   * transcription step is `step`; a step keeps its time in milliseconds. */
  const dictation = (
    step: Partial<VersionStep>,
    timestamp = at(10, 31),
    later: { text: string; steps: Partial<VersionStep>[] }[] = [],
  ): HistoryEntry =>
    ({
      id: 7,
      timestamp,
      top: later.length,
      versions: [
        {
          text: "Hello there.",
          steps: [
            {
              by: "transcription",
              model: appId(ULTRA),
              at: timestamp * 1000,
              ...step,
            },
          ],
        },
        ...later,
      ],
    }) as unknown as HistoryEntry;

  /** History holds `entries`, newest first. */
  const history = (entries: HistoryEntry[]) =>
    mockCommand("getHistoryEntries", async () =>
      ok({ entries, has_more: false }),
    );

  /** What the row's sign says: "server", "here_instead", "here" or "none". */
  const lastPlace = () =>
    document
      .querySelector("[data-last-dictation]")
      ?.getAttribute("data-last-dictation") ?? null;

  const time = () => timeOfDay(at(10, 31), "en");

  test("says where the newest dictation was computed, in History's words", async () => {
    history([dictation({ server: { name: SERVER, part: "ran", sent: true } })]);
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderServer(SET);
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME} on the server ${SERVER}, ${time()}`,
    ]);
    expect(lastPlace()).toBe("server");
    // The newest entry alone is asked for.
    expect(callsOf("getHistoryEntries")).toEqual([[null, 1]]);
    expect(visibleText()).not.toContain(appId(ULTRA));
    expect(rawTextIn()).toEqual([]);
  });

  test("this computer transcribed because the server didn't answer or couldn't do it", async () => {
    const cases: ["unreachable" | "failed", string][] = [
      ["unreachable", "because the server didn't answer"],
      ["failed", "because the server couldn't do it"],
    ];
    for (const [part, why] of cases) {
      history([dictation({ server: { name: SERVER, part, sent: true } })]);
      await backend(state("unreachable"));
      const { unmount } = await renderServer(SET);
      expect(rowsOf(LAST)).toEqual([
        `Transcribed with ${ULTRA_NAME} on this computer, ${why}, ${time()}`,
      ]);
      expect(lastPlace()).toBe("here_instead");
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("this computer transcribed because the server doesn't offer the model, and nothing went wrong", async () => {
    history([dictation({ server: { name: SERVER, part: "not_offered" } })]);
    await backend(connected([], [TURBO]));
    await renderServer(SET);
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME} on this computer, because the server doesn't offer this model, ${time()}`,
    ]);
    expect(lastPlace()).toBe("here");
  });

  test("a dictation made without a server says so", async () => {
    history([dictation({})]);
    await backend(state("off"));
    await renderServer({ ...SET, server_enabled: false });
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME}, ${time()}`,
      NO_SERVER,
    ]);
    expect(lastPlace()).toBe("none");
    expect(rawTextIn()).toEqual([]);
  });

  test("a dictation of another day is named with its date", async () => {
    const yesterday = at(22, 5, 1);
    history([
      dictation(
        { server: { name: SERVER, part: "ran", sent: true } },
        yesterday,
      ),
    ]);
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderServer(SET);
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME} on the server ${SERVER}, ${formatDateTime(String(yesterday), "en")}`,
    ]);
  });

  test("the transcription counts, whatever was made of the text afterwards", async () => {
    history([
      dictation({ server: { part: "ran", sent: true } }, at(10, 31), [
        {
          text: "Hello there!",
          steps: [{ by: "ai", prompt_name: "Grammar", at: at(10, 32) * 1000 }],
        },
      ]),
    ]);
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderServer(SET);
    // A server that had no name yet is "the server".
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME} on the server, ${time()}`,
    ]);
    expect(lastPlace()).toBe("server");
  });

  test("nothing dictated yet, or no server stored: no group", async () => {
    history([]);
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    const empty = await renderServer(SET);
    expect(rowsOf(LAST)).toBeNull();
    empty.unmount();

    history([dictation({})]);
    await backend(state("off"));
    await renderServer();
    expect(rowsOf(LAST)).toBeNull();
  });

  test("without an answer from History the page shows the rest", async () => {
    mockCommand("getHistoryEntries", async () => err("History is closed"));
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderServer(SET);
    expect(rowsOf(LAST)).toBeNull();
    expect(stateText()).toBe(CONNECTED);
    expect(rawTextIn()).toEqual([]);
  });

  test("a new dictation shows at once", async () => {
    let entries = [
      dictation({ server: { name: SERVER, part: "ran", sent: true } }),
    ];
    mockCommand("getHistoryEntries", async () =>
      ok({ entries, has_more: false }),
    );
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderServer(SET);
    expect(lastPlace()).toBe("server");

    // The server is gone, and the next dictation is this computer's.
    const next = dictation(
      { server: { name: SERVER, part: "unreachable" } },
      at(10, 45),
    );
    entries = [next, ...entries];
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: next });
    });
    await settle();
    expect(lastPlace()).toBe("here_instead");
    expect(rowsOf(LAST)).toEqual([
      `Transcribed with ${ULTRA_NAME} on this computer, because the server didn't answer, ${timeOfDay(at(10, 45), "en")}`,
    ]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    history([dictation({ server: { name: SERVER, part: "ran", sent: true } })]);
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    const { unmount } = await renderServer(SET);
    const rows = rowsOf("Letztes Diktat");
    expect(rows?.length).toBe(1);
    expect(rows?.[0]).toContain(ULTRA_NAME);
    expect(rows?.[0]).toContain(`auf dem Server ${SERVER}`);
    expect(rows?.[0]).toContain(timeOfDay(at(10, 31), "de"));
    expect(rawTextIn()).toEqual([]);
    unmount();

    history([dictation({})]);
    await backend(state("off"));
    await renderServer({ ...SET, server_enabled: false });
    expect(rowsOf("Letztes Diktat")?.[1]).toBe(
      "Dabei war kein Server in Verwendung.",
    );
  });
});

// DanyWhere (user, 2026-12-08, "126: a"): the "?" next to the page's title
// opens the manual's chapter on a DanyWhere server, in the manual's window
// (`OpenManualProvider`), as the "?" of End Shortcuts opens its own.
describe("the manual's chapter from the page Server", () => {
  const CHAPTER = "how-it-works/danywhere-server/";
  /** The manual's chapters the page asked the settings window to show. */
  const openedChapters: (string | undefined)[] = [];

  /** The page inside the settings window, which can show the manual. */
  const renderInWindow = (app: App = {}) => {
    openedChapters.length = 0;
    return renderPage(
      <OpenManualProvider value={(page) => openedChapters.push(page)}>
        <ServerSettings />
      </OpenManualProvider>,
      { settings: settingsWith({ app }) },
    );
  };

  const helpButtons = (name = /^Open the manual: /u) =>
    screen.queryAllByRole("button", { name });

  test("a button next to the title opens the chapter", async () => {
    await backend(state("off"));
    await renderInWindow();

    expect(helpButtons().length).toBe(1);
    const [button] = helpButtons();
    // The chapter by the name of the manual's page. `rawTextIn` knows no
    // key under `manual.`, so a missing text shows only here.
    expect(button.getAttribute("title")).toBe(
      "Open the manual: A DanyWhere Server",
    );
    const title = screen.getByRole("heading", { name: TITLE });
    expect(title.parentElement?.contains(button)).toBe(true);

    await press(button);

    expect(openedChapters).toEqual([CHAPTER]);
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    expect(switchWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("is there with a server connected too", async () => {
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    await renderInWindow(SET);

    expect(helpButtons().length).toBe(1);
    await press(helpButtons()[0]);

    expect(openedChapters).toEqual([CHAPTER]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await backend(state("off"));
    await renderInWindow();

    const german = helpButtons(/^Handbuch öffnen: /u);
    expect(german.length).toBe(1);
    expect(german[0].getAttribute("title")).toBe(
      "Handbuch öffnen: Ein DanyWhere Server",
    );
    await press(german[0]);

    expect(openedChapters).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await backend(state("off"));
    await renderServer();

    expect(screen.getByRole("heading", { name: TITLE })).toBeTruthy();
    expect(helpButtons().length).toBe(0);
  });
});

// DanyWhere: the second kind of server, a Sharplight server (sidecar
// qa/2026-12-10_2336_auftrag-app-auf-sharplight-protokoll-umbauen.md, step
// 3). The page chooses the kind (`server_kind`); each kind keeps its own
// address and key, and the page shows and stores those of the kind chosen.
// A Sharplight server speaks OpenAI's endpoints under a base address such
// as https://api.danywhere.net/v1 (DanyWhere's own, as it comes); there is
// no session and no build to name, the link asks its model list. It
// post-processes as a DanyWhere server with models of its own does, with
// the models its list offers for that, and hands nothing on to a provider.
describe("a Sharplight server, on the page Server", () => {
  const KIND = "Server Type";
  const DANYWHERE = "DanyWhere Server";
  const SHARPLIGHT = "Sharplight Server";
  const FACTORY = "https://api.danywhere.net/v1";
  const HOST = "api.danywhere.net";
  const SL_KEY = "sl-7c41d0e9a2b84f16";
  /** A Sharplight server chosen, at the address it comes with. */
  const CHOSEN: App = {
    server_kind: "sharplight",
    sharplight_address: FACTORY,
    sharplight_access_key: SL_KEY,
    // A DanyWhere server stored from before stays stored and unused.
    ...SET,
  };

  const ABOUT_SHARPLIGHT =
    "A Sharplight server transcribes instead of this computer and shows the words while you dictate, with the speech models it offers. When it doesn't answer, this computer does it as before, and a notice says so.";
  // Where a server comes from: signed in, whoever runs it unlocks the
  // account; a server without a sign-in takes a key.
  const WHERE_FROM_SHARPLIGHT =
    "As it comes, the address is that of DanyWhere's own Sharplight server. Sign in below: with an invitation you're in right away; without one, whoever runs the server has to unlock your account first. A server without a sign-in takes an access key from whoever runs it.";
  const CONNECTED_SHARPLIGHT = `Connected to ${HOST}.`;
  const INVALID_SHARPLIGHT =
    "This is no address. It looks like https://server/v1.";
  const NOT_A_SHARPLIGHT =
    "Something answers at this address, but it is no Sharplight server.";
  const BUSY = "The server is busy: try again in a moment.";
  const UNENCRYPTED_SHARPLIGHT =
    "This connection isn't encrypted: the audio and the access key cross the network in the open. Use https:// or a VPN.";
  const WITH_WHISPER_ONLY =
    "Word lists and “Translate to English” go along through the server with Whisper only.";
  // What the group said until a Sharplight server post-processed too.
  const POST_PROCESSING_LOCKED =
    "A Sharplight server doesn't post-process for DanyWhere yet";
  const GEMMA = "gemma-4-12b";
  const GEMMA_ON_SERVER = "Gemma 4 12B on the server";
  const HERE = "The configured provider, from this computer";
  const FORWARD = "The configured provider, through the server";
  const POST_PROCESSES_WITH_GEMMA =
    "The server post-processes with: Gemma 4 12B.";
  const MODEL_NOTE =
    "The dictation goes to the server; no other provider gets it.";
  const NO_SERVER = "No server is set.";

  /** What a Sharplight server's link says while it answers: its host, no
   * build. */
  const sharplightConnected = (live: string[], text: string[]): ServerState =>
    state("connected", {
      server: HOST,
      version: "",
      live_models: live,
      text_models: text,
    });

  const choice = (label: string) => screen.getByRole("group", { name: label });
  const picked = (label: string) =>
    within(choice(label)).getByRole("combobox") as HTMLButtonElement;
  const entries = (label: string) =>
    within(choice(label)).queryAllByRole("option");
  const choose = async (label: string, name: string) => {
    await press(picked(label));
    const found = entries(label).find(
      (button) => button.textContent?.trim() === name,
    );
    if (!found) throw new Error(`“${label}” has no entry “${name}”`);
    await press(found);
  };

  const kindWrites = () =>
    callsOf("changeServerKindSetting").map(([kind]) => kind);
  const slAddressWrites = () =>
    callsOf("changeSharplightAddressSetting").map(([address]) => address);
  // The key is no setting: it goes to the sign-ins' file through its own
  // command (`ServerSignIn.test.tsx`).
  const slKeyWrites = () =>
    callsOf("setSharplightAccessKey").map(([key]) => key);

  const noDictation = () =>
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );

  test("as it comes the page is for a DanyWhere server, and the type switches to a Sharplight server", async () => {
    await backend(state("off"));
    await renderServer();
    expect(picked(KIND).textContent).toContain(DANYWHERE);
    await press(picked(KIND));
    expect(entries(KIND).map((entry) => entry.textContent?.trim())).toEqual([
      DANYWHERE,
      SHARPLIGHT,
    ]);
    await press(
      entries(KIND).find((entry) => entry.textContent?.trim() === SHARPLIGHT)!,
    );
    expect(kindWrites()).toEqual(["sharplight"]);
    // Choosing the kind touches no address and no key.
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    expect(slAddressWrites()).toEqual([]);
    expect(slKeyWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the type's choice is named by its label for a screen reader", async () => {
    await backend(state("connecting"));
    await renderServer(CHOSEN);
    expectSame(screen.getByRole("combobox", { name: KIND }), picked(KIND));
  });

  test("and back to a DanyWhere server", async () => {
    await backend(state("connecting"));
    await renderServer(CHOSEN);
    expect(picked(KIND).textContent).toContain(SHARPLIGHT);
    await choose(KIND, DANYWHERE);
    expect(kindWrites()).toEqual(["danywhere"]);
  });

  test("chosen, the page says what a Sharplight server is, and shows its own address, DanyWhere's as it comes, and its own key field, which never shows a key", async () => {
    await backend(state("connecting"));
    await renderServer(CHOSEN);
    const page = visibleText();
    expect(
      screen.getByRole("heading", { level: 2, name: SHARPLIGHT }),
    ).toBeTruthy();
    expectSame(screen.queryByRole("heading", { level: 2, name: TITLE }), null);
    expect(page).toContain(ABOUT_SHARPLIGHT);
    expect(page).toContain(WHERE_FROM_SHARPLIGHT);
    expect(page).not.toContain(ABOUT);
    expect(page).not.toContain(WHERE_FROM);
    expect(addressField().value).toBe(FACTORY);
    expect(addressField().placeholder).toBe("https://server/v1");
    // A key the settings still hold from before doesn't come back.
    expect(keyField().value).toBe("");
    expect(keyField().type).toBe("password");
    // The DanyWhere server's address and key are not on the page.
    expect(page).not.toContain(ADDRESS);
    expect(page).not.toContain(SL_KEY);
    expect(rawTextIn()).toEqual([]);
  });

  test("its address and key are stored as the Sharplight server's, without the spaces around them, and the DanyWhere server's stay", async () => {
    await backend(state("connecting"));
    await renderServer(CHOSEN);
    await type(addressField(), "  https://sl.example:8600/v1 ");
    await leave(addressField());
    await type(keyField(), " sl-other-key ");
    await pressEnterIn(keyField());
    expect(slAddressWrites()).toEqual(["https://sl.example:8600/v1"]);
    expect(slKeyWrites()).toEqual(["sl-other-key"]);
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    // After each save the page asks at once what holds now.
    expect(asked()).toBeGreaterThanOrEqual(3);
  });

  test("it says where the link to a Sharplight server stands, in its own words where they differ", async () => {
    const cases: [ServerStatus, string, string][] = [
      ["connecting", CONNECTING, "connecting"],
      ["unreachable", UNREACHABLE, "down"],
      ["unknown_key", UNKNOWN_KEY, "down"],
      ["invalid_address", INVALID_SHARPLIGHT, "down"],
      ["not_a_server", NOT_A_SHARPLIGHT, "down"],
      ["busy", BUSY, "down"],
    ];
    for (const [status, line, kind] of cases) {
      await backend(state(status));
      const { unmount } = await renderServer(CHOSEN);
      expect(stateText()).toBe(line);
      expect(stateKind()).toBe(kind);
      expect(rowsOf(OFFERS)).toBeNull();
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  // Finding 3 of the sidecar's
  // qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md:
  // signed out, the page said "The server doesn't know this access key."
  // under "Access Key", although none was stored. The server refuses the
  // app (401) in both cases; what the app asks with says why.
  describe("when the server refuses the app", () => {
    const NOT_SIGNED_IN = "You aren't signed in to the server: sign in again.";
    // A sign-in the server refuses for no reason the sign-in knows: the
    // account isn't let in, as the notice and the tray say.
    const NOT_UNLOCKED =
      "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.";
    const SIGN_IN_REFUSED = NOT_UNLOCKED;
    const ACCOUNT = { provider: "google", email: "tester@example.com" };
    const OFFER = [{ id: "google", name: "Google" }];

    /** The sign-in's state as the backend answers it. */
    const signedIn = (state: Partial<ServerSignInState>) =>
      mockCommand(
        "getServerSignIn",
        async (): Promise<ServerSignInState> => ({
          providers: OFFER,
          account: null,
          in_progress: null,
          key_stored: false,
          problem: null,
          console: null,
          ...state,
        }),
      );

    test("signed out and without a key, it says so, not that a key is unknown", async () => {
      await backend(state("unknown_key"));
      signedIn({});
      await renderServer(CHOSEN);
      expect(stateText()).toBe(NOT_SIGNED_IN);
      expect(stateKind()).toBe("down");
      expect(visibleText()).not.toContain(UNKNOWN_KEY);
      expect(rawTextIn()).toEqual([]);
    });

    test("with a key stored, the refusal is the key's, as before", async () => {
      await backend(state("unknown_key"));
      signedIn({ key_stored: true });
      await renderServer(CHOSEN);
      expect(stateText()).toBe(UNKNOWN_KEY);
    });

    test("signed in and not unlocked yet, the sign-in's line says why, and the state line no more", async () => {
      await backend(state("unknown_key"));
      signedIn({ account: ACCOUNT, problem: "not_unlocked" });
      await renderServer(CHOSEN);
      expectSame(stateLine(), null);
      expect(visibleText()).toContain(NOT_UNLOCKED);
      expect(visibleText()).not.toContain(UNKNOWN_KEY);
    });

    test("signed in and refused for no reason the sign-in knows, it says the sign-in", async () => {
      await backend(state("unknown_key"));
      signedIn({ account: ACCOUNT });
      await renderServer(CHOSEN);
      expect(stateText()).toBe(SIGN_IN_REFUSED);
      expect(stateKind()).toBe("down");
    });

    test("a DanyWhere server's key that it doesn't know is said as before", async () => {
      await backend(state("unknown_key"));
      signedIn({});
      await renderServer(SET);
      expect(stateText()).toBe(UNKNOWN_KEY);
    });

    test("in German", async () => {
      await switchTestLanguage("de");
      await backend(state("unknown_key"));
      signedIn({});
      await renderServer(CHOSEN);
      expect(stateText()).toBe(
        "Du bist beim Server nicht angemeldet: Melde dich neu an.",
      );
    });
  });

  // Each state of DanyWhere's service that keeps a dictation from the
  // server says the sentence its notice says (errors.serverNeededReason),
  // then what becomes of a dictation meanwhile, as the footer's line has it
  // (a computer with a speech model of its own transcribes; one without
  // keeps the recording in History).
  describe("each state says the notice's sentence and what becomes of a dictation", () => {
    const SIGNED_OUT = "You aren't signed in to the server: sign in again.";
    const EXPIRED = "Your sign-in to the server has expired: sign in again.";
    const NOT_LET_IN =
      "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.";
    const MISCONFIGURED =
      "The server's sign-in isn't set up correctly: tell whoever runs the server.";
    const LOCAL = "Until then this computer transcribes.";
    const HISTORY = "Until then your dictations wait in History.";
    const here = (reason: ServerNeeded): DictationPlace => ({
      kind: "local_server_down",
      model: "Parakeet Ultra",
      reason,
    });
    const waits = (reason: ServerNeeded): DictationPlace => ({
      kind: "waits_in_history",
      reason,
    });
    const cases: [string, ServerStatus, ServerNeeded, string][] = [
      ["1, the sign-in has run out", "unknown_key", "sign_in_expired", EXPIRED],
      ["2, not let in yet", "unknown_key", "not_unlocked", NOT_LET_IN],
      ["3, no longer let in", "unknown_key", "not_unlocked", NOT_LET_IN],
      [
        "a sign-in set up wrongly on the server",
        "unknown_key",
        "sign_in_misconfigured",
        MISCONFIGURED,
      ],
      ["signed out", "unknown_key", "not_signed_in", SIGNED_OUT],
      ["4, busy", "busy", "busy", BUSY],
      ["5, not reached", "unreachable", "unreachable", UNREACHABLE],
      ["6, something in between", "unreachable", "unreachable", UNREACHABLE],
    ];
    for (const [name, status, reason, sentence] of cases) {
      test(`state ${name}`, async () => {
        for (const [place, meanwhile] of [
          [here(reason), LOCAL],
          [waits(reason), HISTORY],
        ] as const) {
          await backend(state(status, { reason }));
          mockCommand("getDictationPlace", async () => place);
          const { unmount } = await renderServer(CHOSEN);
          expect(stateText()).toBe(`${sentence} ${meanwhile}`);
          expect(stateKind()).toBe("down");
          expect(rawTextIn()).toEqual([]);
          unmount();
        }
      });
    }

    // 4, 6 and 8 in the pieces alone: the model list answers, and the
    // server refused a dictation's pieces. That reason is the dictation's
    // own (its notice, History); the next dictation goes to the server, so
    // the backend names no reason and the page says it is connected.
    test("with the model list answering, it says connected", async () => {
      await backend(sharplightConnected([PREVIEW_MODEL], [ULTRA]));
      mockCommand(
        "getDictationPlace",
        async (): Promise<DictationPlace> => ({ kind: "danywhere_server" }),
      );
      await renderServer(CHOSEN);
      expect(stateKind()).toBe("connected");
      expect(visibleText()).not.toContain(LOCAL);
      expect(visibleText()).not.toContain(HISTORY);
      expect(rawTextIn()).toEqual([]);
    });

    test("in German", async () => {
      await switchTestLanguage("de");
      await backend(state("busy", { reason: "busy" }));
      mockCommand("getDictationPlace", async () => waits("busy"));
      await renderServer(CHOSEN);
      expect(stateText()).toBe(
        "Der Server ist ausgelastet: Versuche es gleich noch einmal. Bis dahin warten deine Diktate im Verlauf.",
      );
    });
  });

  test("a busy DanyWhere server is said in the same words", async () => {
    await backend(state("busy"));
    await renderServer(SET);
    expect(stateText()).toBe(BUSY);
    expect(stateKind()).toBe("down");
  });

  test("connected, it names the server's host without a build, and says that word lists and Translate go along with Whisper only", async () => {
    await backend(sharplightConnected([PREVIEW_MODEL], [ULTRA, TURBO]));
    await renderServer(CHOSEN);
    expect(stateText()).toBe(CONNECTED_SHARPLIGHT);
    expect(stateKind()).toBe("connected");
    expect(rowsOf(OFFERS)).toEqual([
      SHOWS_WORDS,
      transcribesWith(`${ULTRA_NAME} and ${TURBO_NAME}`),
      WITH_WHISPER_ONLY,
    ]);
    expect(visibleText()).not.toContain("version");
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere: the speech model to dictate with is chosen here too, also
  // one the app doesn't offer for download, so a tester left without one
  // has a way on (sidecar
  // qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md, finding 5 b).
  const DICTATE_WITH = "Dictate With";
  const QWEN = "Qwen3-ASR-1.7B";
  const QWEN_NAME = "Qwen3-ASR 1.7B";
  const modelButton = (name: string) =>
    screen.getByRole("button", { name }) as HTMLButtonElement;

  test("connected, it lists the server's models to dictate with and uses the one he picks", async () => {
    await backend(sharplightConnected([PREVIEW_MODEL], [ULTRA, QWEN]));
    mockCommand("useServerModel", async (id) => ok(appId(id as string)));
    useModelStore.getState().setCurrentModel("");
    await renderServer(CHOSEN);
    expect(rowsOf(DICTATE_WITH)).toEqual([ULTRA_NAME, QWEN_NAME]);
    expect(modelButton(QWEN_NAME).getAttribute("aria-pressed")).toBe("false");

    await press(modelButton(QWEN_NAME));
    expect(callsOf("useServerModel")).toEqual([[QWEN]]);
    expect(modelButton(QWEN_NAME).getAttribute("aria-pressed")).toBe("true");
    expect(rowsOf(DICTATE_WITH)).toEqual([ULTRA_NAME, `${QWEN_NAME} (in use)`]);
    expect(rawTextIn()).toEqual([]);
  });

  // A server set up later moves nothing chosen for this computer: the page
  // says so and is the way to the server's model.
  test("a DanyWhere server's models are there to dictate with too, beside the one chosen for this computer", async () => {
    const here = `this-computer/${appId(ULTRA)}`;
    await backend(connected([PREVIEW_MODEL], [ULTRA, "not-in-any-catalog"]), {
      models: [chosen(here, "chosen_here")],
    });
    mockCommand("useServerModel", async (id) => ok(appId(id as string)));
    useModelStore.getState().setCurrentModel(here);
    await renderServer({ server_address: "ws://studio.example:8443" });
    expect(visibleText()).toContain(
      "this computer transcribes, because the model is chosen for this computer.",
    );
    expect(visibleText()).not.toContain("this-computer/");
    expect(rowsOf(DICTATE_WITH)).toEqual([ULTRA_NAME]);
    expect(modelButton(ULTRA_NAME).disabled).toBe(false);
    await press(modelButton(ULTRA_NAME));
    expect(callsOf("useServerModel")).toEqual([[ULTRA]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a model he can't use is said, not swallowed", async () => {
    await backend(sharplightConnected([PREVIEW_MODEL], [ULTRA]));
    mockCommand("useServerModel", async () =>
      err("Model load already in progress"),
    );
    await renderServer(CHOSEN);
    await press(modelButton(ULTRA_NAME));
    expect(raisedNotices()).toEqual([
      "Couldn't Choose the Server's Speech Model | Model load already in progress",
    ]);
  });

  test("an http:// address to another computer gets the warning, https:// and this computer don't, and a ws:// address stored for a DanyWhere server doesn't count", async () => {
    const cases: [string, boolean][] = [
      ["http://studio.example:8600/v1", true],
      ["https://studio.example/v1", false],
      ["http://127.0.0.1:18600/v1", false],
      [FACTORY, false],
    ];
    for (const [address, warned] of cases) {
      await backend(state("connecting"));
      const { unmount } = await renderServer({
        ...CHOSEN,
        // Open to the network, but not the kind in use.
        server_address: "ws://studio.example:8443",
        sharplight_address: address,
      });
      expect(visibleText().includes(UNENCRYPTED_SHARPLIGHT)).toBe(warned);
      expect(visibleText()).not.toContain(UNENCRYPTED);
      unmount();
    }
  });

  test("switched off with its address stored, it says so, also without a DanyWhere server's address", async () => {
    await backend(state("off"));
    await renderServer({
      ...CHOSEN,
      server_address: "",
      server_enabled: false,
    });
    expect(stateText()).toBe(OFF);
    expect(stateKind()).toBe("off");
  });

  /** What the group says right above its two choices; null while it says
   * nothing. */
  const groupLine = () =>
    choice(WHO).parentElement?.previousElementSibling?.textContent ?? null;
  /** A Sharplight server's link that answers and post-processes with
   * `models`; it hands nothing on. */
  const sharplightPostProcessing = (models: string[]): ServerState => ({
    ...sharplightConnected([PREVIEW_MODEL], [ULTRA]),
    post_process_models: models,
  });

  test("in use at the address it comes with and the switch on as it comes, the group Post-Processing on the Server is open, offers the server's models, and nothing to hand on", async () => {
    noDictation();
    await backend(sharplightPostProcessing([GEMMA]));
    await renderServer(CHOSEN);
    expect(theSwitch().checked).toBe(true);
    expect(picked(WHO).disabled).toBe(false);
    expect(picked(WHO).textContent).toContain(HERE);
    expect(groupLine()).toBe(POST_PROCESSES_WITH_GEMMA);
    expect(visibleText()).not.toContain(POST_PROCESSING_LOCKED);
    await press(picked(WHO));
    expect(entries(WHO).map((entry) => entry.textContent?.trim())).toEqual([
      HERE,
      GEMMA_ON_SERVER,
    ]);
    expect(visibleText()).not.toContain(FORWARD);
    await press(
      entries(WHO).find((e) => e.textContent?.trim() === GEMMA_ON_SERVER)!,
    );
    expect(callsOf("changeServerPostProcessingSetting")).toEqual([
      [{ kind: "model", id: GEMMA }],
    ]);
    expect(picked(FALLBACK).disabled).toBe(false);
    expect(groupLine()).toBe(`${POST_PROCESSES_WITH_GEMMA} ${MODEL_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("switched off, the group is locked, what is stored stays readable, and the page says off right above", async () => {
    noDictation();
    await backend(state("off"));
    await renderServer({
      ...CHOSEN,
      server_enabled: false,
      server_post_processing: { kind: "model", id: GEMMA },
      server_post_processing_fallback: "profile_provider",
    });
    expect(stateText()).toBe(OFF);
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(WHO).textContent).toContain(GEMMA_ON_SERVER);
    expect(picked(FALLBACK).disabled).toBe(true);
    expect(groupLine()).toBeNull();
    expect(visibleText()).not.toContain(POST_PROCESSING_LOCKED);
    expect(visibleText()).not.toContain(NO_SERVER);
    expect(callsOf("changeServerPostProcessingSetting")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("without its own address the group is locked and says that no server is set, whatever a DanyWhere server's address says", async () => {
    for (const address of ["", "   "]) {
      noDictation();
      await backend(state("off"));
      // CHOSEN keeps a DanyWhere server's address stored from before.
      const { unmount } = await renderServer({
        ...CHOSEN,
        sharplight_address: address,
        server_post_processing: { kind: "model", id: GEMMA },
      });
      expect(picked(WHO).disabled).toBe(true);
      expect(groupLine()).toBe(NO_SERVER);
      expect(visibleText()).not.toContain(POST_PROCESSING_LOCKED);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("switching the Sharplight server off locks the choices at once, and on again opens them", async () => {
    noDictation();
    const app = await backend(sharplightPostProcessing([GEMMA]));
    mockCommand("changeServerEnabledSetting", async (enabled) => {
      app.says(enabled ? sharplightPostProcessing([GEMMA]) : state("off"));
      return ok(null);
    });
    await renderServer({
      ...CHOSEN,
      server_post_processing: { kind: "model", id: GEMMA },
    });
    expect(picked(WHO).disabled).toBe(false);
    await press(theSwitch());
    expect(picked(WHO).disabled).toBe(true);
    expect(picked(FALLBACK).disabled).toBe(true);
    await press(theSwitch());
    expect(picked(WHO).disabled).toBe(false);
    expect(groupLine()).toBe(`${POST_PROCESSES_WITH_GEMMA} ${MODEL_NOTE}`);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    noDictation();
    await backend(sharplightConnected([PREVIEW_MODEL], [ULTRA, TURBO]));
    await renderServer(CHOSEN);
    expect(picked("Server-Art").textContent).toContain("Sharplight Server");
    expect(stateText()).toBe(`Verbunden mit ${HOST}.`);
    expect(rawTextIn()).toEqual([]);
  });
});
