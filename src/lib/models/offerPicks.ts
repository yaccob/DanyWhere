import { modelMatchesLanguage } from "@handy-computer/models";
import { picksFor, type CatalogModel, type MachineTier } from "./catalog";
import { withFallbackPick } from "./fallbackPick";

type ModelPick = ReturnType<typeof picksFor>[number];

/**
 * Offered models that are never suggested for a language choice, in any role
 * (Recommended, Faster, More accurate). They stay in the list for whoever
 * wants them.
 *
 * Nemotron Streaming is on offer for its live preview in many languages. On
 * FLEURS it makes about twice the errors of the models suggested today, so
 * suggesting it would trade accuracy for the preview, which is the user's
 * choice to make. The catalog's own method would pick it for Turkish, Arabic
 * and Hindi (and for Japanese on a computer without GPU acceleration).
 */
export const NEVER_SUGGESTED: ReadonlySet<string> = new Set([
  "nemotron-3.5-asr-streaming-0.6b",
]);

/**
 * DanyWhere's recommendation out of the box: Whisper large-v3-turbo, for
 * every language choice it speaks (100 languages), on every machine.
 */
export const FACTORY_PICK = "whisper-large-v3-turbo";

/**
 * The picks for these languages on this machine from DanyWhere's offer:
 * `FACTORY_PICK` as Recommended wherever it is on offer and speaks every
 * one of them, else the catalog's picks as far as they are on offer and a
 * fallback pick where none is (see `withFallbackPick`); never a model of
 * `NEVER_SUGGESTED`.
 */
export const picksForOffer = (
  languages: string[],
  tier: MachineTier,
  offered: CatalogModel[],
): ModelPick[] => {
  const suggestible = offered.filter((m) => !NEVER_SUGGESTED.has(m.id));
  const ids = new Set(suggestible.map((m) => m.id));
  return withFactoryPick(
    withFallbackPick(
      picksFor(languages, (m) => ids.has(m.id)),
      languages,
      tier,
      suggestible,
    ),
    languages,
    suggestible,
  );
};

/**
 * `FACTORY_PICK` becomes Recommended when it is on offer and speaks every
 * one of `languages`. The model that was Recommended before loses that role
 * and stays in the list; Faster and More accurate stay as they were, unless
 * `FACTORY_PICK` held one of them.
 */
const withFactoryPick = (
  picks: ModelPick[],
  languages: string[],
  offered: CatalogModel[],
): ModelPick[] => {
  const model = offered.find((m) => m.id === FACTORY_PICK);
  if (!model || !languages.every((l) => modelMatchesLanguage(model, l)))
    return picks;
  return [
    { model, role: "pick" },
    ...picks.filter((p) => p.model.id !== FACTORY_PICK && p.role !== "pick"),
  ];
};
