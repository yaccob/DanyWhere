// DanyWhere: the sentence below the choice of the provider that says where
// a dictation's text goes for post-processing, with the country of the
// company where it can be said (name and country stand in the sentence,
// where there is room for them, not in the overlay). Whom it names is the
// backend's answer (`danywhere_core::words_go::post_process_goes`), the
// country's name the window's language's (`Intl.DisplayNames`).
import { describe, expect, test } from "bun:test";
import { act } from "@testing-library/react";
import type { PostProcessGoes, Recipient, TextTo } from "@/bindings";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { WhereTextGoes } from "./WhereTextGoes";
import i18n from "@/i18n";
import { countryName } from "@/lib/whereTextGoes";

const provider = (
  id: string,
  name: string,
  seat: Extract<Recipient, { kind: "provider" }>["seat"],
): Recipient => ({ kind: "provider", id, name, seat });

/** The backend's answer where the provider `recipient` is asked from
 * here (`null`: it stays on this computer). */
const fromHere = (recipient: Recipient | null): PostProcessGoes => ({
  to: recipient && { kind: "provider", provider: recipient },
  fallback: null,
  not_now: null,
});

const renderFor = async (providerId: string, answer: Recipient | null) => {
  mockCommand("getPostProcessGoes", async () => fromHere(answer));
  return renderPage(<WhereTextGoes providerId={providerId} />);
};

const renderGoes = async (goes: PostProcessGoes) => {
  mockCommand("getPostProcessGoes", async () => goes);
  return renderPage(<WhereTextGoes providerId="openai" />);
};

