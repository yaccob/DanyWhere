// DanyWhere: the group "Post-Processing on the Server" of the page Server of
// the application settings, after what the server offers and before the
// speech models (sidecar
// qa/2026-12-08_1522_auftrag-server-zweig-drei-kleine-schritte.md; a row of
// the Debug page until then). While a server is in use, a DanyWhere server
// or a Sharplight server, two settings of the application say who
// post-processes a dictation: the
// provider set in each profile from this computer, as it comes; a model of
// the server's own; or the provider set in the profile, asked by the server
// with the profile's key. And what follows when the server was to and
// didn't: the text as dictated, as it comes, or the provider set in the
// profile from this computer. What the server offers comes and goes with the
// link to it: the page asks the backend where the link stands and hands the
// group what it said, so the group asks nothing itself, and has the page ask
// at once when it stored a choice. What is stored stays chosen whatever the
// server offers. Without a server in use the group stays, its choices
// locked, and what is stored stays readable; while no address is stored at
// all, it says that no server is set (the user's answers of 2026-12-08 to
// the points the group's move left with him).
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import i18n from "i18next";
import type {
  PostProcessProvider,
  Recipient,
  ServerFallback,
  ServerPostProcessing as Setting,
  ServerState,
  ServerStatus,
} from "@/bindings";
import { ServerSettings } from "./application/ServerSettings";
import { ServerPostProcessing, type ServerUse } from "./ServerPostProcessing";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import {
  answerLocalModels,
  e4bModel,
  localModel,
} from "@/test/postProcessSetupFixtures";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

// The provider a profile's post-processing asks reads "the provider set in
// the profile" in these texts, in German "Im Profil eingestellter Anbieter"
// (user, 2026-12-08), no longer "the profile's provider".
const TITLE = "Post-Processing on the Server";
// Its first sentence said "while a DanyWhere server is set" until
// 2026-12-08. With the switch "Use Server" off a server is set and not in
// use, so it names the condition now, in the user's words. Since a
// Sharplight server post-processes too, it names no kind of server.
const ABOUT =
  "Who post-processes a dictation when a server is in use. As it comes, the provider set in each profile does, from this computer.";
const ABOUT_DE =
  "Wer ein Diktat nachbearbeitet, wenn ein Server verwendet wird. Ab Werk macht das der im Profil eingestellte Anbieter, von diesem Computer aus.";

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

// The group's own sentence for "no server". It says it only while no
// address is stored: there it is true, and the page says nothing else of a
// server. With an address stored and the switch "Use Server" off it would be
// wrong, and the page says "Off. This computer transcribes." right above.
// It names no kind of server, since both kinds post-process; nor does the
// sentence for a server that doesn't answer, since a Sharplight server has
// no session.
const NO_SERVER = "No server is set.";
const NO_SERVER_DE = "Es ist kein Server eingetragen.";
const NO_SERVER_KEY = "settings.advanced.serverPostProcessing.noServer";
const NO_SESSION = "No connection to the server right now.";
// What the group said of a Sharplight server until it post-processed too.
const SHARPLIGHT_LOCKED_KEY =
  "settings.advanced.serverPostProcessing.sharplight";
const SHARPLIGHT_LOCKED =
  "A Sharplight server doesn't post-process for DanyWhere yet";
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
/** Its short name made readable: no model shows as its bare alias (253 a). */
const UNKNOWN_NAME = "Studio Own Llm 2";
/** DanyWhere's server's model as it comes, which the app doesn't run. */
const GEMMA_26B = "gemma-4-26b-a4b";
const GEMMA_26B_NAME = "Gemma 4 26B";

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
  speech_models: null,
  reason: null,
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

interface Stored {
  server_post_processing?: Setting;
  server_post_processing_fallback?: ServerFallback;
}

const MODEL: Stored = { server_post_processing: { kind: "model", id: GEMMA } };

/**
 * The group alone, as the page Server shows it: handed `shown`, what the
 * backend said of the link when the page asked (null without an answer),
 * and what the settings say of a server (`server`: one in use, one stored
 * and switched off, or none stored), with the application's settings `app`.
 * The app knows two models of its own by name.
 */
const renderGroup = async (
  shown: ServerState | null,
  app: Stored = {},
  server: ServerUse = "in_use",
) => {
  answerLocalModels([localModel(), e4bModel()]);
  let saves = 0;
  const group = (now: ServerState | null, use: ServerUse) => (
    <ServerPostProcessing
      state={now}
      server={use}
      onStored={() => {
        saves += 1;
      }}
    />
  );
  const page = await renderPage(group(shown, server), {
    settings: settingsWith({
      defaults: { post_process_providers: PROVIDERS },
      app,
    }),
  });
  return {
    unmount: page.unmount,
    /** How often the group had the page ask again where the link stands. */
    stored: () => saves,
    /** The page's next answer reaches the group. */
    hands: async (next: ServerState | null, use = server) => {
      await act(async () => {
        page.rerender(group(next, use));
      });
      await settle();
    },
  };
};

