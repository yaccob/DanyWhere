import type { TFunction } from "i18next";

/**
 * Speech models DanyWhere describes in its own words, in every language of
 * the interface: catalog id → its key under `speechModels` in the locale
 * files. Every other model is described by its facts (`modelFacts.ts`); a
 * model gets a text here only for what no fact says.
 */
const OWN_DESCRIPTION_KEYS: Readonly<Record<string, string>> = {
  // The catalog calls it "accurate". On FLEURS it makes about twice the
  // errors of the other large models in most languages.
  "nemotron-3.5-asr-streaming-0.6b": "nemotronStreaming",
};

/** DanyWhere's own description of a catalog model, if it has one. */
export const ownDescription = (
  catalogId: string | undefined,
  t: TFunction,
): string | null => {
  const key = catalogId ? OWN_DESCRIPTION_KEYS[catalogId] : undefined;
  return key ? t(`speechModels.${key}.description`) : null;
};
