// DanyWhere: a speech model's description in the app's language, made of
// what the app knows about the model (its languages, its accuracy grades,
// its live preview, its translation) out of a few sentences in the locale
// files, never the catalog's English. Spelled out for German, French,
// Arabic, Japanese, Polish and traditional Chinese.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  catalog,
  languageIdentity,
  type CatalogModel,
} from "@handy-computer/models";
import type { ModelInfo } from "@/bindings";
import { toTableModel } from "@/components/shared/modelTable/tableModel";
import { gradeFor } from "@/lib/models/catalog";
import * as translation from "@/lib/utils/modelTranslation";
import { modelInfo } from "@/test/fixtures";
import i18n, { SUPPORTED_LANGUAGES, switchTestLanguage } from "@/test/i18n";

// DanyWhere's offer, read from the backend's selection so the test follows it.
const OFFERED_IDS = [
  ...readFileSync(
    new URL(
      "../../../src-tauri/crates/danywhere-core/src/model_selection.toml",
      import.meta.url,
    ),
    "utf8",
  ).matchAll(/^\[\[offered\]\]\s*\nid\s*=\s*"([^"]+)"/gm),
].map((m) => m[1]);

const catalogModel = (id: string): CatalogModel => {
  const model = catalog.models.find((m) => m.id === id);
  if (!model) throw new Error(`${id} is not in the catalog`);
  return model;
};

/** A catalog model as the backend lists it: the catalog's English text. */
const infoOf = (id: string, quant?: string): ModelInfo => {
  const m = catalogModel(id);
  const file = m.files[quant ?? m.quant].filename;
  return modelInfo(`${m.repository}/${file}`, m.name, {
    description: m.description,
    filename: file,
    source: { HuggingFace: { repo_id: m.repository, revision: m.revision } },
    supported_languages: [...m.languages],
    supports_streaming: m.capabilities.streaming,
    supports_translation: m.capabilities.translate,
    supports_language_detection: m.capabilities.languageDetection,
  });
};

/** A model the catalog doesn't know, say from Hugging Face's cache. */
const madeUp = (extra: Partial<ModelInfo>): ModelInfo =>
  modelInfo("someone/made-up-asr-gguf/made-up-asr-Q8_0.gguf", "Made-up ASR", {
    description: "From Hugging Face cache: someone/made-up-asr-gguf",
    source: {
      HuggingFace: { repo_id: "someone/made-up-asr-gguf", revision: "abc" },
    },
    supported_languages: [],
    ...extra,
  });

const described = (model: ModelInfo) =>
  translation.getTranslatedModelDescription(model, i18n.t, i18n.language);

const inLanguage = async (code: string, model: ModelInfo) => {
  await switchTestLanguage(code);
  return described(model);
};

const ULTRA = "parakeet-ultra";
const UNIFIED = "parakeet-unified-en-0.6b";
const CANARY_FLASH = "canary-180m-flash";
const WHISPER_SMALL = "whisper-small";

describe("speech models › a description spelled out", () => {
  const cases: [string, string, string][] = [
    ["en", ULTRA, "25 languages. Very accurate in 6 of them."],
    ["en", UNIFIED, "English only. Very accurate. Live preview."],
    ["en", CANARY_FLASH, "4 languages. Translates into English."],
    ["de", ULTRA, "25 Sprachen. In 6 davon sehr genau."],
    ["de", UNIFIED, "Nur Englisch. Sehr genau. Live-Vorschau."],
    ["de", CANARY_FLASH, "4 Sprachen. Übersetzt ins Englische."],
    ["fr", ULTRA, "25 langues. Très précis dans 6 d'entre elles."],
    [
      "fr",
      UNIFIED,
      "Une seule langue : anglais. Très précis. Aperçu en direct.",
    ],
    ["fr", CANARY_FLASH, "4 langues. Traduit en anglais."],
    ["ar", ULTRA, "25 لغة. دقيق جدًا في 6 منها."],
    ["ar", UNIFIED, "الإنجليزية فقط. دقيق جدًا. معاينة مباشرة."],
    ["ar", CANARY_FLASH, "4 لغات. يترجم إلى الإنجليزية."],
    ["ja", ULTRA, "25言語。うち6言語で精度が非常に高い。"],
    ["ja", UNIFIED, "英語のみ。精度が非常に高い。ライブプレビュー。"],
    ["ja", CANARY_FLASH, "4言語。英語に翻訳可能。"],
    ["pl", ULTRA, "25 języków. Bardzo dokładny w 6 z nich."],
    ["pl", UNIFIED, "Tylko angielski. Bardzo dokładny. Podgląd na żywo."],
    ["pl", CANARY_FLASH, "4 języki. Tłumaczy na angielski."],
    ["pl", WHISPER_SMALL, "99 języków. Tłumaczy na angielski."],
    ["zh-TW", ULTRA, "支援 25 種語言。其中 6 種準確度很高。"],
    ["zh-TW", UNIFIED, "僅支援英文。準確度很高。即時預覽。"],
    ["zh-TW", CANARY_FLASH, "支援 4 種語言。可翻譯成英文。"],
  ];
  for (const [language, id, expected] of cases) {
    test(`${language}: ${id}`, async () => {
      expect(await inLanguage(language, infoOf(id))).toBe(expected);
    });
  }

  test("another quant of a catalog model reads as the model", () => {
    expect(described(infoOf(ULTRA, "Q4_K_M"))).toBe(described(infoOf(ULTRA)));
  });

  test("Nemotron Streaming keeps its own text", async () => {
    expect(described(infoOf("nemotron-3.5-asr-streaming-0.6b"))).toBe(
      "Live preview in 28 languages. Accuracy varies widely by language.",
    );
  });
});