/** One of the group's two choices, by its label. */
const choice = (label: string) => screen.getByRole("group", { name: label });

/** What the group says right above its two choices; null while it says
 * nothing. */
const theLine = (who = WHO) =>
  choice(who).parentElement?.previousElementSibling?.textContent ?? null;

/** A choice's field, which shows what is chosen. */
const chosen = (label: string) =>
  within(choice(label)).getByRole("combobox") as HTMLButtonElement;

/** The entries of a choice's open list; none while it is closed. */
const entries = (label: string) =>
  within(choice(label)).queryAllByRole("option");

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

/** How often the backend was asked where the link to the server stands. */
const asked = () => callsOf("getServerState").length;

/** The writes of the two settings, as the values sent. */
const whoWrites = () =>
  callsOf("changeServerPostProcessingSetting").map(([value]) => value);
const fallbackWrites = () =>
  callsOf("changeServerPostProcessingFallbackSetting").map(([value]) => value);

/** Time enough for several rechecks of a group that asked every 20 ms, did
 * it ask at all. */
const aWhile = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 120));
  });

describe("Post-Processing on the Server: who post-processes", () => {
  test("both choices are named by their labels for a screen reader", async () => {
    await renderGroup(connected([GEMMA]));
    expectSame(screen.getByRole("combobox", { name: WHO }), chosen(WHO));
    expectSame(
      screen.getByRole("combobox", { name: FALLBACK }),
      chosen(FALLBACK),
    );
  });

  test("as it comes, the provider set in the profile does from this computer, and the way back can't be chosen", async () => {
    const group = await renderGroup(connected([GEMMA]));
    expect(screen.getByRole("heading", { name: TITLE })).toBeTruthy();
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    expect(chosen(FALLBACK).disabled).toBe(true);
    // A disabled choice doesn't open.
    await press(chosen(FALLBACK));
    expect(offered(FALLBACK)).toEqual([]);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    expect(group.stored()).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("a model the server offers can be chosen, and the click sends its id", async () => {
    await renderGroup(connected([GEMMA]));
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
    // Now the way back can be chosen, and the group says what goes where.
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("every model the server offers is an entry, by its name; one the app doesn't know by its short name made readable", async () => {
    await renderGroup(connected([GEMMA, E4B, GEMMA_26B, UNKNOWN]));
    expect(theLine()).toBe(
      offersModels(
        `${GEMMA_NAME}, ${E4B_NAME}, ${GEMMA_26B_NAME}, ${UNKNOWN_NAME}`,
      ),
    );
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([
      HERE,
      onServer(GEMMA_NAME),
      onServer(E4B_NAME),
      onServer(GEMMA_26B_NAME),
      onServer(UNKNOWN_NAME),
    ]);
    expect(visibleText()).not.toContain(GEMMA_26B);
    await press(entry(WHO, onServer(E4B_NAME)));
    expect(whoWrites()).toEqual([{ kind: "model", id: E4B }]);
    expect(rawTextIn()).toEqual([]);
  });

  test("handing on is offered only where the server hands on, sends “forward”, and the group then says the API key goes along", async () => {
    const models = await renderGroup(connected([GEMMA]));
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME)]);
    models.unmount();

    await renderGroup(connected([], ["openai", "anthropic"]));
    expect(theLine()).toBe(offersForwards("“OpenAI”, “Anthropic”"));
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, FORWARD]);
    await press(entry(WHO, FORWARD));
    expect(whoWrites()).toEqual([{ kind: "forward" }]);
    expect(chosen(WHO).textContent).toContain(FORWARD);
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(
      `${offersForwards("“OpenAI”, “Anthropic”")} ${FORWARD_NOTE}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a server with models and providers offers both, and a provider the app doesn't know by the server's id", async () => {
    await renderGroup(connected([GEMMA], ["anthropic", UNKNOWN_PROVIDER]));
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards(`“Anthropic”, “${UNKNOWN_PROVIDER}”`)}`,
    );
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME), FORWARD]);
    expect(rawTextIn()).toEqual([]);
  });

  test("back to this computer sends “off”, and the way back can't be chosen any more", async () => {
    await renderGroup(connected([GEMMA]), MODEL);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    await choose(WHO, HERE);
    expect(whoWrites()).toEqual([{ kind: "off" }]);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(theLine()).toBe(offersModels(GEMMA_NAME));
  });

  test("taking the entry that is chosen already writes nothing", async () => {
    const group = await renderGroup(connected([GEMMA]), MODEL);
    await choose(WHO, onServer(GEMMA_NAME));
    await choose(FALLBACK, KEEP_TEXT);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    // Nothing was saved, so there is nothing new for the page to ask for.
    expect(group.stored()).toBe(0);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
  });

  test("a choice the backend refuses goes back to what it was, and a notice says why", async () => {
    mockCommand("changeServerPostProcessingSetting", async () =>
      err("the settings file can't be written"),
    );
    await renderGroup(connected([GEMMA]));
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
    await renderGroup(connected([GEMMA]), {
      server_post_processing: { kind: "model", id: E4B },
    });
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
      const { unmount } = await renderGroup(state(status), MODEL);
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
    await renderGroup(connected([GEMMA]), {
      server_post_processing: { kind: "forward" },
    });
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
    const group = await renderGroup(state("unreachable"), MODEL);
    expect(chosen(WHO).textContent).toContain(notOffered(GEMMA_NAME));
    await group.hands(connected([GEMMA]));
    expect(chosen(WHO).textContent).not.toContain("not offered");
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(whoWrites()).toEqual([]);
  });
});

