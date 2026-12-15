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
 * every language choice it speaks (100 languages).
 */
const FACTORY_PICK = "whisper-large-v3-turbo";

/**
 * Recommended before `FACTORY_PICK` on a computer without a GPU: Parakeet
 * Ultra (25 European languages). Whisper large-v3-turbo takes about as long
 * as the dictation itself on a processor.
 */
const CPU_PICK = "parakeet-ultra";

/** DanyWhere's own recommendations on this machine, the first choice first. */
const ownPicks = (tier: MachineTier): string[] =>
  tier === "cpu" ? [CPU_PICK, FACTORY_PICK] : [FACTORY_PICK];

/**
 * The picks for these languages on this machine from DanyWhere's offer: the
 * first of `ownPicks` that is on offer and speaks every one of them as
 * Recommended, else the catalog's picks as far as they are on offer and a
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
  return withOwnPick(
    withFallbackPick(
      picksFor(languages, (m) => ids.has(m.id)),
      languages,
      tier,
      suggestible,
    ),
    languages,
    tier,
    suggestible,
  );
};

/**
 * The first of `ownPicks` that is on offer and speaks every one of
 * `languages` becomes Recommended. The model that was Recommended before
 * loses that role and stays in the list; Faster and More accurate stay as
 * they were, unless the new one held one of them.
 */
const withOwnPick = (
  picks: ModelPick[],
  languages: string[],
  tier: MachineTier,
  offered: CatalogModel[],
): ModelPick[] => {
  const model = ownPicks(tier)
    .map((id) => offered.find((m) => m.id === id))
    .find((m) => m && languages.every((l) => modelMatchesLanguage(m, l)));
  if (!model) return picks;
  return [
    { model, role: "pick" },
    ...picks.filter((p) => p.model.id !== model.id && p.role !== "pick"),
  ];
};