describe("speech models › a model the catalog doesn't know", () => {
  test("with no known facts: a neutral sentence", async () => {
    expect(described(madeUp({}))).toBe("Speech model for dictation.");
    expect(await inLanguage("de", madeUp({}))).toBe(
      "Sprachmodell zum Diktieren.",
    );
  });

  test("with one language", async () => {
    const model = madeUp({ supported_languages: ["de"] });
    expect(described(model)).toBe("German only.");
    expect(await inLanguage("de", model)).toBe("Nur Deutsch.");
  });

  test("with two languages, named", async () => {
    const model = madeUp({ supported_languages: ["en", "de"] });
    expect(described(model)).toBe("English and German.");
    expect(await inLanguage("fr", model)).toBe(
      "Langues : anglais et allemand.",
    );
  });

  test("with 99 languages, counted by the language's plural", async () => {
    const languages = catalogModel(WHISPER_SMALL).languages;
    const model = madeUp({
      supported_languages: [...languages],
      supports_streaming: true,
    });
    expect(described(model)).toBe("99 languages. Live preview.");
    expect(await inLanguage("pl", model)).toBe("99 języków. Podgląd na żywo.");
    expect(await inLanguage("ar", model)).toBe("99 لغة. معاينة مباشرة.");
  });

  test("without grades it promises no accuracy", () => {
    const model = madeUp({ supported_languages: ["en"], accuracy_score: 1 });
    expect(described(model)).toBe("English only.");
  });

  test("one the person added keeps “not officially supported”", async () => {
    const custom = madeUp({
      id: "my-model",
      source: "Local",
      is_custom: true,
      supported_languages: ["en"],
      description: "Not officially supported",
    });
    expect(described(custom)).toBe("Not officially supported");
    expect(await inLanguage("de", custom)).toBe("Nicht offiziell unterstützt");
  });
});

describe("speech models › every offered model in every app language", () => {
  test("the offer is the one this test knows", () => {
    expect(OFFERED_IDS.length).toBe(7);
  });

  test("has a description of its own language: not empty, not the catalog's English, no placeholder", async () => {
    const problems: string[] = [];
    for (const { code } of SUPPORTED_LANGUAGES) {
      await switchTestLanguage(code);
      for (const id of OFFERED_IDS) {
        const model = infoOf(id);
        const text = described(model);
        const where = `${code} ${id}: “${text}”`;
        if (!text.trim()) problems.push(`${where} is empty`);
        if (text === model.description) problems.push(`${where} is English`);
        if (/\{\{|\}\}|speechModels\.|onboarding\./.test(text))
          problems.push(`${where} shows a placeholder or a key`);
      }
    }
    expect(problems).toEqual([]);
  });

  test("states the longest text per language, short enough for one line", async () => {
    const longest: Record<string, string> = {};
    for (const { code } of SUPPORTED_LANGUAGES) {
      await switchTestLanguage(code);
      for (const id of OFFERED_IDS) {
        const text = described(infoOf(id));
        if (text.length > (longest[code]?.length ?? 0)) longest[code] = text;
      }
    }
    console.log(
      Object.entries(longest)
        .map(([code, text]) => `${code} (${text.length}): ${text}`)
        .join("\n"),
    );
    // The table's row is one line, cut with an ellipsis and whole in its
    // tooltip; the longest is Nemotron's own text, which was there before.
    const tooLong = Object.entries(longest)
      .filter(([, text]) => text.length > 90)
      .map(([code, text]) => `${code}: ${text}`);
    expect(tooLong).toEqual([]);
  });
});

describe("speech models › the description agrees with the rest of the app", () => {
  for (const id of OFFERED_IDS.filter(
    (id) => id !== "nemotron-3.5-asr-streaming-0.6b",
  )) {
    test(id, () => {
      const m = catalogModel(id);
      const info = infoOf(id);
      const text = described(info);
      const languages = [...new Set(m.languages.map(languageIdentity))];
      // The table's language count and the description's.
      if (languages.length > 3)
        expect(text).toContain(`${languages.length} languages`);
      // "Very accurate" is grade A, the table's chip, and nothing else.
      const gradedA = languages.filter((l) => gradeFor(m, l).letter === "A");
      if (gradedA.length === 0) expect(text).not.toMatch(/accurate/i);
      else if (languages.length === 1) expect(text).toContain("Very accurate.");
      else if (gradedA.length > 2)
        expect(text).toContain(`Very accurate in ${gradedA.length} of them.`);
      // The tags beside the name.
      expect(text.includes("Live preview")).toBe(info.supports_streaming);
      expect(text.includes("Translates")).toBe(info.supports_translation);
      // The table's row shows the same text.
      expect(toTableModel(info, i18n.t, i18n.language).description).toBe(text);
    });
  }

  test("onboarding's card says what the table says", () => {
    const catalogDescription = (
      translation as unknown as {
        catalogModelDescription?: (
          m: CatalogModel,
          t: typeof i18n.t,
          language: string,
        ) => string;
      }
    ).catalogModelDescription;
    expect(typeof catalogDescription).toBe("function");
    for (const id of OFFERED_IDS)
      expect(catalogDescription!(catalogModel(id), i18n.t, i18n.language)).toBe(
        described(infoOf(id)),
      );
  });
});
