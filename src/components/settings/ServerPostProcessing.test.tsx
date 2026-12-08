// DanyWhere: the row "Post-Processing on the Server", right after "DanyWhere
// Server" among the experimental settings of the Debug page (sidecar
// qa/2026-12-08_1043_auftrag-danywhere-server-stufe-s3.md, strand E). While a
// DanyWhere server is set, two settings of the application say who
// post-processes a dictation: each profile's provider from this computer, as
// it comes; a model of the server's own; or the profile's provider, asked by
// the server with the profile's key. And what follows when the server was to
// and didn't: the text as dictated, as it comes, or the profile's provider
// from this computer. What the server offers comes and goes with the link to
// it, so the row asks again and again while it shows, and what is stored
// stays chosen whatever the server offers.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import i18n from "i18next";
import type {
  PostProcessProvider,
  ServerFallback,
  ServerPostProcessing as Setting,
  ServerState,
  ServerStatus,
} from "@/bindings";
import { DebugSettings } from "./debug/DebugSettings";
import { ServerPostProcessing } from "./ServerPostProcessing";
import { callsOf, err, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import {
  answerLocalModels,
  e4bModel,
  localModel,
} from "@/test/postProcessSetupFixtures";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

// The provider a profile's post-processing asks reads "the provider set in
// the profile" in these texts, in German "Im Profil eingestellter Anbieter"
// (user, 2026-12-08), no longer "the profile's provider".
const TITLE = "Post-Processing on the Server";
const ABOUT =
  "Who post-processes a dictation while a DanyWhere server is set. As it comes, the provider set in each profile does, from this computer.";

const WHO = "Post-processed by";
const HERE = "The provider set in the profile, from this computer";
const onServer = (model: string) => `${model} on the server`;
const notOffered = (model: string) =>
  `${model} on the server (not offered right now)`;
const FORWARD = "The provider set in the profile, through the server";
const FORWARD_NOT_OFFERED =
  "The provider set in the profile, through the server (not offered right now)";

const FALLBACK = "If the server doesn't post-process";
const KEEP_TEXT = "Insert the text as dictated";
const PROFILE_PROVIDER = "Use the provider set in the profile, with a warning";

const NO_SERVER = "No DanyWhere server is set.";
const NO_SESSION = "No session with the server right now.";
const OFFERS_NOTHING = "The server offers no post-processing.";
const offersModels = (models: string) =>
  `The server post-processes with: ${models}.`;
const offersForwards = (providers: string) =>
  `The server hands on to: ${providers}.`;
const MODEL_NOTE =
  "The dictation goes to the server; no other provider gets it.";
const FORWARD_NOTE =
  "The dictation and the profile's API key go to the server, which asks the provider.";

// The server names its own models by their ids in its offer. The app knows
// the first two as models it could run itself and has a name for each; the
// third it doesn't know.
const GEMMA = "gemma-4-12b";
const GEMMA_NAME = "Gemma 4 12B";
const E4B = "gemma-4-e4b";
const E4B_NAME = "Gemma 4 E4B";
const UNKNOWN = "studio-own-llm-2";

// The providers the server hands on to come by their ids too; the app has
// the first two among its providers, the third it doesn't.
const PROVIDERS: PostProcessProvider[] = [
  { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
  {
    id: "anthropic",
    label: "Anthropic",
    base_url: "https://api.anthropic.com/v1",
  },
];
const UNKNOWN_PROVIDER = "studio-own-provider";

const state = (
  status: ServerStatus,
  session: Partial<ServerState> = {},
): ServerState => ({
  status,
  server: null,
  version: null,
  live_models: [],
  text_models: [],
  post_process_models: [],
  post_process_forwards: [],
  ...session,
});

/** A session with the server, which post-processes with its own `models`
 * and hands on to the providers `forwards`. */
const connected = (models: string[], forwards: string[] = []): ServerState =>
  state("connected", {
    server: "Studio",
    version: "0.9.6",
    post_process_models: models,
    post_process_forwards: forwards,
  });

/**
 * The app as the row meets it: the backend answers `first` when the row
 * asks what the server offers, and knows two models of its own by name.
 * `says` changes the answer from then on.
 */
const backend = (first: ServerState) => {
  let now = first;
  mockCommand("getServerState", async () => now);
  answerLocalModels([localModel(), e4bModel()]);
  return {
    says: (next: ServerState) => {
      now = next;
    },
  };
};

interface Stored {
  server_post_processing?: Setting;
  server_post_processing_fallback?: ServerFallback;
}

const MODEL: Stored = { server_post_processing: { kind: "model", id: GEMMA } };

/** The row alone, with the application's settings `app`. Unless a test
 * says how often the row asks again, it doesn't within the test. */
const renderRow = (app: Stored = {}, recheckMs?: number) =>
  renderPage(
    <ServerPostProcessing
      descriptionMode="tooltip"
      grouped={true}
      recheckMs={recheckMs}
    />,
    {
      settings: settingsWith({
        defaults: { post_process_providers: PROVIDERS },
        app,
      }),
    },
  );

/** The row: the title's block with its choices and its line. */
const theRow = (title = TITLE) =>
  screen.getByText(title).closest<HTMLElement>(".px-4")!;

/** What the row says under its title; null while it says nothing. */
const theLine = (title = TITLE) =>
  theRow(title).querySelector("p")?.textContent ?? null;

/** One of the row's two choices, by its label. */
const choice = (label: string) => screen.getByRole("group", { name: label });

/** A choice's button, which shows what is chosen. */
const chosen = (label: string) =>
  within(choice(label))
    .getAllByRole("button")
    .find((button) =>
      button.hasAttribute("aria-expanded"),
    ) as HTMLButtonElement;

/** The entries of a choice's open list; none while it is closed. */
const entries = (label: string) =>
  within(choice(label))
    .getAllByRole("button")
    .filter((button) => !button.hasAttribute("aria-expanded"));

/** The names in a choice's open list. */
const offered = (label: string) =>
  entries(label).map((button) => button.textContent?.trim());

/** The entry `name` of a choice's open list (the choice's own button may
 * read the same). */
const entry = (label: string, name: string) => {
  const found = entries(label).find(
    (button) => button.textContent?.trim() === name,
  );
  if (!found) throw new Error(`“${label}” has no entry “${name}”`);
  return found;
};

/** Opens the choice `label` and takes the entry `name`. */
const choose = async (label: string, name: string) => {
  await press(chosen(label));
  await press(entry(label, name));
};

/** How often the row asked the backend what the server offers. */
const asked = () => callsOf("getServerState").length;

/** The writes of the two settings, as the values sent. */
const whoWrites = () =>
  callsOf("changeServerPostProcessingSetting").map(([value]) => value);
const fallbackWrites = () =>
  callsOf("changeServerPostProcessingFallbackSetting").map(([value]) => value);

/** Time enough for several rechecks of a row that asks every 20 ms, had
 * it any left. */
const aWhile = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 120));
  });

