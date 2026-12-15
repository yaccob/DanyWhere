// DanyWhere: a speech model's description is made of its facts in the
// language of the interface (src/lib/models/modelDescription.test.tsx).
// Where DanyWhere describes a model in its own words, that text shows
// instead. Nemotron Streaming is the first: the catalog calls it "accurate",
// which its own FLEURS measurements don't bear out for most languages.
import { describe, expect, test } from "bun:test";
import { catalog, languageIdentity } from "@handy-computer/models";
import type { ModelInfo } from "@/bindings";
import { toTableModel } from "@/components/shared/modelTable/tableModel";
import { modelInfo } from "@/test/fixtures";
import i18n, { SUPPORTED_LANGUAGES, switchTestLanguage } from "@/test/i18n";
import { getTranslatedModelDescription } from "./modelTranslation";

const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";
const REPO = `handy-computer/${NEMOTRON}-gguf`;
const CATALOG_TEXT =
  "Fast and accurate transcription in many European languages";

const nemotron = (quant = "Q8_0", extra: Partial<ModelInfo> = {}): ModelInfo =>
  modelInfo(`${REPO}/${NEMOTRON}-${quant}.gguf`, "Nemotron Streaming 3.5", {
    description: CATALOG_TEXT,
    filename: `${NEMOTRON}-${quant}.gguf`,
    source: { HuggingFace: { repo_id: REPO, revision: "6d44e540bc31" } },
    supports_streaming: true,
    supports_language_detection: true,
    ...extra,
  });

const described = (model: ModelInfo) =>
  getTranslatedModelDescription(model, i18n.t, i18n.language);

const EN = "Live preview in 28 languages. Accuracy varies widely by language.";
const DE =
  "Live-Vorschau in 28 Sprachen. Die Genauigkeit schwankt stark je nach Sprache.";

describe("speech models › Nemotron Streaming's description", () => {
  test("is DanyWhere's own: the live preview, and no promise of accuracy", () => {
    expect(described(nemotron())).toBe(EN);
    expect(described(nemotron())).not.toMatch(/accurate/i);
  });

  test("is in the language of the interface", async () => {
    await switchTestLanguage("de");
    expect(described(nemotron())).toBe(DE);
  });

  test("names as many languages as the catalog lists for the model", () => {
    const model = catalog.models.find((m) => m.id === NEMOTRON);
    const languages = new Set(model?.languages.map(languageIdentity)).size;
    expect(languages).toBe(28);
    expect(described(nemotron())).toContain(`${languages} languages`);
  });

  test("exists in every language of the interface", async () => {
    const texts = new Map<string, string>();
    for (const { code } of SUPPORTED_LANGUAGES) {
      await switchTestLanguage(code);
      texts.set(code, described(nemotron()));
    }
    expect(texts.size).toBe(28);
    for (const [code, text] of texts) {
      expect(`${code}: ${text}`).toContain("28");
      // English shows only where a locale lacks the text.
      if (code !== "en") expect(`${code}: ${text}`).not.toBe(`${code}: ${EN}`);
    }
    expect(new Set(texts.values()).size).toBe(28);
  });

  test("shows in the model table's row, also for another quant found on disk", () => {
    expect(toTableModel(nemotron(), i18n.t, i18n.language).description).toBe(
      EN,
    );
    expect(
      toTableModel(nemotron("Q4_K_M"), i18n.t, i18n.language).description,
    ).toBe(EN);
  });
});

describe("speech models › descriptions of the other models", () => {
  test("a catalog model without a text of DanyWhere's own says its facts, not the catalog's English", () => {
    const parakeet = modelInfo(
      "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf",
      "Parakeet Ultra",
      {
        description: "Fast and accurate in 25 European languages",
        source: {
          HuggingFace: {
            repo_id: "handy-computer/parakeet-ultra-gguf",
            revision: "39eeb55181f0",
          },
        },
      },
    );
    expect(described(parakeet)).toBe(
      "25 languages. Very accurate in 6 of them.",
    );
  });

  test("a file from the models folder stays “not officially supported”, whatever its name", () => {
    const custom = nemotron("Q8_0", {
      id: `${NEMOTRON}-Q8_0`,
      source: "Local",
      is_custom: true,
    });
    expect(described(custom)).toBe("Not officially supported");
  });
});