describe("Post-Processing on the Server: the way back", () => {
  test("choosing the provider set in the profile sends “profile_provider”, and back “keep_text”", async () => {
    await renderGroup(connected([GEMMA]), MODEL);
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

  test("while the provider set in the profile is the way back, the group doesn't say that no other provider gets the dictation", async () => {
    await renderGroup(connected([GEMMA]), {
      ...MODEL,
      server_post_processing_fallback: "profile_provider",
    });
    expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
    expect(theLine()).toBe(offersModels(GEMMA_NAME));

    await choose(FALLBACK, KEEP_TEXT);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
  });

  test("a stored way back shows while it can't be chosen", async () => {
    await renderGroup(connected([GEMMA]), {
      server_post_processing_fallback: "profile_provider",
    });
    expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(fallbackWrites()).toEqual([]);
  });
});

describe("Post-Processing on the Server: what the group says", () => {
  test("without a session, it says so", async () => {
    await renderGroup(state("unreachable"));
    expect(theLine()).toBe(NO_SESSION);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE]);
    expect(rawTextIn()).toEqual([]);
  });

  test("with a server that post-processes nothing, it says so", async () => {
    await renderGroup(connected([]));
    expect(theLine()).toBe(OFFERS_NOTHING);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE]);
    expect(rawTextIn()).toEqual([]);
  });

  test("it says what the page hands it, and asks the backend nothing itself", async () => {
    const group = await renderGroup(state("connecting"));
    expect(theLine()).toBe(NO_SESSION);

    await group.hands(connected([GEMMA], ["openai"]));
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards("“OpenAI”")}`,
    );
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME), FORWARD]);
    await press(chosen(WHO));

    await group.hands(connected([]));
    expect(theLine()).toBe(OFFERS_NOTHING);

    // Where the link stands is the page's one question, every two seconds:
    // the group never asks it, however long it shows.
    await aWhile();
    expect(asked()).toBe(0);
    expect(group.stored()).toBe(0);
  });

  test("after a save it has the page ask at once what holds now", async () => {
    const group = await renderGroup(connected([GEMMA]));
    await choose(WHO, onServer(GEMMA_NAME));
    expect(whoWrites()).toEqual([{ kind: "model", id: GEMMA }]);
    expect(group.stored()).toBe(1);
    await choose(FALLBACK, PROFILE_PROVIDER);
    expect(fallbackWrites()).toEqual(["profile_provider"]);
    expect(group.stored()).toBe(2);
    // The question itself stays the page's.
    expect(asked()).toBe(0);
  });

  test("without an answer the group shows its choices and no line", async () => {
    await renderGroup(null, MODEL);
    expect(theLine()).toBeNull();
    // What the server offers isn't known: the stored model reads as it is.
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(WHO).textContent).not.toContain("not offered");
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    expect(rawTextIn()).toEqual([]);
  });

  test("its description is behind the info button beside its title", async () => {
    await renderGroup(connected([GEMMA]));
    expect(visibleText()).not.toContain(ABOUT);
    const info = screen.getByRole("button", {
      name: `More information ${TITLE}`,
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn()).toEqual([]);
  });

  test("its description names the condition, a server in use, in the user's English and German words", async () => {
    const key = "settings.advanced.serverPostProcessing.description";
    expect(i18n.t(key)).toBe(ABOUT);
    await switchTestLanguage("de");
    expect(i18n.t(key)).toBe(ABOUT_DE);

    // And that is what the info button shows.
    await renderGroup(connected([GEMMA]));
    const info = screen.getByRole("button", {
      name: `${i18n.t("common.moreInformation")} ${i18n.t(
        "settings.advanced.serverPostProcessing.title",
      )}`,
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT_DE);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const title = "Nachbearbeitung auf dem Server";
    const who = "Nachbearbeitet von";
    const fallback = "Wenn der Server nicht nachbearbeitet";
    const offering = await renderGroup(
      connected([GEMMA], ["openai", "anthropic"]),
      MODEL,
    );
    expect(screen.getByRole("heading", { name: title })).toBeTruthy();
    expect(chosen(who).textContent).toContain(`${GEMMA_NAME} auf dem Server`);
    expect(chosen(fallback).textContent).toContain(
      "Text einfügen, wie er diktiert wurde",
    );
    expect(theLine(who)).toBe(
      `Der Server bearbeitet nach mit: ${GEMMA_NAME}. Der Server reicht weiter an: „OpenAI“, „Anthropic“. Das Diktat geht an den Server; kein anderer Anbieter bekommt es.`,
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

    const forwarding = await renderGroup(connected([], ["openai"]), {
      server_post_processing: { kind: "forward" },
    });
    expect(theLine(who)).toBe(
      "Der Server reicht weiter an: „OpenAI“. Das Diktat und der API-Schlüssel des Profils gehen an den Server, der den Anbieter fragt.",
    );
    forwarding.unmount();

    const unreachable = await renderGroup(state("unreachable"), {
      server_post_processing: { kind: "model", id: E4B },
      server_post_processing_fallback: "profile_provider",
    });
    expect(chosen(who).textContent).toContain(
      `${E4B_NAME} auf dem Server (gerade nicht im Angebot)`,
    );
    expect(theLine(who)).toBe("Gerade besteht keine Verbindung zum Server.");
    expect(rawTextIn()).toEqual([]);
    unreachable.unmount();

    const nothing = await renderGroup(connected([]));
    expect(theLine(who)).toBe("Der Server bietet keine Nachbearbeitung an.");
    expect(rawTextIn()).toEqual([]);
    nothing.unmount();

    // A server stored and switched off: locked, readable, and no sentence
    // of its own.
    const off = await renderGroup(
      state("off"),
      { server_post_processing: { kind: "forward" } },
      "off",
    );
    expect(screen.getByRole("heading", { name: title })).toBeTruthy();
    expect(chosen(who).disabled).toBe(true);
    expect(chosen(who).textContent).toContain(
      "Im Profil eingestellter Anbieter, über den Server",
    );
    expect(chosen(who).textContent).not.toContain("gerade nicht im Angebot");
    expect(chosen(fallback).disabled).toBe(true);
    expect(theLine(who)).toBeNull();
    expect(visibleText()).not.toContain(NO_SERVER_DE);
    expect(rawTextIn()).toEqual([]);
    off.unmount();

    // No address stored: locked likewise, and it says that no server is set.
    await renderGroup(
      state("off"),
      { server_post_processing: { kind: "forward" } },
      "none",
    );
    expect(chosen(who).disabled).toBe(true);
    expect(chosen(who).textContent).toContain(
      "Im Profil eingestellter Anbieter, über den Server",
    );
    expect(chosen(who).textContent).not.toContain("gerade nicht im Angebot");
    expect(chosen(fallback).disabled).toBe(true);
    expect(theLine(who)).toBe(NO_SERVER_DE);
    expect(rawTextIn()).toEqual([]);
  });

  test("where a sentence ends with an ideographic full stop, the next one follows without a space", async () => {
    await switchTestLanguage("zh");
    await renderGroup(connected([GEMMA], ["openai"]), MODEL);
    expect(
      screen.getByRole("heading", { name: "在服务器上后处理" }),
    ).toBeTruthy();
    expect(chosen("后处理方").textContent).toContain(
      `服务器上的 ${GEMMA_NAME}`,
    );
    expect(theLine("后处理方")).toBe(
      `服务器用以下模型后处理：${GEMMA_NAME}。服务器可转交给：“OpenAI”。听写内容会发送到服务器；其他提供商不会收到。`,
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// The user's decisions "73: a" and "100: a" (2026-12-08): with the switch
// "Use Server" off or no address stored, no server is in use
// (`speech_server::server_in_use`, `sharplight_server::sharplight_in_use`).
// The group stays on the page, both choices are locked, and what is stored
// stays readable. Its sentence "No server is set." stands only while no
// address is stored, whatever the switch says: there it is true, and the
// page says nothing else of a server. With an address stored and the switch
// off it doesn't: the page says "Off. This computer transcribes." right
// above.
describe("Post-Processing on the Server: handing on held back without encryption", () => {
  // Handing on sends the profile's API key through the server: chosen over
  // wss:// or https://, it is off once the same server's address has no
  // encryption, and the group says why and what brings it back
  // (`danywhere_core::server_post_process_choice::forward_held_back`).
  const HELD_BACK =
    "Handing on to the provider set in the profile is off: it was chosen over an encrypted connection, and the server's address has none now, so the profile's API key would go out unencrypted. Choose it again to hand on all the same, or give the server an encrypted address (wss:// or https://), and it comes back.";
  const HELD_BACK_DE =
    "Die Weitergabe an den im Profil eingestellten Anbieter ist aus: Sie wurde über eine verschlüsselte Verbindung gewählt, und die Adresse des Servers ist jetzt unverschlüsselt, der API-Schlüssel des Profils ginge also unverschlüsselt hinaus. Wähle sie erneut, um trotzdem weiterzugeben, oder gib dem Server eine verschlüsselte Adresse (wss:// oder https://), dann kommt sie zurück.";

  test("the group says why handing on is off, after what the server offers", async () => {
    mockCommand("getForwardHeldBack", async () => true);
    await renderGroup(connected([GEMMA], ["openai"]));
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards("“OpenAI”")} ${HELD_BACK}`,
    );
    expect(callsOf("getForwardHeldBack").length > 0).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a session too", async () => {
    mockCommand("getForwardHeldBack", async () => true);
    await renderGroup(state("unreachable"));
    expect(theLine()).toBe(`${NO_SESSION} ${HELD_BACK}`);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    mockCommand("getForwardHeldBack", async () => true);
    await renderGroup(state("unreachable"));
    expect(theLine("Nachbearbeitet von")?.endsWith(HELD_BACK_DE)).toBe(true);
  });

  test("nothing of it where it isn't held back", async () => {
    await renderGroup(connected([GEMMA], ["openai"]));
    expect(theLine()?.includes("encrypted")).toBe(false);
  });

  test("nothing of it without a server in use", async () => {
    mockCommand("getForwardHeldBack", async () => true);
    await renderGroup(connected([GEMMA], ["openai"]), {}, "off");
    expect(visibleText().includes("encrypted")).toBe(false);
  });
});

