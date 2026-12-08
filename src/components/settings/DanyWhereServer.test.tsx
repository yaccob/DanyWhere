// DanyWhere: the row "DanyWhere Server" among the experimental settings of
// the Debug page, after "Transcribe with Sharplight" (sidecar
// qa/2026-12-07_1645_auftrag-danywhere-server-stufe-s1-abschluss.md). A
// DanyWhere server is another computer that transcribes instead of this one
// and shows the words while the user dictates. Two settings of the
// application name it: its address and the app's access key for it, both
// empty as they come, which means no server, and nothing changes. The link
// to the server comes and goes by itself, so the row says where it stands
// and asks again and again while it shows.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ServerState, ServerStatus } from "@/bindings";
import { DebugSettings } from "./debug/DebugSettings";
import { DanyWhereServer } from "./DanyWhereServer";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const TITLE = "DanyWhere Server";
const ABOUT =
  "A DanyWhere server transcribes instead of this computer and shows the words while you dictate, with the speech models it offers. When it doesn't answer, this computer does it as before, and a notice says so. Leave the address empty to use no server.";

const ADDRESS = "ws://studio.example:8443";
const KEY = "dw-3f9a1c77e2b04d58";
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

const CONNECTING = "Connecting…";
const CONNECTED = `Connected to ${SERVER} (version ${VERSION}).`;
const SHOWS_WORDS = "It shows the words while you dictate.";
const transcribesWith = (models: string) => `It transcribes with: ${models}.`;
const OFFERS_NOTHING = "It offers no speech model.";
const UNREACHABLE =
  "The server doesn't answer. DanyWhere keeps trying; until then this computer transcribes.";
const UNKNOWN_KEY = "The server doesn't know this access key.";
const TOO_MANY_SESSIONS =
  "This access key has too many connections open on the server.";
const OTHER_VERSION = "The server speaks another version than this DanyWhere.";
const INVALID_ADDRESS =
  "This is no address. It looks like ws://server:8443 or wss://server.";
const NOT_A_SERVER =
  "Something answers at this address, but it is no DanyWhere server.";

const state = (
  status: ServerStatus,
  session: Partial<ServerState> = {},
): ServerState => ({
  status,
  server: null,
  version: null,
  live_models: [],
  text_models: [],
  // What the server post-processes with is the next row's.
  post_process_models: [],
  post_process_forwards: [],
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
  modelInfo(`handy-computer/${catalogId}-gguf/${catalogId}-Q8_0.gguf`, name, {
    source: {
      HuggingFace: {
        repo_id: `handy-computer/${catalogId}-gguf`,
        revision: "main",
      },
    },
  });

/**
 * The app as the row meets it: the backend answers `first` when the row
 * asks where the link stands, and the model store lists the app's models
 * (unless `listed` is false). `says` changes the answer from then on.
 */
const backend = async (
  first: ServerState,
  { listed = true }: { listed?: boolean } = {},
) => {
  let now = first;
  mockCommand("getServerState", async () => now);
  mockCommand("getAvailableModels", () =>
    ok(
      listed
        ? [listedModel(ULTRA, ULTRA_NAME), listedModel(TURBO, TURBO_NAME)]
        : [],
    ),
  );
  await useModelStore.getState().initialize();
  await settle();
  return {
    says: (next: ServerState) => {
      now = next;
    },
  };
};

/** The row alone, with the application's settings `app`. Unless a test
 * says how often the row asks again, it doesn't within the test. */
const renderRow = (
  app: { server_address?: string; server_access_key?: string } = {},
  recheckMs?: number,
) =>
  renderPage(
    <DanyWhereServer
      descriptionMode="tooltip"
      grouped={true}
      recheckMs={recheckMs}
    />,
    { settings: settingsWith({ app }) },
  );

const field = (label: string) =>
  screen.getByLabelText(label) as HTMLInputElement;
const addressField = () => field("Address");
const keyField = () => field("Access Key");

/** The row: the title's block with its fields and its line. */
const theRow = (title = TITLE) =>
  screen.getByText(title).closest<HTMLElement>(".px-4")!;

/** What the row says under its title about the link; null while it says
 * nothing (its description is behind the info button then). */
const theLine = (title = TITLE) =>
  theRow(title).querySelector("p")?.textContent ?? null;

/** How often the row asked the backend where the link stands. */
const asked = () => callsOf("getServerState").length;

/** The writes of the two settings, as the values sent. */
const addressWrites = () =>
  callsOf("changeServerAddressSetting").map(([address]) => address);
const keyWrites = () =>
  callsOf("changeServerAccessKeySetting").map(([key]) => key);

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

/** Time enough for several rechecks of a row that asks every 20 ms, had
 * it any left. */
const aWhile = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 120));
  });

