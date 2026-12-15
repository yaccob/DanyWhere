import type { TFunction } from "i18next";
import { catalog, type CatalogModel } from "@handy-computer/models";
import type { ModelInfo } from "@/bindings";
import {
  describeFacts,
  factsOfCatalogModel,
  factsOfFile,
} from "@/lib/models/modelFacts";
import { ownDescription } from "@/lib/models/ownDescriptions";
import { repoIdOf } from "@/lib/models/retired";

const CATALOG_BY_REPO = new Map(
  catalog.models.map((m) => [m.repository, m] as const),
);

/**
 * Get the translated name for a model
 * @param model - The model info object
 * @param t - The translation function from useTranslation
 * @returns The translated model name, or the original name if no translation exists
 */
export function getTranslatedModelName(model: ModelInfo, t: TFunction): string {
  const translationKey = `onboarding.models.${model.id}.name`;
  const translated = t(translationKey, { defaultValue: "" });
  return translated !== "" ? translated : model.name;
}

/**
 * A catalog model's description in the app's language: DanyWhere's own text
 * where it has one, else the sentences its facts make. The catalog's own
 * English never shows. Onboarding's card and the model table both ask this.
 */
export function catalogModelDescription(
  model: CatalogModel,
  t: TFunction,
  language: string,
): string {
  return (
    ownDescription(model.id, t) ??
    describeFacts(factsOfCatalogModel(model), t, language)
  );
}

/**
 * A model's description in the app's language, the same wherever it shows.
 * @param model - The model info object
 * @param t - The translation function from useTranslation
 * @param language - The app's language, which writes names and numbers
 */
export function getTranslatedModelDescription(
  model: ModelInfo,
  t: TFunction,
  language: string,
): string {
  // A file of the person's own keeps the sentence it always had.
  if (model.is_custom) {
    return t("onboarding.customModelDescription");
  }
  // A catalog model, whichever quant, reads as the model.
  const repo = repoIdOf(model);
  const known = repo ? CATALOG_BY_REPO.get(repo) : undefined;
  if (known) return catalogModelDescription(known, t, language);
  // Any other file (from Hugging Face's cache, say): what its header says.
  return describeFacts(factsOfFile(model), t, language);
}