describe("Post-Processing on the Server: who post-processes", () => {
  test("as it comes, the profile's provider does from this computer, and the way back can't be chosen", async () => {
    backend(connected([GEMMA]));
    await renderRow();
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    expect(chosen(FALLBACK).disabled).toBe(true);
    // A disabled choice doesn't open.
    await press(chosen(FALLBACK));
    expect(offered(FALLBACK)).toEqual([]);
    // It asked all the same: the backend says what the server offers.
    expect(asked()).toBeGreaterThan(0);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a model the server offers can be chosen, and the click sends its id", async () => {
    backend(connected([GEMMA]));
    await renderRow();
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME)]);
    // No id shows, only the model's name.
    expect(visibleText()).not.toContain(GEMMA);
    expect(rawTextIn()).toEqual([]);

    await press(entry(WHO, onServer(GEMMA_NAME)));
    expect(whoWrites()).toEqual([{ kind: "model", id: GEMMA }]);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    // The application's setting: no profile gets a value of its own.
    expect(callsOf("setProfileValue")).toEqual([]);
    // Now the way back can be chosen, and the row says what goes where.
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("every model the server offers is an entry, by its name; one the app doesn't know by the server's id", async () => {
    backend(connected([GEMMA, E4B, UNKNOWN]));
    await renderRow();
    expect(theLine()).toBe(
      offersModels(`${GEMMA_NAME}, ${E4B_NAME}, ${UNKNOWN}`),
    );
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([
      HERE,
      onServer(GEMMA_NAME),
      onServer(E4B_NAME),
      onServer(UNKNOWN),
    ]);
    await press(entry(WHO, onServer(E4B_NAME)));
    expect(whoWrites()).toEqual([{ kind: "model", id: E4B }]);
    expect(rawTextIn()).toEqual([]);
  });

  test("handing on is offered only where the server hands on, sends “forward”, and the row then says the API key goes along", async () => {
    backend(connected([GEMMA]));
    const models = await renderRow();
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME)]);
    models.unmount();

    backend(connected([], ["openai", "anthropic"]));
    await renderRow();
    expect(theLine()).toBe(offersForwards("OpenAI, Anthropic"));
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, FORWARD]);
    await press(entry(WHO, FORWARD));
    expect(whoWrites()).toEqual([{ kind: "forward" }]);
    expect(chosen(WHO).textContent).toContain(FORWARD);
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(
      `${offersForwards("OpenAI, Anthropic")} ${FORWARD_NOTE}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a server with models and providers offers both, and a provider the app doesn't know by the server's id", async () => {
    backend(connected([GEMMA], ["anthropic", UNKNOWN_PROVIDER]));
    await renderRow();
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards(`Anthropic, ${UNKNOWN_PROVIDER}`)}`,
    );
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME), FORWARD]);
    expect(rawTextIn()).toEqual([]);
  });

  test("back to this computer sends “off”, and the way back can't be chosen any more", async () => {
    backend(connected([GEMMA]));
    await renderRow(MODEL);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    await choose(WHO, HERE);
    expect(whoWrites()).toEqual([{ kind: "off" }]);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(theLine()).toBe(offersModels(GEMMA_NAME));
  });

  test("taking the entry that is chosen already writes nothing", async () => {
    backend(connected([GEMMA]));
    await renderRow(MODEL);
    const before = asked();
    await choose(WHO, onServer(GEMMA_NAME));
    await choose(FALLBACK, KEEP_TEXT);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    // Nothing was saved, so there is nothing new to ask for.
    expect(asked()).toBe(before);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
  });

  test("a choice the backend refuses goes back to what it was, and a notice says why", async () => {
    backend(connected([GEMMA]));
    mockCommand("changeServerPostProcessingSetting", async () =>
      err("the settings file can't be written"),
    );
    await renderRow();
    await choose(WHO, onServer(GEMMA_NAME));
    expect(whoWrites()).toEqual([{ kind: "model", id: GEMMA }]);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(raisedNotices().join("\n")).toContain(
      "the settings file can't be written",
    );
  });
});

