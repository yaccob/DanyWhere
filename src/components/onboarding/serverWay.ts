// DanyWhere: the onboarding's choice of where speech becomes text, on
// DanyWhere's server or on this computer (sidecar
// qa/2026-12-11_1340_onboarding-mit-server-skizze.md, the user's answers
// 229 a, 230 b, 231 b, 232 and 233 a). The rules without a component.
import { languageIdentity, modelMatchesLanguage } from "@handy-computer/models";
import type { SpeechHere, SpeechModelMap } from "@/bindings";
import { CURATED_ASR, type CatalogModel } from "@/lib/models/catalog";

/** Where speech becomes text: on DanyWhere's server or on this computer. */
export type Way = "server" | "local";

/** The server's model for the languages, or none and the languages that
 * keep it from being one. */
export interface ServerPick {
  model: CatalogModel | null;
  missing: string[];
}

/**
 * The server's speech model for `languages` (232), by the server's map of
 * which model writes which language (`map`, `ServerState.speech_models`:
 * the file `speech-models.json` beside its API, the user's 242 a, or the
 * app's own map, in which Parakeet Ultra alone writes while Whisper loses
 * text, his word of ~14:11). Only a model the server writes text with now
 * counts (`offered`, catalog ids), also where a language has an entry of
 * its own. For each language its own entry's models, else those of the
 * map's default that speak it by the catalog; the first model, in the
 * order of the first language and then the others, that writes every
 * language chosen. Without one: no model, and the languages that the model
 * writing the most of them lacks (all of them without a map or a model).
 */
export const serverModelFor = (
  languages: string[],
  offered: readonly string[],
  map: SpeechModelMap | null | undefined,
): ServerPick => {
  if (!map) return { model: null, missing: [...languages] };
  /** The catalog's model the server writes text with under `name`. */
  const writer = (name: string): CatalogModel | undefined => {
    const entry = map.models.find((m) => m.name === name && m.whole);
    if (!entry || !offered.includes(entry.catalog_id)) return undefined;
    return CURATED_ASR.find((m) => m.id === entry.catalog_id);
  };
  /** The models that write `language`, the one to take first first. */
  const writersOf = (language: string): CatalogModel[] => {
    const own =
      map.languages[language] ?? map.languages[languageIdentity(language)];
    const names = own ? (own.whole ?? []) : (map.default.whole ?? []);
    return names
      .map(writer)
      .filter((m): m is CatalogModel => m !== undefined)
      .filter((m) => own !== undefined || modelMatchesLanguage(m, language));
  };
  const writers = languages.map(writersOf);
  const candidates = writers
    .flat()
    .filter((m, index, all) => all.indexOf(m) === index);
  const writes = (m: CatalogModel) =>
    languages.filter((_, index) => writers[index].includes(m));
  const fits = candidates.find((m) => writes(m).length === languages.length);
  if (fits) return { model: fits, missing: [] };
  // The first that writes the most of them.
  const closest = candidates.reduce<CatalogModel | null>(
    (best, m) =>
      best === null || writes(m).length > writes(best).length ? m : best,
    null,
  );
  const written = closest ? writes(closest) : [];
  return {
    model: null,
    missing: languages.filter((l) => !written.includes(l)),
  };
};

/**
 * What the choice starts on (230 b): this computer only where it is strong
 * enough (`strong`, `get_strong_computer`: Gemma 4 12B and Whisper Large v3
 * Turbo fit its graphics together, his words of 2026-12-18), else the
 * server; null while that isn't known, when no card is chosen. This
 * computer wherever the server is known not to write a language chosen
 * (232, for now). Where speech models don't run here (172 a), always the
 * server.
 */
export const preselectedWay = ({
  strong,
  serverMissing,
  speechHere = true,
}: {
  /** This computer is strong enough; null: not known yet. */
  strong: boolean | null;
  serverMissing: string[];
  /** Speech models run on this computer (`speechModelsRunHere`). */
  speechHere?: boolean;
}): Way | null => {
  if (!speechHere) return "server";
  if (serverMissing.length > 0) return "local";
  if (strong === null) return null;
  return strong ? "local" : "server";
};

/** How long the choice waits for the answer whether this computer is
 * strong enough before it starts on the server: no card is chosen until
 * then, so the choice never jumps under the finger. */
export const UNDECIDED_AT_MOST_MS = 3000;

/**
 * Whether speech models run on this computer (`get_speech_here`, the
 * user's 172 a): not on an Intel Mac nor on a processor without AVX2.
 * While it isn't known yet (null), as before.
 */
export const speechModelsRunHere = (here: SpeechHere | null): boolean =>
  here !== "intel_mac" && here !== "without_avx2";

/** The text that says why no speech model runs here; null where they do. */
export const noSpeechReasonKey = (here: SpeechHere | null): string | null => {
  switch (here) {
    case "intel_mac":
      return "onboarding.where.local.intelMac";
    case "without_avx2":
      return "onboarding.where.local.withoutAvx2";
    default:
      return null;
  }
};

/**
 * The way the choice goes: the one `wanted` (clicked, saved or
 * recommended), but this computer's where the server is known not to
 * write a language chosen (`serverLacks`), and always the server's where
 * speech models don't run here (172 a), also when it lacks a language.
 */
export const chosenWayOf = ({
  wanted,
  serverLacks,
  speechHere,
}: {
  wanted: Way;
  serverLacks: string | null;
  speechHere: boolean;
}): Way => {
  if (!speechHere) return "server";
  return serverLacks !== null && wanted === "server" ? "local" : wanted;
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
