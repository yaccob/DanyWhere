// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/providerInSentence.test.ts
//
// DanyWhere (user, 2026-12-22, "613: a"): a post-processing provider's name
// stands in the quotation marks of the language wherever it is in a
// sentence; a server's name, a host and DanyWhere's server don't, nor does a
// name that stands alone. The texts that take such names from the code are
// quoted by the code (`src/i18n/providerQuotes.test.ts` says which); this
// checks the code, with i18next itself and the real locale files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import i18next, { type TFunction } from "i18next";
import type { LineRecipient, Recipient } from "@/bindings";
import { providerInSentence, providerName } from "./displayNames";
import { lineText, recipientText } from "./dictationLine";
import {
  nameCheckSentence,
  postProcessSentence,
  providerSentence,
  recipientPhrase,
  serverSentences,
} from "./whereTextGoes";
import {
  cloudTooltip,
  type SentSummary,
} from "@/components/settings/history/sent";

let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(
      `${name}: ${(error as Error).message.split("\n").slice(0, 6).join(" ")}`,
    );
  }
};

const localesDir = new URL("../i18n/locales/", import.meta.url);
const locales = readdirSync(localesDir, { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name)
  .sort();
// The global instance: `countryName` asks it.
await i18next.init({
  lng: "en",
  fallbackLng: "en",
  resources: Object.fromEntries(
    locales.map((code) => [
      code,
      {
        translation: JSON.parse(
          readFileSync(new URL(`${code}/translation.json`, localesDir), "utf8"),
        ),
      },
    ]),
  ),
  interpolation: { escapeValue: false },
});
const tFor = (lng: string): TFunction => i18next.getFixedT(lng);
const en = tFor("en");
const de = tFor("de");

const provider = (name: string, code: string | null = null): Recipient => ({
  kind: "provider",
  id: name.toLowerCase(),
  name,
  seat: code ? { kind: "country", code } : { kind: "unknown" },
});
const passesOn: Recipient = {
  kind: "provider",
  id: "openrouter",
  name: "OpenRouter",
  seat: { kind: "passes_on" },
};
const host: Recipient = {
  kind: "own_address",
  host: "llm.example.org",
  local_network: false,
};
const server: Recipient = { kind: "server", name: "studio.lan" };
const service: Recipient = { kind: "danywhere_service", country: "DE" };

// ---- the helper --------------------------------------------------------
check("a provider's name in a sentence, in every locale's marks", () => {
  const expected: Record<string, string> = {
    en: "“OpenAI”",
    de: "„OpenAI“",
    fr: "« OpenAI »",
    ja: "「OpenAI」",
    pt: "“OpenAI”",
    sv: "”OpenAI”",
    da: "»OpenAI«",
    hu: "„OpenAI”",
  };
  for (const [lng, text] of Object.entries(expected)) {
    assert.equal(providerInSentence("OpenAI", tFor(lng)), text, lng);
  }
});
check("the custom provider by its translated name, in marks", () => {
  assert.equal(
    providerInSentence(providerName({ id: "custom", label: "Custom" }, de), de),
    "„Eigener Anbieter“",
  );
});

// ---- the sentence below the choice of the provider ---------------------
check("a provider with its country: the name in marks, the country not", () => {
  assert.equal(
    providerSentence(provider("OpenAI", "US"), en, "en"),
    "Your dictations go to “OpenAI”, United States, for post-processing.",
  );
  assert.equal(
    recipientPhrase(provider("OpenAI", "US"), en, "en"),
    "“OpenAI” (United States)",
  );
});
check("a provider without a country, in German", () => {
  assert.match(providerSentence(provider("Acme AI"), de, "de"), /„Acme AI“/);
});
check("a provider that passes on: both sentences quote it", () => {
  const sentence = providerSentence(passesOn, en, "en");
  assert.equal(
    sentence,
    "Your dictations go to “OpenRouter” for post-processing. “OpenRouter” passes them on to other providers.",
  );
});
check("an address of one's own is no provider's name: no marks", () => {
  const sentence = providerSentence(host, en, "en");
  assert.ok(sentence.includes("llm.example.org"), sentence);
  assert.ok(!/[“”]/.test(sentence), sentence);
});
check("a server hands on: the server plain, the provider in marks", () => {
  const sentence = postProcessSentence(
    {
      to: { kind: "server_on_to", server, provider: provider("Anthropic") },
      fallback: null,
      not_now: null,
    },
    en,
    "en",
  );
  assert.ok(sentence.includes("studio.lan"), sentence);
  assert.ok(!sentence.includes("“studio.lan”"), sentence);
  assert.ok(sentence.includes("“Anthropic”"), sentence);
});
check("the way back names the provider in marks", () => {
  const sentence = postProcessSentence(
    {
      to: { kind: "server", server: service },
      fallback: { kind: "provider", provider: provider("OpenAI", "US") },
      not_now: null,
    },
    de,
    "de",
  );
  assert.ok(sentence.includes("„OpenAI“"), sentence);
});
check("the page Server: forwards and the way back", () => {
  const sentences = serverSentences(
    {
      to: { kind: "provider", provider: provider("Anthropic") },
      fallback: provider("OpenAI"),
    },
    en,
    "en",
  ).join(" ");
  assert.ok(sentences.includes("“Anthropic”"), sentences);
  assert.ok(sentences.includes("“OpenAI”"), sentences);
});
check("the names' check through a server: the server plain", () => {
  const sentence =
    nameCheckSentence(
      { kind: "server_on_to", server, provider: provider("Mistral") },
      en,
      "en",
    ) ?? "";
  assert.ok(sentence.includes("“Mistral”"), sentence);
  assert.ok(!sentence.includes("“studio.lan”"), sentence);
});

// ---- the tray's and the footer's line ----------------------------------
const providerLine: LineRecipient = { kind: "provider", name: "OpenAI" };
check("the line quotes a provider", () => {
  assert.equal(recipientText(providerLine, en), "“OpenAI”");
  assert.equal(
    lineText({ kind: "local", model: "Parakeet V3" }, [providerLine], de),
    "Sprache auf diesem Computer (Modell Parakeet V3) · Text an „OpenAI“",
  );
});
check("the line quotes no host, server or DanyWhere's server", () => {
  assert.equal(
    recipientText({ kind: "named", name: "llm.example.org" }, en),
    "llm.example.org",
  );
  assert.equal(
    recipientText({ kind: "danywhere_service" }, en),
    en("tray.danywhereServerName"),
  );
});
check("a provider behind a server: the provider quoted, the server not", () => {
  assert.equal(
    recipientText(
      { kind: "via_server", provider: "Anthropic", server: "Studio" },
      en,
    ),
    "“Anthropic” via Studio",
  );
  assert.equal(
    recipientText({ kind: "on_request", to: providerLine }, de),
    "„OpenAI“ auf Wunsch",
  );
});

// ---- History's cloud ---------------------------------------------------
check("the cloud's tooltip quotes each provider, not the server", () => {
  const summary = {
    servers: ["studio.lan"],
    maybeServers: [],
    destinations: ["openai", "custom"],
    maybeDestinations: [],
    wentOut: "yes",
  } as unknown as SentSummary;
  const tooltip =
    cloudTooltip(
      summary,
      de,
      (id) =>
        providerName({ id, label: id === "custom" ? "Custom" : "OpenAI" }, de),
      "de",
    ) ?? "";
  assert.ok(tooltip.includes("„OpenAI“"), tooltip);
  assert.ok(tooltip.includes("„Eigener Anbieter“"), tooltip);
  assert.ok(!tooltip.includes("„studio.lan“"), tooltip);
});

if (failures.length > 0) {
  console.error(failures.join("\n"));
  console.error(`${failures.length} of ${total} failed`);
  process.exit(1);
}
console.log(`providerInSentence: ${total} passed`);
