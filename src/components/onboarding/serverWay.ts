// DanyWhere: the onboarding's choice of where speech becomes text, on
// DanyWhere's server or on this computer (sidecar
// qa/2026-12-11_1340_onboarding-mit-server-skizze.md, the user's answers
// 229 a, 230 b, 231 b, 232 and 233 a). The rules without a component.
import { modelMatchesLanguage } from "@handy-computer/models";
import {
  CURATED_ASR,
  type CatalogModel,
  type MachineTier,
} from "@/lib/models/catalog";

/** Where speech becomes text: on DanyWhere's server or on this computer. */
export type Way = "server" | "local";

/** The server's model for the languages, or none and the languages that
 * keep it from being one. */
export interface ServerPick {
  model: CatalogModel | null;
  missing: string[];
}

/**
 * The server's speech models in the order the app takes them: the first
 * one the server offers that speaks every language chosen (the user,
 * 2026-12-11 ~14:02 and ~14:11). Whisper comes first wherever the server
 * offers it; the room `test` doesn't while Whisper loses text, so there
 * Parakeet Ultra writes. Nemotron only shows the words and is never here.
 *
 * This is the one place of that order. How the server's offer itself will
 * steer the model per language is being worked out in another session;
 * this list will change then.
 */
export const SERVER_MODEL_ORDER: readonly string[] = [
  "whisper-large-v3-turbo",
  "parakeet-ultra",
];

/**
 * The server's speech model for `languages` from what it writes text with
 * (`offered`, catalog ids): the first model of `order` that is offered and
 * speaks every one of them. Without one: no model, and the languages that
 * the offered model of the order that speaks the most of them lacks (all of
 * them when none is offered).
 */
export const serverModelFor = (
  languages: string[],
  offered: readonly string[],
  order: readonly string[] = SERVER_MODEL_ORDER,
): ServerPick => {
  const candidates = order
    .filter((id) => offered.includes(id))
    .map((id) => CURATED_ASR.find((m) => m.id === id))
    .filter((m): m is CatalogModel => m !== undefined);
  const speaks = (m: CatalogModel) =>
    languages.filter((l) => modelMatchesLanguage(m, l));
  const fits = candidates.find((m) => speaks(m).length === languages.length);
  if (fits) return { model: fits, missing: [] };
  // The first of the order that speaks the most of them.
  const closest = candidates.reduce<CatalogModel | null>(
    (best, m) =>
      best === null || speaks(m).length > speaks(best).length ? m : best,
    null,
  );
  const spoken = closest ? speaks(closest) : [];
  return {
    model: null,
    missing: languages.filter((l) => !spoken.includes(l)),
  };
};

/**
 * What the choice starts on (230 b): the server where this computer has no
 * GPU or doesn't run DanyWhere's own post-processing model, else this
 * computer; this computer wherever the server is known not to write a
 * language chosen (232, for now).
 */
export const preselectedWay = ({
  tier,
  localModelRunsHere,
  serverMissing,
}: {
  tier: MachineTier;
  localModelRunsHere: boolean;
  serverMissing: string[];
}): Way => {
  if (serverMissing.length > 0) return "local";
  return tier === "cpu" || !localModelRunsHere ? "server" : "local";
};

/** The provider of DanyWhere's own post-processing model
 * (`local_llm::PROVIDER_ID`). */
const LOCAL_PROVIDER_ID = "local";

/**
 * DanyWhere's own post-processing model runs on this computer where the
 * settings list its provider: the backend lists it only where an engine
 * runs it (`SystemFacts::local_model`, `local_llm::engine::runs_here`: not
 * on Intel Macs nor on x86_64 without AVX2).
 */
export const localModelRunsHere = (
  providers: ReadonlyArray<{ id: string }> | undefined,
): boolean => !!providers?.some((p) => p.id === LOCAL_PROVIDER_ID);

/** The host of the server's console, as the screens name it. */
export const consoleSite = (url: string): string => {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
};
