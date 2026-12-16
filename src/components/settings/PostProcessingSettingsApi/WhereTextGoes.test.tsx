// DanyWhere: the sentence below the choice of the provider that says where
// a dictation's text goes for post-processing, with the country of the
// company where it can be said (user, 2026-12-16: name and country stand in
// the sentence, not in the overlay). Whom it names is the backend's answer
// (`danywhere_core::words_go::provider_recipient`), the country's name the
// window's language's (`Intl.DisplayNames`).
import { describe, expect, test } from "bun:test";
import { act } from "@testing-library/react";
import type { Recipient, TextTo } from "@/bindings";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { WhereTextGoes } from "./WhereTextGoes";
import i18n from "@/i18n";

const provider = (
  id: string,
  name: string,
  seat: Extract<Recipient, { kind: "provider" }>["seat"],
): Recipient => ({ kind: "provider", id, name, seat });

const renderFor = async (providerId: string, answer: Recipient | null) => {
  mockCommand("getPostProcessRecipient", async () => answer);
  return renderPage(<WhereTextGoes providerId={providerId} />);
};

describe("where the text goes, below the choice of the provider", () => {
  test("a provider with its country", async () => {
    await renderFor(
      "openai",
      provider("openai", "OpenAI", { kind: "country", code: "US" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to OpenAI, United States, for post-processing.",
    );
    expect(callsOf("getPostProcessRecipient")).toEqual([["openai"]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a provider in another country", async () => {
    await renderFor(
      "zai",
      provider("zai", "Z.AI", { kind: "country", code: "SG" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to Z.AI, Singapore, for post-processing.",
    );
  });

  test("a provider that passes them on: no country", async () => {
    await renderFor(
      "openrouter",
      provider("openrouter", "OpenRouter", { kind: "passes_on" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to OpenRouter for post-processing. OpenRouter passes them on to other providers.",
    );
  });

  test("a provider whose region decides: no country", async () => {
    await renderFor(
      "bedrock_mantle",
      provider("bedrock_mantle", "AWS Bedrock (Mantle)", { kind: "by_region" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to AWS Bedrock (Mantle) for post-processing. Where AWS Bedrock (Mantle) processes them depends on its region.",
    );
  });

  test("a provider without a country", async () => {
    await renderFor(
      "newcomer",
      provider("newcomer", "Newcomer", { kind: "unknown" }),
    );
    expect(visibleText()).toBe(
      "Your dictations go to Newcomer for post-processing.",
    );
  });

  test("Custom at an address elsewhere, by its host", async () => {
    await renderFor("custom", { kind: "own_address", host: "llm.example.org" });
    expect(visibleText()).toBe(
      "Your dictations go to the server at llm.example.org for post-processing.",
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
      "Deine Diktate gehen zum Nachbearbeiten an Anthropic, Vereinigte Staaten.",
    );
  });

  test("asks again when the provider changes", async () => {
    mockCommand("getPostProcessRecipient", async (id: string) =>
      id === "custom"
        ? { kind: "own_address", host: "llm.example.org" }
        : provider("openai", "OpenAI", { kind: "country", code: "US" }),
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
    expect(callsOf("getPostProcessRecipient").length).toBe(3);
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
      "Your dictations go to OpenAI, United States, for post-processing. For the check of the names from your word lists, your dictations go to DanyWhere's server (Germany).",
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
      "Your dictations go to OpenAI, United States, for post-processing. For the check of the names from your word lists, your dictations go to trooper-frankfurt, and from there on to OpenAI (United States).",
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
      "Your dictations go to OpenAI, United States, for post-processing.",
    );
  });

  test("reads right in every language, with the name and the country", async () => {
    const languages = Object.keys(i18n.options.resources ?? {});
    expect(languages.length).toBe(28);
    for (const language of languages) {
      await switchTestLanguage(language);
      const country = new Intl.DisplayNames([language], {
        type: "region",
      }).of("US");
      for (const [answer, names] of [
        [
          provider("openai", "OpenAI", { kind: "country", code: "US" }),
          ["OpenAI", country],
        ],
        [
          provider("openrouter", "OpenRouter", { kind: "passes_on" }),
          ["OpenRouter"],
        ],
        [{ kind: "own_address", host: "llm.example.org" }, ["llm.example.org"]],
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
      const germany = new Intl.DisplayNames([language], {
        type: "region",
      }).of("DE");
      const service = await renderFor("x", null);
      for (const name of ["DanyWhere", germany])
        expect(`${language}: ${visibleText()}`).toContain(name!);
      expect(rawTextIn()).toEqual([]);
      service.unmount();
      mockCommand("getNameCheckServer", async () => null);
    }
  });
});