describe("Post-Processing on the Server: without a server in use", () => {
  test("with no address stored, both choices are locked and read what holds, and the group says that no server is set", async () => {
    await renderGroup(state("off"), {}, "none");
    expect(screen.getByRole("heading", { name: TITLE })).toBeTruthy();
    expect(chosen(WHO).disabled).toBe(true);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    // Where the line on the server's offer stands otherwise.
    expect(theLine()).toBe(NO_SERVER);
    // A locked choice doesn't open.
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([]);
    await press(chosen(FALLBACK));
    expect(offered(FALLBACK)).toEqual([]);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("with a server stored and switched off, both choices are locked likewise, and the group says nothing", async () => {
    await renderGroup(state("off"), {}, "off");
    expect(screen.getByRole("heading", { name: TITLE })).toBeTruthy();
    expect(chosen(WHO).disabled).toBe(true);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(chosen(FALLBACK).textContent).toContain(KEEP_TEXT);
    // A server is set, so the sentence would be wrong.
    expect(theLine()).toBeNull();
    expect(visibleText()).not.toContain(NO_SERVER);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([]);
    await press(chosen(FALLBACK));
    expect(offered(FALLBACK)).toEqual([]);
    expect(whoWrites()).toEqual([]);
    expect(fallbackWrites()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("what was chosen for a server stays chosen and readable, as it is stored", async () => {
    const cases: [ServerUse, string | null][] = [
      ["off", null],
      ["none", NO_SERVER],
    ];
    for (const [server, line] of cases) {
      const model = await renderGroup(
        state("off"),
        { ...MODEL, server_post_processing_fallback: "profile_provider" },
        server,
      );
      expect(chosen(WHO).disabled).toBe(true);
      expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
      // No server is asked, so nothing says what one offers.
      expect(chosen(WHO).textContent).not.toContain("not offered");
      expect(chosen(FALLBACK).disabled).toBe(true);
      expect(chosen(FALLBACK).textContent).toContain(PROFILE_PROVIDER);
      // Nothing of what would go where, either.
      expect(theLine()).toBe(line);
      expect(visibleText()).not.toContain(GEMMA);
      expect(whoWrites()).toEqual([]);
      expect(fallbackWrites()).toEqual([]);
      expect(rawTextIn()).toEqual([]);
      model.unmount();

      const forward = await renderGroup(
        state("off"),
        { server_post_processing: { kind: "forward" } },
        server,
      );
      expect(chosen(WHO).disabled).toBe(true);
      expect(chosen(WHO).textContent).toContain(FORWARD);
      expect(chosen(WHO).textContent).not.toContain("not offered");
      expect(chosen(FALLBACK).disabled).toBe(true);
      expect(theLine()).toBe(line);
      expect(whoWrites()).toEqual([]);
      forward.unmount();
    }
  });

  test("the lock and the sentence follow the settings at once, whatever the backend said last", async () => {
    // The switch went off a moment ago; the last answer still names a
    // session.
    const group = await renderGroup(connected([GEMMA], ["openai"]), MODEL);
    expect(chosen(WHO).disabled).toBe(false);
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards("“OpenAI”")} ${MODEL_NOTE}`,
    );

    await group.hands(connected([GEMMA], ["openai"]), "off");
    expect(chosen(WHO).disabled).toBe(true);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(theLine()).toBeNull();

    // The address emptied: the sentence, and nothing of the last answer.
    await group.hands(connected([GEMMA], ["openai"]), "none");
    expect(chosen(WHO).disabled).toBe(true);
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(theLine()).toBe(NO_SERVER);

    // In use again: unlocked, and it says what the server offers.
    await group.hands(connected([GEMMA], ["openai"]), "in_use");
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} ${offersForwards("“OpenAI”")} ${MODEL_NOTE}`,
    );
    expect(whoWrites()).toEqual([]);
  });

  test("a server just switched on, of which the backend still says “off”, is in use: the choices are open, and nothing is known of an offer", async () => {
    await renderGroup(state("off"), MODEL, "in_use");
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(WHO).textContent).not.toContain("not offered");
    expect(theLine()).toBeNull();
    expect(visibleText()).not.toContain(NO_SERVER);
  });

  test("with a server in use the group never says that none is set, whatever the backend says of the link", async () => {
    const said: (ServerState | null)[] = [
      connected([GEMMA], ["openai"]),
      connected([]),
      state("connecting"),
      state("unreachable"),
      state("unknown_key"),
      state("invalid_address"),
      state("off"),
      null,
    ];
    for (const shown of said) {
      const { unmount } = await renderGroup(shown, MODEL, "in_use");
      expect(chosen(WHO).disabled).toBe(false);
      expect(visibleText()).not.toContain(NO_SERVER);
      unmount();
    }
  });

  test("the sentence “No server is set.” names no kind of server, and the sentence that locked the group for a Sharplight server is gone", async () => {
    expect(i18n.exists(NO_SERVER_KEY)).toBe(true);
    expect(i18n.t(NO_SERVER_KEY)).toBe(NO_SERVER);
    expect(i18n.exists(SHARPLIGHT_LOCKED_KEY)).toBe(false);
    // The group's other texts stay under the key they had.
    expect(i18n.t("settings.advanced.serverPostProcessing.title")).toBe(TITLE);
    expect(i18n.t("settings.advanced.serverPostProcessing.noSession")).toBe(
      NO_SESSION,
    );
    await switchTestLanguage("de");
    expect(i18n.t(NO_SERVER_KEY)).toBe(NO_SERVER_DE);
    expect(i18n.exists(SHARPLIGHT_LOCKED_KEY)).toBe(false);
  });
});

// The page Server asks the backend where the link stands and hands the group
// what it said (the user's decision "72: a": a group of its own after "What
// It Offers" and before "Your Speech Models").
describe("Post-Processing on the Server: on the page Server", () => {
  test("is a group of the page, after what the server offers and before the speech models, its description behind the info button", async () => {
    answerLocalModels([localModel(), e4bModel()]);
    mockCommand("getServerState", async () => connected([GEMMA]));
    mockCommand("getServerModels", async () => [
      {
        model: "my-finetune.gguf",
        place: "not_asked",
        defaults: true,
        profiles: [],
      },
    ]);
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );
    await renderPage(<ServerSettings />, {
      settings: settingsWith({
        defaults: { post_process_providers: PROVIDERS },
        app: {
          server_address: "wss://studio.example:8443",
          server_access_key: "dw-3f9a1c77e2b04d58",
        },
      }),
    });
    const page = visibleText();
    const offers = page.indexOf("What It Offers");
    const group = page.indexOf(TITLE);
    const models = page.indexOf("Your Speech Models");
    expect(offers).toBeGreaterThan(-1);
    expect(group).toBeGreaterThan(offers);
    expect(models).toBeGreaterThan(group);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(FALLBACK).disabled).toBe(true);
    // What the page asked is what the group says.
    expect(theLine()).toBe(offersModels(GEMMA_NAME));

    // Its description, behind the info button beside its title, says what
    // it does.
    const heading = screen.getByRole("heading", { name: TITLE });
    const info = within(heading.parentElement as HTMLElement).getByRole(
      "button",
      { name: `More information ${TITLE}` },
    );
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn()).toEqual([]);
  });
});