describe("where the text goes, below the choice of the provider", () => {
  test("a provider with its country", async () => {
    await renderFor(
      "openai",
      provider("openai", "OpenAI", { kind: "country", code: "US" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to “OpenAI”, United States, for post-processing.",
    );
    expect(callsOf("getPostProcessGoes").map(([, id]) => id)).toEqual([
      "openai",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a provider in another country, named alike on every system", async () => {
    await renderFor(
      "zai",
      provider("zai", "Z.AI", { kind: "country", code: "CN" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to “Z.AI”, China, for post-processing.",
    );
  });

  test("a provider that passes them on: no country", async () => {
    await renderFor(
      "openrouter",
      provider("openrouter", "OpenRouter", { kind: "passes_on" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to “OpenRouter” for post-processing. “OpenRouter” passes them on to other providers.",
    );
  });

  test("Amazon Bedrock, whose address is fixed to us-east-1: the USA", async () => {
    await renderFor(
      "bedrock_mantle",
      provider("bedrock_mantle", "AWS Bedrock (Mantle)", {
        kind: "country",
        code: "US",
      }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to “AWS Bedrock (Mantle)”, United States, for post-processing.",
    );
  });

  test("a provider without a country", async () => {
    await renderFor(
      "newcomer",
      provider("newcomer", "Newcomer", { kind: "unknown" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to “Newcomer” for post-processing.",
    );
  });

  test("Custom at an address elsewhere, by its host", async () => {
    await renderFor("custom", {
      kind: "own_address",
      host: "llm.example.org",
      local_network: false,
    });
    expect(visibleText()).toBe(
      "Your dictations go to the server at llm.example.org for post-processing.",
    );
  });

  test("Custom in the local network says so, apart from this computer", async () => {
    await renderFor("custom", {
      kind: "own_address",
      host: "192.168.1.20",
      local_network: true,
    });
    expect(visibleText()).toBe(
      "Your dictations go to the server at 192.168.1.20 in your local network for post-processing.",
    );
  });

  test("a provider on this computer: they stay", async () => {
    await renderFor("local", null);
    expect(visibleText()).toBe(
      "Your dictations stay on this computer for post-processing.",
    );
  });

  test("in German, the country in German", async () => {
    await switchTestLanguage("de");
    await renderFor(
      "anthropic",
      provider("anthropic", "Anthropic", { kind: "country", code: "US" }),
    );
    expect(visibleText()).toBe(
      "Deine Diktate gehen zum Nachbearbeiten an „Anthropic“, Vereinigte Staaten.",
    );
  });

  test("asks again when the provider changes", async () => {
    mockCommand("getPostProcessGoes", async (_scope, id: string) =>
      fromHere(
        id === "custom"
          ? {
              kind: "own_address",
              host: "llm.example.org",
              local_network: false,
            }
          : provider("openai", "OpenAI", { kind: "country", code: "US" }),
      ),
    );
    const { rerender } = await renderPage(
      <WhereTextGoes providerId="openai" />,
    );
    expect(visibleText()).toContain("OpenAI");
    await act(async () => {
      rerender(<WhereTextGoes providerId="custom" />);
    });
    await settle();
    expect(visibleText()).toContain("llm.example.org");
    // And when the address of "Custom" changed.
    await act(async () => {
      rerender(<WhereTextGoes providerId="custom" revision="https://b/v1" />);
    });
    await settle();
    expect(callsOf("getPostProcessGoes").length).toBe(3);
  });

  // ---- Who really gets the text, with what is set now.
  const SERVICE_DOES: PostProcessGoes = {
    to: {
      kind: "server",
      server: { kind: "danywhere_service", country: "DE" },
    },
    fallback: null,
    not_now: null,
  };

  test("the server's own model does it: the server, not the provider on the page", async () => {
    await renderGoes(SERVICE_DOES);
    expect(visibleText()).toBe(
      "DanyWhere's server (Germany) does the post-processing now.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("another server's own model does it, by its name", async () => {
    await renderGoes({
      to: { kind: "server", server: { kind: "server", name: "studio" } },
      fallback: null,
      not_now: null,
    });
    expect(visibleText()).toBe(
      "Your server studio does the post-processing now.",
    );
  });

  test("with the way back on, the provider if the server can't", async () => {
    await renderGoes({
      ...SERVICE_DOES,
      fallback: {
        kind: "provider",
        provider: provider("openai", "OpenAI", { kind: "country", code: "US" }),
      },
    });
    expect(visibleText()).toBe(
      "DanyWhere's server (Germany) does the post-processing now. If it can't: “OpenAI” (United States).",
    );
  });

  test("a server that hands the text on: both", async () => {
    await renderGoes({
      to: {
        kind: "server_on_to",
        server: { kind: "server", name: "trooper-frankfurt" },
        provider: provider("openai", "OpenAI", { kind: "country", code: "US" }),
      },
      fallback: null,
      not_now: null,
    });
    expect(visibleText()).toBe(
      "Your dictations go to your server trooper-frankfurt, which hands them on to “OpenAI” (United States) for post-processing.",
    );
  });

  test("DanyWhere's service handing it on", async () => {
    await renderGoes({
      to: {
        kind: "server_on_to",
        server: { kind: "danywhere_service", country: "DE" },
        provider: provider("openrouter", "OpenRouter", { kind: "passes_on" }),
      },
      fallback: null,
      not_now: null,
    });
    expect(visibleText()).toBe(
      "Your dictations go to DanyWhere's server (Germany), which hands them on to “OpenRouter” for post-processing. “OpenRouter” passes them on to other providers.",
    );
  });

  // ---- Asked in the page's scope, again whenever the answer can change.
  test("a profile's page asks with that profile", async () => {
    mockCommand("getPostProcessGoes", async () => fromHere(null));
    const scope = { kind: "profile" as const, id: "profile_1795300000001" };
    await renderPage(<WhereTextGoes providerId="custom" />, {
      settings: settingsWith({
        profiles: [{ id: "profile_1795300000001", name: "Work" }],
      }),
      scope,
    });
    expect(callsOf("getPostProcessGoes")).toEqual([[scope, "custom"]]);
    expect(callsOf("getNameCheckServer")).toEqual([[scope]]);
  });

  test("outside a scope, the profile in use", async () => {
    mockCommand("getPostProcessGoes", async () => fromHere(null));
    await renderPage(<WhereTextGoes providerId="openai" />);
    const [[scope]] = callsOf("getPostProcessGoes");
    expect(scope?.kind).toBe("profile");
  });

  test("asks again when the place of a dictation changes", async () => {
    mockCommand("getPostProcessGoes", async () => fromHere(null));
    await renderPage(<WhereTextGoes providerId="openai" />);
    const asked = callsOf("getPostProcessGoes").length;
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: null,
        text_to: [],
        text_fallback: null,
      });
    });
    await settle();
    expect(callsOf("getPostProcessGoes").length).toBeGreaterThan(asked);
  });

  // The check of the word lists' names may go through a server
  // (`danywhere_core::words_go::TextGoes::name_check_through_server`).
  const SERVICE: Recipient = { kind: "danywhere_service", country: "DE" };
  const OPENAI = provider("openai", "OpenAI", { kind: "country", code: "US" });

  test("the names' check through DanyWhere's service names it", async () => {
    mockCommand("getNameCheckServer", async () => ({
      kind: "server",
      server: SERVICE,
    }));
    await renderFor("openai", OPENAI);
    expect(visibleText()).toBe(
      "Your dictations go to “OpenAI”, United States, for post-processing. For the check of the names from your word lists, your dictations go to DanyWhere's server (Germany).",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the names' check through a server that hands it on", async () => {
    mockCommand("getNameCheckServer", async () => ({
      kind: "server_on_to",
      server: { kind: "server", name: "trooper-frankfurt" },
      provider: OPENAI,
    }));
    await renderFor("openai", OPENAI);
    expect(visibleText()).toBe(
      "Your dictations go to “OpenAI”, United States, for post-processing. For the check of the names from your word lists, your dictations go to trooper-frankfurt, and from there on to “OpenAI” (United States).",
    );
  });

  test("in Spanish and French, DanyWhere's service reads right after its preposition", async () => {
    mockCommand("getNameCheckServer", async () => ({
      kind: "server",
      server: SERVICE,
    }));
    await switchTestLanguage("es");
    const spanish = await renderFor("local", null);
    expect(visibleText()).toContain(
      "tus dictados van al servidor de DanyWhere (Alemania).",
    );
    spanish.unmount();
    await switchTestLanguage("fr");
    await renderFor("local", null);
    expect(visibleText()).toContain(
      "vos dictées sont envoyées au serveur de DanyWhere (Allemagne).",
    );
  });

  test("the names' check at the provider from here: no second sentence", async () => {
    mockCommand(
      "getNameCheckServer",
      async (): Promise<TextTo> => ({ kind: "provider", provider: OPENAI }),
    );
    await renderFor("openai", OPENAI);
    expect(visibleText()).toBe(
      "Your dictations go to “OpenAI”, United States, for post-processing.",
    );
  });

  test("reads right in every language, with the name and the country", async () => {
    const languages = Object.keys(i18n.options.resources ?? {});
    expect(languages.length).toBe(28);
    for (const language of languages) {
      await switchTestLanguage(language);
      const country = countryName("US", language);
      for (const [answer, names] of [
        [
          provider("openai", "OpenAI", { kind: "country", code: "US" }),
          ["OpenAI", country],
        ],
        [
          provider("openrouter", "OpenRouter", { kind: "passes_on" }),
          ["OpenRouter"],
        ],
        [
          {
            kind: "own_address",
            host: "llm.example.org",
            local_network: false,
          },
          ["llm.example.org"],
        ],
        [
          { kind: "own_address", host: "192.168.1.20", local_network: true },
          ["192.168.1.20"],
        ],
        [null, []],
      ] as [Recipient | null, string[]][]) {
        const { unmount } = await renderFor("x", answer);
        const text = visibleText();
        expect(text.length).toBeGreaterThan(10);
        for (const name of names)
          expect(`${language}: ${text}`).toContain(name!);
        expect(rawTextIn()).toEqual([]);
        unmount();
      }
      // The names' check through a server that hands it on: both named.
      mockCommand("getNameCheckServer", async () => ({
        kind: "server_on_to",
        server: { kind: "server", name: "trooper-frankfurt" },
        provider: provider("openai", "OpenAI", {
          kind: "country",
          code: "US",
        }),
      }));
      const { unmount } = await renderFor("x", null);
      for (const name of ["trooper-frankfurt", "OpenAI", country])
        expect(`${language}: ${visibleText()}`).toContain(name!);
      expect(rawTextIn()).toEqual([]);
      unmount();
      // And DanyWhere's service, with its country.
      mockCommand("getNameCheckServer", async () => ({
        kind: "server",
        server: SERVICE,
      }));
      const germany = countryName("DE", language);
      const service = await renderFor("x", null);
      for (const name of ["DanyWhere", germany])
        expect(`${language}: ${visibleText()}`).toContain(name!);
      expect(rawTextIn()).toEqual([]);
      service.unmount();
      mockCommand("getNameCheckServer", async () => null);
      // The server instead of the provider, and the way back.
      for (const goes of [
        {
          ...SERVICE_DOES,
          fallback: {
            kind: "provider",
            provider: provider("openai", "OpenAI", {
              kind: "country",
              code: "US",
            }),
          },
        },
        {
          to: {
            kind: "server_on_to",
            server: { kind: "server", name: "trooper-frankfurt" },
            provider: provider("openai", "OpenAI", {
              kind: "country",
              code: "US",
            }),
          },
          fallback: null,
          not_now: null,
        },
        {
          to: { kind: "server", server: { kind: "server", name: "studio" } },
          fallback: null,
          not_now: null,
        },
      ] as PostProcessGoes[]) {
        const { unmount } = await renderGoes(goes);
        const text = visibleText();
        expect(text.length).toBeGreaterThan(10);
        const names =
          goes.to?.kind === "server_on_to"
            ? ["trooper-frankfurt", "OpenAI"]
            : goes.to?.kind === "server" && goes.to.server.kind === "server"
              ? ["studio"]
              : ["DanyWhere", germany, "OpenAI"];
        for (const name of names)
          expect(`${language}: ${text}`).toContain(name!);
        expect(rawTextIn()).toEqual([]);
        unmount();
      }
    }
  });
});

// Where the server was to post-process and nobody can now, the sentence
// says so, and why: never that the dictations stay here for
// post-processing.
describe("where nobody post-processes now", () => {
  const SERVICE: Recipient = { kind: "danywhere_service", country: "DE" };
  const notNow = (not_now: PostProcessGoes["not_now"]): PostProcessGoes => ({
    to: null,
    fallback: null,
    not_now,
  });

  test("the server doesn't offer the model chosen", async () => {
    await renderGoes(notNow({ kind: "not_offered", server: SERVICE }));
    expect(visibleText()).toBe(
      "Your dictations aren't post-processed now: DanyWhere's server doesn't offer the model chosen for it.",
    );
    expect(visibleText()).not.toContain("stay on this computer");
    expect(rawTextIn()).toEqual([]);
  });

  test("the server hands nothing on", async () => {
    await renderGoes(
      notNow({
        kind: "not_handed_on",
        server: { kind: "server", name: "trooper-frankfurt" },
      }),
    );
    expect(visibleText()).toBe(
      "Your dictations aren't post-processed now: your server trooper-frankfurt hands nothing on to other providers.",
    );
  });

  test("signed out or not let in yet: not until it lets you in", async () => {
    await renderGoes(notNow({ kind: "shut_out", server: SERVICE }));
    expect(visibleText()).toBe(
      "Your dictations aren't post-processed until DanyWhere's server lets you in.",
    );
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderGoes(notNow({ kind: "shut_out", server: SERVICE }));
    expect(visibleText()).toBe(
      "Deine Diktate werden nicht nachbearbeitet, bis dich der Server von DanyWhere hineinlässt.",
    );
  });

  test("reads in every language, with the server's name", async () => {
    const languages = Object.keys(i18n.options.resources ?? {});
    for (const language of languages) {
      await switchTestLanguage(language);
      for (const kind of [
        "not_offered",
        "not_handed_on",
        "shut_out",
      ] as const) {
        const { unmount } = await renderGoes(
          notNow({
            kind,
            server: { kind: "server", name: "trooper-frankfurt" },
          }),
        );
        const text = visibleText();
        expect(`${language} ${kind}: ${text}`).toContain("trooper-frankfurt");
        expect(rawTextIn()).toEqual([]);
        unmount();
        const service = await renderGoes(notNow({ kind, server: SERVICE }));
        expect(`${language} ${kind}: ${visibleText()}`).toContain("DanyWhere");
        expect(rawTextIn()).toEqual([]);
        service.unmount();
      }
    }
  });
});

// The country's name is the app's own for the countries of its list, the
// same on every system: Apple's ICU says "China mainland" where Linux's and
// Windows' say "China".
describe("the country's name is the same on every system", () => {
  test("not Apple's 'China mainland'", async () => {
    const real = Intl.DisplayNames;
    class AppleNames {
      of(code: string) {
        return code === "CN" ? "China mainland" : code === "US" ? "US" : code;
      }
    }
    (Intl as { DisplayNames: unknown }).DisplayNames = AppleNames;
    try {
      await renderFor(
        "zai",
        provider("zai", "Z.AI", { kind: "country", code: "CN" }),
      );
      expect(visibleText()).toBe(
        "Your dictations go to “Z.AI”, China, for post-processing.",
      );
    } finally {
      (Intl as { DisplayNames: unknown }).DisplayNames = real;
    }
  });

  test("in German too", async () => {
    const real = Intl.DisplayNames;
    class AppleNames {
      of(code: string) {
        return code === "CN" ? "China, Festland" : code;
      }
    }
    (Intl as { DisplayNames: unknown }).DisplayNames = AppleNames;
    try {
      await switchTestLanguage("de");
      await renderFor(
        "openai",
        provider("openai", "OpenAI", { kind: "country", code: "US" }),
      );
      expect(visibleText()).toBe(
        "Deine Diktate gehen zum Nachbearbeiten an „OpenAI“, Vereinigte Staaten.",
      );
    } finally {
      (Intl as { DisplayNames: unknown }).DisplayNames = real;
    }
  });
});