describe("DanyWhere Server, on the Debug page", () => {
  test("as it comes, both fields are empty and the row says nothing of a link", async () => {
    await backend(state("off"));
    await renderRow();
    expect(addressField().value).toBe("");
    expect(keyField().value).toBe("");
    expect(addressField().placeholder).toBe("ws://server:8443");
    expect(theLine()).toBeNull();
    // It asked all the same: the backend says whether a server is set.
    expect(asked()).toBeGreaterThan(0);
    expect(addressWrites()).toEqual([]);
    expect(keyWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the stored address and access key are in the fields, the key unreadable", async () => {
    await backend(state("connecting"));
    await renderRow(SET);
    expect(addressField().value).toBe(ADDRESS);
    expect(addressField().type).toBe("text");
    expect(keyField().value).toBe(KEY);
    expect(keyField().type).toBe("password");
    expect(rawTextIn()).toEqual([]);
  });

  test("leaving the address field stores a new address without the spaces around it, and nothing when it is the same", async () => {
    await backend(state("off"));
    await renderRow();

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
    await renderRow({ server_address: ADDRESS });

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
    await renderRow();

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
    mockCommand("changeServerAddressSetting", async () =>
      err("the settings file can't be written"),
    );
    await renderRow();

    await type(addressField(), ADDRESS);
    await leave(addressField());
    expect(addressWrites()).toEqual([ADDRESS]);
    expect(addressField().value).toBe("");
    expect(raisedNotices().join("\n")).toContain(
      "the settings file can't be written",
    );
  });

  test("with a server set, it says where the link stands", async () => {
    const cases: [ServerStatus, string][] = [
      ["connecting", CONNECTING],
      ["unreachable", UNREACHABLE],
      ["unknown_key", UNKNOWN_KEY],
      ["too_many_sessions", TOO_MANY_SESSIONS],
      ["other_version", OTHER_VERSION],
      ["invalid_address", INVALID_ADDRESS],
      ["not_a_server", NOT_A_SERVER],
    ];
    for (const [status, line] of cases) {
      await backend(state(status));
      const { unmount } = await renderRow(SET);
      expect(theLine()).toBe(line);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("connected, it names the server and says what the server offers", async () => {
    const cases: [string[], string[], string][] = [
      [[PREVIEW_MODEL], [], `${CONNECTED} ${SHOWS_WORDS}`],
      [[], [ULTRA], `${CONNECTED} ${transcribesWith(ULTRA_NAME)}`],
      [
        [PREVIEW_MODEL],
        [ULTRA, TURBO],
        `${CONNECTED} ${SHOWS_WORDS} ${transcribesWith(`${ULTRA_NAME}, ${TURBO_NAME}`)}`,
      ],
      [[], [], `${CONNECTED} ${OFFERS_NOTHING}`],
    ];
    for (const [live, text, line] of cases) {
      await backend(connected(live, text));
      const { unmount } = await renderRow(SET);
      expect(theLine()).toBe(line);
      // No id of the catalog shows, nor one of the app's.
      expect(visibleText()).not.toContain(ULTRA);
      expect(visibleText()).not.toContain(PREVIEW_MODEL);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a model the app doesn't list is called as the catalog calls it, one no catalog knows by the server's id", async () => {
    await backend(connected([], [TURBO, CANARY, UNKNOWN]));
    const { unmount } = await renderRow(SET);
    expect(theLine()).toBe(
      `${CONNECTED} ${transcribesWith(`${TURBO_NAME}, ${CANARY_CATALOG_NAME}, ${UNKNOWN}`)}`,
    );
    expect(rawTextIn()).toEqual([]);
    unmount();
  });

  test("while the app lists no model, the catalog's names stand in", async () => {
    await backend(connected([], [ULTRA]), { listed: false });
    await renderRow(SET);
    expect(theLine()).toBe(`${CONNECTED} ${transcribesWith("Parakeet Ultra")}`);
  });

  test("no server set: no line, whatever is left in the answer", async () => {
    await backend(
      state("off", { server: SERVER, version: VERSION, text_models: [ULTRA] }),
    );
    await renderRow();
    expect(theLine()).toBeNull();
  });

  test("after a save the row asks at once what holds now", async () => {
    const app = await backend(state("off"));
    // The backend takes the address, and its link starts to dial.
    mockCommand("changeServerAddressSetting", async () => {
      app.says(state("connecting"));
      return ok(null);
    });
    mockCommand("changeServerAccessKeySetting", async () => {
      app.says(connected([PREVIEW_MODEL], [ULTRA]));
      return ok(null);
    });
    await renderRow();
    expect(theLine()).toBeNull();
    const before = asked();

    await type(addressField(), ADDRESS);
    await leave(addressField());
    expect(asked()).toBeGreaterThan(before);
    expect(theLine()).toBe(CONNECTING);

    await type(keyField(), KEY);
    await leave(keyField());
    expect(theLine()).toBe(
      `${CONNECTED} ${SHOWS_WORDS} ${transcribesWith(ULTRA_NAME)}`,
    );
  });

  test("the link comes and goes by itself: the row asks again and again while it shows", async () => {
    const app = await backend(state("connecting"));
    const { unmount } = await renderRow(SET, 20);
    expect(theLine()).toBe(CONNECTING);
    const first = asked();
    await waitFor(() => expect(asked()).toBeGreaterThan(first + 2));

    app.says(connected([PREVIEW_MODEL], []));
    await waitFor(() => expect(theLine()).toBe(`${CONNECTED} ${SHOWS_WORDS}`));

    app.says(state("unreachable"));
    await waitFor(() => expect(theLine()).toBe(UNREACHABLE));

    // Gone from the screen: nothing left to ask for.
    unmount();
    const gone = asked();
    await aWhile();
    expect(asked()).toBe(gone);
  });

  test("without an answer the row shows its fields and no line", async () => {
    mockCommand("getServerState", async () => {
      throw new Error("no such command");
    });
    await renderRow(SET);
    expect(theLine()).toBeNull();
    expect(addressField().value).toBe(ADDRESS);
    expect(keyField().value).toBe(KEY);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await backend(connected([PREVIEW_MODEL], [ULTRA]));
    const { unmount } = await renderRow(SET);
    expect(visibleText(theRow())).toContain("DanyWhere Server");
    expect(field("Adresse").value).toBe(ADDRESS);
    expect(field("Zugangsschlüssel").value).toBe(KEY);
    expect(theLine()).toBe(
      `Verbunden mit ${SERVER} (Version ${VERSION}). Er zeigt die Worte, während du diktierst. Er transkribiert mit: ${ULTRA_NAME}.`,
    );
    expect(rawTextIn()).toEqual([]);
    unmount();

    await backend(state("unreachable"));
    const unreachable = await renderRow(SET);
    expect(theLine()).toBe(
      "Der Server antwortet nicht. DanyWhere versucht es weiter; bis dahin transkribiert dieser Computer.",
    );
    expect(rawTextIn()).toEqual([]);
    unreachable.unmount();

    await backend(connected([], []));
    await renderRow(SET);
    expect(theLine()).toBe(
      `Verbunden mit ${SERVER} (Version ${VERSION}). Er bietet kein Sprachmodell an.`,
    );
  });

  test("where a sentence ends with an ideographic full stop, the next one follows without a space", async () => {
    await switchTestLanguage("zh");
    await backend(connected([PREVIEW_MODEL], []));
    await renderRow(SET);
    expect(theLine("DanyWhere 服务器")).toBe(
      `已连接到 ${SERVER}（版本 ${VERSION}）。它会在您听写时显示文字。`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is a row after “Transcribe with Sharplight”, its description behind the info button", async () => {
    await backend(state("off"));
    // What the page's other rows ask the backend for.
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
      gpu_devices: [],
    }));
    await renderPage(
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />,
    );
    const page = visibleText();
    const sharplight = page.indexOf("Transcribe with Sharplight");
    const row = page.indexOf(TITLE);
    const next = page.indexOf("Keep Mic Open Between Transcriptions");
    expect(sharplight).toBeGreaterThan(-1);
    expect(row).toBeGreaterThan(sharplight);
    expect(next).toBeGreaterThan(row);
    expect(addressField().value).toBe("");
    expect(keyField().value).toBe("");
    expect(theLine()).toBeNull();

    // Its description, behind the row's info button, says what it does.
    const info = within(theRow()).getByRole("button", {
      name: "More information",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn(theRow())).toEqual([]);
  });
});