// A Sharplight server post-processes as a DanyWhere server with models of
// its own does (sidecar qa/2026-12-11: the core's `server_set` holds for
// `sharplight_server::sharplight_in_use`): the backend says which models it
// offers (its model list), and it hands nothing on. With one in use, at the
// address it comes with and the switch on as it comes, the group is open.
describe("Post-Processing on the Server: with a Sharplight server", () => {
  const FACTORY = "https://api.danywhere.net/v1";
  /** What the backend says of a Sharplight server's link that answers: its
   * host, no build, the models it post-processes with, and no provider it
   * hands on to. */
  const sharplight = (models: string[]): ServerState =>
    state("connected", {
      server: "api.danywhere.net",
      version: "",
      live_models: ["nemotron-3.5-asr-streaming-0.6b"],
      text_models: ["parakeet-ultra"],
      post_process_models: models,
      post_process_forwards: [],
    });

  const renderSharplight = async (
    shown: ServerState,
    app: Stored & {
      sharplight_address?: string;
      server_enabled?: boolean;
    } = {},
  ) => {
    answerLocalModels([localModel(), e4bModel()]);
    mockCommand("getServerState", async () => shown);
    mockCommand("getServerModels", async () => []);
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );
    return renderPage(<ServerSettings />, {
      settings: settingsWith({
        defaults: { post_process_providers: PROVIDERS },
        app: { server_kind: "sharplight", sharplight_address: FACTORY, ...app },
      }),
    });
  };

  test("in use as it comes, the group is open, offers the server's models, and nothing to hand on", async () => {
    await renderSharplight(sharplight([GEMMA]));
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(WHO).textContent).toContain(HERE);
    expect(theLine()).toBe(offersModels(GEMMA_NAME));
    expect(visibleText()).not.toContain(SHARPLIGHT_LOCKED);
    await press(chosen(WHO));
    expect(offered(WHO)).toEqual([HERE, onServer(GEMMA_NAME)]);
    expect(offered(WHO)).not.toContain(FORWARD);

    await press(entry(WHO, onServer(GEMMA_NAME)));
    expect(whoWrites()).toEqual([{ kind: "model", id: GEMMA }]);
    // The way back can be chosen now, as with a DanyWhere server.
    expect(chosen(FALLBACK).disabled).toBe(false);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${MODEL_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("a stored handing on reads as not offered, since a Sharplight server hands nothing on", async () => {
    await renderSharplight(sharplight([GEMMA]), {
      server_post_processing: { kind: "forward" },
    });
    expect(chosen(WHO).disabled).toBe(false);
    expect(chosen(WHO).textContent).toContain(FORWARD_NOT_OFFERED);
    expect(theLine()).toBe(`${offersModels(GEMMA_NAME)} ${FORWARD_NOTE}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("switched off, or without its address, the group is locked as for a DanyWhere server", async () => {
    const off = await renderSharplight(state("off"), {
      ...MODEL,
      server_enabled: false,
    });
    expect(chosen(WHO).disabled).toBe(true);
    expect(chosen(WHO).textContent).toContain(onServer(GEMMA_NAME));
    expect(chosen(FALLBACK).disabled).toBe(true);
    expect(theLine()).toBeNull();
    expect(visibleText()).not.toContain(SHARPLIGHT_LOCKED);
    off.unmount();

    await renderSharplight(state("off"), { ...MODEL, sharplight_address: "" });
    expect(chosen(WHO).disabled).toBe(true);
    expect(theLine()).toBe(NO_SERVER);
    expect(visibleText()).not.toContain(SHARPLIGHT_LOCKED);
    expect(rawTextIn()).toEqual([]);
  });
});

// The warning that follows the way back (`ServerDidNotPostProcess`) names
// the provider as the group's second choice does, and "the server" without
// its kind: it follows a Sharplight server too.
describe("Post-Processing on the Server: the warning's words", () => {
  test("its explanation says “the provider set in the profile”, and names no kind of server", async () => {
    expect(i18n.t("errors.serverDidNotPostProcess")).toBe(
      "The server didn't answer or couldn't do it, so the provider set in the profile post-processed from this computer instead.",
    );
    // Its title doesn't name the provider, and stays.
    expect(i18n.t("errors.serverDidNotPostProcessTitle")).toBe(
      "Server Didn't Post-Process",
    );
    await switchTestLanguage("de");
    expect(i18n.t("errors.serverDidNotPostProcess")).toBe(
      "Der Server hat nicht geantwortet oder konnte es nicht, darum hat der im Profil eingestellte Anbieter von diesem Computer aus nachbearbeitet.",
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

// DanyWhere (user, 2026-12-16): one sentence on whom the server passes a
// dictation's text to, and whom this computer sends it to when the server
// didn't (`danywhere_core::words_go::server_post_processing`), with the
// provider's country where it is known.
describe("Post-Processing on the Server: whom the text goes to", () => {
  const OPENAI: Recipient = {
    kind: "provider",
    id: "openai",
    name: "OpenAI",
    seat: { kind: "country", code: "US" },
  };
  const FORWARDS_TO_OPENAI =
    "The dictation and the profile's API key go to the server, which passes the dictation on to “OpenAI” (United States).";

  test("handing on names the provider and its country, in place of the general note", async () => {
    mockCommand("getServerTextHands", async () => ({
      to: { kind: "provider", provider: OPENAI },
      fallback: null,
    }));
    await renderGroup(connected([], ["openai", "anthropic"]), {
      server_post_processing: { kind: "forward" },
    });
    expect(theLine()).toBe(
      `${offersForwards("“OpenAI”, “Anthropic”")} ${FORWARDS_TO_OPENAI}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the way back names whom this computer sends the dictation to", async () => {
    mockCommand("getServerTextHands", async () => ({
      to: { kind: "own_model" },
      fallback: OPENAI,
    }));
    await renderGroup(connected([GEMMA]), {
      ...MODEL,
      server_post_processing_fallback: "profile_provider",
    });
    expect(theLine()).toBe(
      `${offersModels(GEMMA_NAME)} If the server doesn't post-process, this computer sends the dictation to “OpenAI” (United States).`,
    );
  });

  test("a provider only this computer asks: the server passes nothing on", async () => {
    mockCommand("getServerTextHands", async () => ({
      to: {
        kind: "not_handed_on",
        provider: {
          kind: "provider",
          id: "openrouter",
          name: "OpenRouter",
          seat: { kind: "passes_on" },
        },
      },
      fallback: null,
    }));
    await renderGroup(connected([], ["openai"]), {
      server_post_processing: { kind: "forward" },
    });
    expect(theLine()).toBe(
      `${offersForwards("“OpenAI”")} The server passes nothing on: this computer asks “OpenRouter” itself. “OpenRouter” passes them on to other providers.`,
    );
  });

  test("said before the server answered, and asked again after a choice was stored", async () => {
    mockCommand("getServerTextHands", async () => ({
      to: { kind: "provider", provider: OPENAI },
      fallback: null,
    }));
    await renderGroup(null, { server_post_processing: { kind: "forward" } });
    expect(theLine()).toBe(FORWARDS_TO_OPENAI);
    const asked = callsOf("getServerTextHands").length;
    await press(chosen(FALLBACK));
    await press(screen.getByRole("option", { name: PROFILE_PROVIDER }));
    expect(callsOf("getServerTextHands").length).toBeGreaterThan(asked);
  });

  test("another server entered: asked again, DanyWhere's server no longer named", async () => {
    // What the backend says follows the server in use.
    let backend: "service" | "studio" = "service";
    mockCommand("getServerTextHands", async () => ({
      to:
        backend === "service"
          ? {
              kind: "provider",
              provider: OPENAI,
            }
          : { kind: "own_model" },
      fallback: null,
    }));
    mockCommand("getNameCheckServer", async () =>
      backend === "service"
        ? {
            kind: "server",
            server: { kind: "danywhere_service", country: "DE" },
          }
        : null,
    );
    const group = await renderGroup(connected([], ["openai"]), {
      server_post_processing: { kind: "forward" },
    });
    expect(theLine()).toContain("DanyWhere's server (Germany)");
    // The person enters another server: the page's next answer names it.
    backend = "studio";
    await group.hands(
      state("connected", {
        server: "Studio 2",
        version: "0.9.6",
        post_process_models: [GEMMA],
        post_process_forwards: [],
      }),
    );
    await settle();
    expect(theLine()).not.toContain("DanyWhere's server");
  });

  test("asked again when the place of a dictation changes (a sign-in, the link)", async () => {
    mockCommand("getServerTextHands", async () => null);
    await renderGroup(connected([GEMMA]), MODEL);
    const asked = callsOf("getServerTextHands").length;
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: null,
        text_to: [],
        text_fallback: null,
      });
    });
    await settle();
    expect(callsOf("getServerTextHands").length).toBeGreaterThan(asked);
    const checks = callsOf("getNameCheckServer");
    expect(checks[checks.length - 1]).toEqual([null]);
  });

  test("the names' check through the server is said too", async () => {
    mockCommand("getServerTextHands", async () => ({
      to: { kind: "provider", provider: OPENAI },
      fallback: null,
    }));
    mockCommand("getNameCheckServer", async () => ({
      kind: "server_on_to",
      server: { kind: "server", name: "trooper-frankfurt" },
      provider: OPENAI,
    }));
    await renderGroup(null, { server_post_processing: { kind: "forward" } });
    expect(theLine()).toBe(
      `${FORWARDS_TO_OPENAI} For the check of the names from your word lists, your dictations go to trooper-frankfurt, and from there on to “OpenAI” (United States).`,
    );
    expect(callsOf("getNameCheckServer").length).toBeGreaterThan(0);
  });

  test("the names' check through the server whose post-processing is off", async () => {
    mockCommand("getServerTextHands", async () => null);
    mockCommand("getNameCheckServer", async () => ({
      kind: "server",
      server: { kind: "server", name: "trooper-frankfurt" },
    }));
    await renderGroup(null, {});
    expect(theLine()).toBe(
      "For the check of the names from your word lists, your dictations go to trooper-frankfurt.",
    );
  });

  test("in German, the country in German", async () => {
    await switchTestLanguage("de");
    mockCommand("getServerTextHands", async () => ({
      to: { kind: "provider", provider: OPENAI },
      fallback: null,
    }));
    await renderGroup(null, { server_post_processing: { kind: "forward" } });
    expect(theLine("Nachbearbeitet von")).toBe(
      "Das Diktat und der API-Schlüssel des Profils gehen an den Server, der das Diktat an „OpenAI“ (Vereinigte Staaten) weitergibt.",
    );
  });
});
