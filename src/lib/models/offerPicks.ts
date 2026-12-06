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
 * The picks for these languages on this machine from DanyWhere's offer: the
 * catalog's picks as far as they are on offer, a fallback pick where none is
 * (see `withFallbackPick`), and never a model of `NEVER_SUGGESTED`.
 */
export const picksForOffer = (
  languages: string[],
  tier: MachineTier,
  offered: CatalogModel[],
): ModelPick[] => {
  const suggestible = offered.filter((m) => !NEVER_SUGGESTED.has(m.id));
  const ids = new Set(suggestible.map((m) => m.id));
  return withFallbackPick(
    picksFor(languages, (m) => ids.has(m.id)),
    languages,
    tier,
    suggestible,
  );
};
