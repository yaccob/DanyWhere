/**
 * A speech model's description, made of what the app knows about the model
 * and said in the app's language: its languages, where its accuracy grade is
 * an A, its live preview, its translation. The sentences are the locale
 * files' `speechModels.facts`; language names come from `Intl.DisplayNames`,
 * lists from `Intl.ListFormat`, numbers from `Intl.NumberFormat` and the
 * plural from the language's own rule, so a new model needs no new text.
 */
import type { TFunction } from "i18next";
import { languageIdentity, type CatalogModel } from "@handy-computer/models";
import type { GradeLetter } from "@/components/shared/GradeChip";
import { languageList, languageName } from "@/lib/constants/languages";
import { gradeFor } from "./catalog";

export interface ModelFacts {
  /** Its languages as identities, in the model's order, each once; none
   * when they aren't known. */
  languages: string[];
  /** Its languages whose measured accuracy earns {@link VERY_ACCURATE}. */
  veryAccurateIn: string[];
  /** It shows the words in the Live overlay while one talks. */
  streaming: boolean;
  /** It can write what it hears in English. */
  translate: boolean;
}

/**
 * The one rule for "very accurate": the grade the model's chip shows for a
 * language, an A (under 5% errors on the catalog's benchmark). Nothing else
 * makes a description call a model accurate or fast, so two models with the
 * same grades get the same words. Speed has its own column, measured for
 * this computer, and no word here.
 */
export const VERY_ACCURATE: GradeLetter = "A";

/** Up to this many languages are named; more are counted. */
export const NAMED_LANGUAGES = 3;
/** Up to this many very accurate languages are named; more are counted. */
export const NAMED_ACCURATE = 2;

const identities = (codes: readonly string[]): string[] => [
  ...new Set(codes.map(languageIdentity)),
];

/** What the catalog says about one of its models. */
export const factsOfCatalogModel = (model: CatalogModel): ModelFacts => {
  const languages = identities(model.languages);
  return {
    languages,
    veryAccurateIn: languages.filter(
      (language) => gradeFor(model, language).letter === VERY_ACCURATE,
    ),
    streaming: model.capabilities.streaming,
    translate: model.capabilities.translate,
  };
};

/** What a model's own file says (its GGUF header), without grades. */
export const factsOfFile = (file: {
  supported_languages: readonly string[];
  supports_streaming: boolean;
  supports_translation: boolean;
}): ModelFacts => ({
  languages: identities(file.supported_languages),
  veryAccurateIn: [],
  streaming: file.supports_streaming,
  translate: file.supports_translation,
});

// The CJK full stop ends a sentence without a space after it.
const joinSentences = (sentences: string[]): string =>
  sentences.reduce(
    (text, sentence) =>
      !text
        ? sentence
        : /[。！？]$/.test(text)
          ? text + sentence
          : `${text} ${sentence}`,
    "",
  );

/** The facts in sentences of `t`'s language; `language` writes the names
 * and numbers. */
export const describeFacts = (
  facts: ModelFacts,
  t: TFunction,
  language: string,
): string => {
  const key = (name: string) => `speechModels.facts.${name}`;
  const counted = (name: string, count: number) =>
    t(key(name), { count, n: new Intl.NumberFormat(language).format(count) });

  const { languages, veryAccurateIn } = facts;
  const sentences: string[] = [];

  if (languages.length === 1) {
    sentences.push(
      t(key("onlyLanguage"), {
        language: languageName(languages[0], language),
      }),
    );
  } else if (languages.length > 1 && languages.length <= NAMED_LANGUAGES) {
    sentences.push(
      t(key("namedLanguages"), {
        languages: languageList(languages, language),
      }),
    );
  } else if (languages.length > NAMED_LANGUAGES) {
    sentences.push(counted("languageCount", languages.length));
  }

  if (veryAccurateIn.length > 0) {
    if (languages.length === 1) sentences.push(t(key("veryAccurate")));
    else if (veryAccurateIn.length <= NAMED_ACCURATE)
      sentences.push(
        t(key("veryAccurateIn"), {
          languages: languageList(veryAccurateIn, language),
        }),
      );
    else sentences.push(counted("veryAccurateInCount", veryAccurateIn.length));
  }

  if (facts.streaming) sentences.push(t(key("livePreview")));
  if (facts.translate) sentences.push(t(key("translates")));

  return sentences.length ? joinSentences(sentences) : t(key("speechModel"));
};