describe("Post-Processing on the Server: what is stored stays chosen", () => {
  test("a stored model the server doesn't offer right now stays chosen and says so", async () => {
    backend(connected([GEMMA]));
    await renderRow({ server_post_processing: { kind: "model", id: E4B } });
    expect(chosen(WHO).textContent).toContain(notOffered(E4B_NAME));
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([
      HERE,
      onServer(GEMMA_NAME),
      notOffered(E4B_NAME),
    ]);
    // The choice never changes by itself.
    expect(whoWrites()).toEqual([]);
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(visibleText()).not.toContain(E4B);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a session likewise, whatever the link's state", async () => {
    const without: ServerStatus[] = [
      "connecting",
      "unreachable",
      "unknown_key",
      "too_many_sessions",
      "other_version",
      "invalid_address",
      "not_a_server",
    ];
    for (const status of without) {
      backend(state(status));
      const { unmount } = await renderRow(MODEL);
      expect(chosen(WHO).textContent).toContain(notOffered(GEMMA_NAME));
      expect(theLine()).toBe(`${NO_SESSION} ${MODEL_NOTE}`);
      await press(chosen(WHO));
      expect(offered(WHO)).toEqual([HERE, notOffered(GEMMA_NAME)]);
      expect(chosen(FALLBACK).disabled).toBe(false);
      expect(whoWrites()).toEqual([]);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("stored handing on stays chosen where the server hands nothing on, and says so", async () => {
    backend(connected([GEMMA]));
    await renderRow({ server_post_processing: { kind: "forward" } });
    expect(chosen(WHO).textContent).toContain(FORWARD_NOT_OFFERED);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([
      HERE,
      onServer(GEMMA_NAME),
      FORWARD_NOT_OFFERED,
    ]);
    expect(whoWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("once the server offers it again, the stored choice reads as offered", async () => {
    const app = backend(state("unreachable"));
    await renderRow(MODEL, 20);
    expect(chosen(WHO).textContent).toContain(notOffered(GEMMA_NAME));
    app.says(connected([GEMMA]));
    await waitFor(() =>
      expect(chosen(WHO).textContent).not.toContain("not offered"),
    );
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(whoWrites()).toEqual([]);
  });
});

describe("Post-Processing on the Server: the way back", () => {
  test("choosing the profile's provider sends “profile_provider”, and back “keep_text”", async () => {
    backend(connected([GEMMA]));
    await renderRow(MODEL);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    await press(chosen(FALLBACK));
    expect(offered(FALLBACK)).toEqual([KEEP_TEXT, PROFILE_PROVIDER]);
    await press(entry(FALLBACK, PROFILE_PROVIDER));
    expect(fallbackWrites()).toEqual(["profile_provider"]);
    expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);

    await choose(FALLBACK, KEEP_TEXT);
    expect(fallbackWrites()).toEqual(["profile_provider", "keep_text"]);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    // The other setting stays as it was.
    expect(whoWrites()).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("while the profile's provider is the way back, the row doesn't say that no other provider gets the dictation", async () => {
    backend(connected([GEMMA]));
    await renderRow({
      ...MODEL,
      server_post_processing_fallback: "profile_provider",
    });
    expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
    expect(theLine()).toBe(offersModels(GEMMA_NAME));

    await choose(FALLBACK, KEEP_TEXT);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
  });

  test("a stored way back shows while it can't be chosen", async () => {
    backend(connected([GEMMA]));
    await renderRow({ server_post_processing_fallback: "profile_provider" });
    expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(fallbackWrites()).toEqual([]);
  });
});

describe("Post-Processing on the Server: what the row says", () => {
  test("without a server set, it says so, and nothing of what would go where", async () => {
    backend(state("off"));
    const asItComes = await renderRow();
    expect(theLine()).toBe(NO_SERVER);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE]);
    expect(rawTextIn()).toEqual([]);
    asItComes.unmount();

    // What was chosen for a server stays chosen without one.
    backend(state("off"));
    await renderRow(MODEL);
    expect(theLine()).toBe(NO_SERVER);
    expect(chosen(WHO).textContent).toContain(notOffered(GEMMA_NAME));
    expect(whoWrites()).toEqual([]);
  });

  test("without a session, it says so", async () => {
    backend(state("unreachable"));
    await renderRow();
    expect(theLine()).toBe(NO_SESSION);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE]);
    expect(rawTextIn()).toEqual([]);
  });

  test("with a server that post-processes nothing, it says so", async () => {
    backend(connected([]));
    await renderRow();
    expect(theLine()).toBe(OFFERS_NOTHING);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE]);
    expect(rawTextIn()).toEqual([]);
  });

  test("after a save the row asks at once what holds now", async () => {
    backend(connected([GEMMA]));
    await renderRow();
    const before = asked();
    await choose(WHO, onServer(GEMMA_NAME));
    expect(asked()).toBeGreaterThan(before);
    const then = asked();
    await choose(FALLBACK, PROFILE_PROVIDER);
    expect(asked()).toBeGreaterThan(then);
  });

  test("the offer comes and goes with the link: the row asks again and again while it shows", async () => {
    const app = backend(state("connecting"));
    const { unmount } = await renderRow({}, 20);
    expect(theLine()).toBe(NO_SESSION);
    const first = asked();
    await waitFor(() => expect(asked()).toBeGreaterThan(first + 2));

    app.says(connected([GEMMA], ["openai"]));
    await waitFor(() =>
      expect(theLine()).toBe(
        `${offersModels(GEMMA_NAME)} ${offersForwards("OpenAI")}`,
      ),
    );

    app.says(connected([]));
    await waitFor(() => expect(theLine()).toBe(OFFERS_NOTHING));

    // Gone from the screen: nothing left to ask for.
    unmount();
    const gone = asked();
    await aWhile();
    expect(asked()).toBe(gone);
  });

  test("without an answer the row shows its choices and no line", async () => {
    mockCommand("getServerState", async () => {
      throw new Error("no such command");
    });
    answerLocalModels([localModel(), e4bModel()]);
    await renderRow(MODEL);
    await settle();
    expect(theLine()).toBeNull();
    // What the server offers isn't known: the stored model reads as it is.
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(WHO).textContent).not.toContain("not offered");
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    backend(connected([GEMMA], ["openai", "anthropic"]));
    const offering = await renderRow(MODEL);
    const title = "Nachbearbeitung auf dem Server";
    const who = "Nachbearbeitet von";
    const fallback = "Wenn der Server nicht nachbearbeitet";
    expect(visibleText(theRow(title))).toContain(title);
    expect(chosen(who).textContent).toContain(`${GEMMA_NAME} auf dem Server`);
    expect(chosen(fallback).textContent).toContain(
      "Text einfügen, wie er diktiert wurde",
    );
    expect(theLine(title)).toBe(
      `Der Server bearbeitet nach mit: ${GEMMA_NAME}. Der Server reicht weiter an: OpenAI, Anthropic. Das Diktat geht an den Server; kein anderer Anbieter bekommt es.`,
    );
    await press(chosen(who));
    expect(offered(who)).toEqual([
      "Im Profil eingestellter Anbieter, von diesem Computer",
      `${GEMMA_NAME} auf dem Server`,
      "Im Profil eingestellter Anbieter, über den Server",
    ]);
    await press(chosen(who));
    await press(chosen(fallback));
    expect(offered(fallback)).toEqual([
      "Text einfügen, wie er diktiert wurde",
      "Im Profil eingestellten Anbieter verwenden, mit Warnung",
    ]);
    expect(rawTextIn()).toEqual([]);
    offering.unmount();

    backend(connected([], ["openai"]));
    const forwarding = await renderRow({
      server_post_processing: { kind: "forward" },
    });
    expect(theLine(title)).toBe(
      "Der Server reicht weiter an: OpenAI. Das Diktat und der API-Schlüssel des Profils gehen an den Server, der den Anbieter fragt.",
    );
    forwarding.unmount();

    backend(state("unreachable"));
    const unreachable = await renderRow({
      server_post_processing: { kind: "model", id: E4B },
      server_post_processing_fallback: "profile_provider",
    });
    expect(chosen(who).textContent).toContain(
      `${E4B_NAME} auf dem Server (gerade nicht im Angebot)`,
    );
    expect(theLine(title)).toBe("Gerade besteht keine Sitzung mit dem Server.");
    expect(rawTextIn()).toEqual([]);
    unreachable.unmount();

    backend(state("off"));
    const off = await renderRow({
      server_post_processing: { kind: "forward" },
    });
    expect(chosen(who).textContent).toContain(
      "Im Profil eingestellter Anbieter, über den Server (gerade nicht im Angebot)",
    );
    expect(theLine(title)).toBe("Es ist kein DanyWhere Server eingetragen.");
    off.unmount();

    backend(connected([]));
    await renderRow();
    expect(theLine(title)).toBe("Der Server bietet keine Nachbearbeitung an.");
    expect(rawTextIn()).toEqual([]);
  });

  test("where a sentence ends with an ideographic full stop, the next one follows without a space", async () => {
    await switchTestLanguage("zh");
    backend(connected([GEMMA], ["openai"]));
    await renderRow(MODEL);
    expect(chosen("后处理方").textContent).toContain(
      `服务器上的 ${GEMMA_NAME}`,
    );
    expect(theLine("在服务器上后处理")).toBe(
      `服务器用以下模型后处理：${GEMMA_NAME}。服务器可转交给：OpenAI。听写内容会发送到服务器；其他提供商不会收到。`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  // The server's own row went to the page Server of the application
  // settings; this row stays on the Debug page, where that one stood.
  test("is a row of the Debug page, its description behind the info button", async () => {
    backend(state("off"));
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
    const before = page.indexOf("Rust Worker for Speech Models");
    const row = page.indexOf(TITLE);
    const next = page.indexOf("Keep Mic Open Between Transcriptions");
    expect(before).toBeGreaterThan(-1);
    expect(row).toBeGreaterThan(before);
    expect(next).toBeGreaterThan(row);
    expect(page).not.toContain("DanyWhere Server");
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(theLine()).toBe(NO_SERVER);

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

// The warning that follows the way back (`ServerDidNotPostProcess`) names
// the provider as the row's second choice does.
describe("Post-Processing on the Server: the warning's words", () => {
  test("its explanation says “the provider set in the profile”", async () => {
    expect(i18n.t("errors.serverDidNotPostProcess")).toBe(
      "The DanyWhere server didn't answer or couldn't do it, so the provider set in the profile post-processed from this computer instead.",
    );
    // Its title doesn't name the provider, and stays.
    expect(i18n.t("errors.serverDidNotPostProcessTitle")).toBe(
      "Server Didn't Post-Process",
    );
    await switchTestLanguage("de");
    expect(i18n.t("errors.serverDidNotPostProcess")).toBe(
      "Der DanyWhere Server hat nicht geantwortet oder konnte es nicht, darum hat der im Profil eingestellte Anbieter von diesem Computer aus nachbearbeitet.",
    );
    expect(i18n.t("errors.serverDidNotPostProcessTitle")).toBe(
      "Server hat nicht nachbearbeitet",
    );
    // The profile's API key keeps its name.
    expect(
      i18n.t("settings.advanced.serverPostProcessing.forwardNote"),
    ).toContain("der API-Schlüssel des Profils");
  });
});
