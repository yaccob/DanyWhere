// DanyWhere: the local model offer by computer and language (plan
// "Modellangebot nach Rechner und Sprache", sidecar qa 2026-12-04_1800,
// part D). The backend (`get_local_model_offer`) says per model whether it
// fits this computer and how it did in each of the user's languages; these
// turn that into what the model menu and the setup show. No limits of their
// own: memory and disk come from the backend (Sharplight, or its memory rule
// when the helper didn't answer), and so do the levels of how well a model
// follows spoken instructions (`local_models::view::InstructionLevel`).
import type {
  InstructionLevel,
  LocalModelOffer,
  LocalModelStatus,
  LocalModelUnavailable,
  OfferedModel,
  Shortage,
} from "@/bindings";

/** A translation function, as `useTranslation` gives it. */
export type Translate = (
  key: string,
  options?: Record<string, unknown>,
) => string;

const KEY = "settings.postProcessing.setup.local.offer";

/** UI languages that write a language's name in lower case inside a
 * sentence, where `Intl.DisplayNames` gives it capitalized as a heading
 * ("Alemán", "Немецкий", "Tiếng Đức"). */
const LOWER_CASE_NAMES = new Set([
  "bg",
  "ca",
  "cs",
  "da",
  "es",
  "fr",
  "hu",
  "it",
  "pl",
  "pt",
  "ru",
  "sl",
  "sv",
  "uk",
  "vi",
]);

/** A language's name in the UI language as it stands inside a sentence;
 * a variant names its region in brackets ("Portuguese (Brazil)"), which
 * reads right after a preposition, where an adjective ("Brasilianisches
 * Portugiesisch") would have to be declined. */
export const offerLanguageName = (code: string, uiLanguage: string): string => {
  let name = code;
  try {
    name =
      new Intl.DisplayNames([uiLanguage, "en"], {
        type: "language",
        languageDisplay: "standard",
      }).of(code) ?? code;
  } catch {
    // Not a code Intl knows: the code itself.
  }
  const base = uiLanguage.split("-")[0].toLowerCase();
  return LOWER_CASE_NAMES.has(base)
    ? name.charAt(0).toLocaleLowerCase(uiLanguage) + name.slice(1)
    : name;
};

/** Several items as a list in the UI language ("A, B and C"). */
const list = (items: string[], uiLanguage: string): string =>
  new Intl.ListFormat(uiLanguage, { type: "conjunction" }).format(items);

/** Languages' names as a list in the UI language ("German and Japanese"). */
export const offerLanguageList = (
  codes: readonly string[],
  uiLanguage: string,
): string =>
  list(
    codes.map((code) => offerLanguageName(code, uiLanguage)),
    uiLanguage,
  );

/** The offer's entry for the model `modelId`; none before the backend
 * answered or for a model it doesn't list. */
export const offeredModel = (
  offer: LocalModelOffer | null | undefined,
  modelId: string | null | undefined,
): OfferedModel | null => {
  const id = modelId?.trim();
  if (!offer || !id) return null;
  return offer.models.find((model) => model.model_id === id) ?? null;
};

/** Why a model can't be chosen here: too little memory, graphics memory or
 * disk space as the offer says (replacing the status's memory rule), or
 * another reason the status gives (platform, processor, helper, the
 * helper's plan); `null` where it can. "graphics": a model for the graphics
 * only (Gemma 4 26B-A4B) that Sharplight says runs on the processor only. */
export type LocalModelBlock =
  | "memory"
  | "graphics"
  | "disk"
  | Exclude<LocalModelUnavailable, "too_little_memory">;

/** Whether and why the model menu greys `status` out, with `offered` its
 * entry in the offer: the offer decides memory and disk; without one the
 * status alone, as before. */
export const localModelBlock = (
  status: LocalModelStatus,
  offered: OfferedModel | null,
): LocalModelBlock | null => {
  const unavailable = status.unavailable;
  if (unavailable && unavailable !== "too_little_memory") return unavailable;
  if (offered) {
    if (offered.fits) return null;
    if (offered.fit === "too_little_disk") return "disk";
    // Fits on the processor, but this model is for the graphics only.
    return offered.fit === "cpu" ? "graphics" : "memory";
  }
  return unavailable === "too_little_memory" ? "memory" : null;
};

/** A model too large for this computer's memory. */
export interface TooLarge {
  /** What it needs and what there is; none where the offer counted
   * nothing. */
  shortage: Shortage | null;
  /** It is here and DanyWhere still runs it. */
  usable: boolean;
  /** The largest model that can run here; none when none can. */
  alternative: LocalModelStatus | null;
  /** No other model runs here either; one that only lacks disk space would. */
  noneFits: boolean;
}

const TOO_LARGE: readonly (LocalModelBlock | null)[] = [
  "memory",
  "graphics",
  "does_not_fit",
];

/** Whether `status` is too large for this computer, the one rule of every
 * place that would download it: what `localModelBlock` says of memory,
 * graphics memory and the helper's plan. A full disk is another matter (the
 * download says it itself). `null`: it isn't. */
export const localModelTooLarge = (
  status: LocalModelStatus,
  offer: LocalModelOffer | null | undefined,
  models: readonly LocalModelStatus[],
): TooLarge | null => {
  const offered = offeredModel(offer, status.model_id);
  const blockOf = (model: LocalModelStatus) =>
    localModelBlock(model, offeredModel(offer, model.model_id));
  if (!TOO_LARGE.includes(blockOf(status))) return null;
  const runnable = models.filter(
    (model) =>
      model.model_id !== status.model_id &&
      model.unavailable === null &&
      !TOO_LARGE.includes(blockOf(model)),
  );
  const fitting = runnable.filter((model) => blockOf(model) === null);
  return {
    shortage: offered?.shortage ?? null,
    usable: status.downloaded && status.unavailable === null,
    alternative: fitting.sort((a, b) => b.size_bytes - a.size_bytes)[0] ?? null,
    noneFits: runnable.length === 0,
  };
};

/** The short form of whether a model fits, for its menu entry: "fits this
 * computer" where Sharplight said so, why not where it can't run for memory
 * or disk; nothing where only the memory rule let it through. */
export const fitText = (
  offered: OfferedModel | null,
  block: LocalModelBlock | null,
  t: Translate,
): string | null => {
  if (block === "memory") return t(`${KEY}.tooLittleMemory`);
  if (block === "graphics") return t(`${KEY}.tooLittleGraphicsMemory`);
  if (block === "disk") return t(`${KEY}.tooLittleDisk`);
  if (block === null && offered?.fits) {
    if (offered.fit === "gpu" || offered.fit === "cpu") return t(`${KEY}.fits`);
  }
  return null;
};

/** Whether the model menu lists `status`, with `offered` its entry in the
 * offer and `chosen` the id stored for the provider `local` there: every
 * model the offer offers, as before; one it doesn't (a model for the
 * graphics only that doesn't fit there, Gemma 4 26B-A4B: user, 2026-12-16)
 * only where it is downloaded, partly downloaded, downloading or chosen,
 * greyed out with its reason (`localModelBlock`), as a model that no longer
 * fits is; before the offer answered, every model. */
export const localModelListed = (
  status: LocalModelStatus,
  offered: OfferedModel | null,
  chosen: string | null | undefined,
): boolean =>
  offered === null ||
  offered.offered ||
  status.downloaded ||
  status.downloading ||
  status.partial_bytes > 0 ||
  status.model_id.trim() === (chosen ?? "").trim();

const LEVELS: readonly InstructionLevel[] = ["well", "partly", "hardly"];

/** What the numbers say of a model in the user's languages, one line each
 * (the model menu and the setup show them under its own description):
 * how well it follows spoken instructions in the languages measured
 * ("Follows spoken instructions well in German and hardly in Japanese"),
 * the languages nobody measured yet, and where it cleans up unreliably.
 * A language counts as measured when its numbers are its own, although the
 * factory prompt's may stand in for a prompt language. */
export const offerLines = (
  offered: OfferedModel | null,
  t: Translate,
  uiLanguage: string,
): string[] => {
  if (!offered) return [];
  const byLevel: Record<InstructionLevel, string[]> = {
    well: [],
    partly: [],
    hardly: [],
  };
  const notMeasured: string[] = [];
  const cleansUpBadly: string[] = [];
  for (const language of offered.languages) {
    if (!language.own_numbers || language.level === null) {
      notMeasured.push(language.language);
      continue;
    }
    byLevel[language.level].push(language.language);
    if (!language.cleans_up) cleansUpBadly.push(language.language);
  }
  const lines: string[] = [];
  const levels = LEVELS.filter((level) => byLevel[level].length > 0).map(
    (level) =>
      t(`${KEY}.${level}`, {
        languages: offerLanguageList(byLevel[level], uiLanguage),
      }),
  );
  if (levels.length > 0) {
    lines.push(t(`${KEY}.instructions`, { levels: list(levels, uiLanguage) }));
  }
  if (notMeasured.length > 0) {
    lines.push(
      t(`${KEY}.notMeasured`, {
        languages: offerLanguageList(notMeasured, uiLanguage),
      }),
    );
  }
  if (cleansUpBadly.length > 0) {
    lines.push(
      t(`${KEY}.cleansUpBadly`, {
        languages: offerLanguageList(cleansUpBadly, uiLanguage),
      }),
    );
  }
  return lines;
};

/** What the setup reads of the offer: the model it suggests, or why there
 * is none ("memory", "disk", or "languages" with those no model that fits
 * cleans up reliably); `undefined` while the backend hasn't said. */
export type LocalOffer =
  | { model: string }
  | { model: null; why: "memory" | "disk" | "languages"; languages: string[] };

export const localOfferOf = (
  offer: LocalModelOffer | null | undefined,
): LocalOffer | undefined => {
  if (!offer) return undefined;
  if (offer.suggested) return { model: offer.suggested };
  // A model nobody measured (Gemma 4 26B-A4B on this computer) says
  // nothing about the languages.
  const fitting = offer.models.filter(
    (model) =>
      model.fits && model.languages.some((judged) => judged.cleanup !== null),
  );
  if (fitting.length > 0) {
    // Some fit, none cleans up reliably: the languages none of them does.
    const languages = offer.user_languages.filter((language) =>
      fitting.every(
        (model) =>
          !model.languages.find((judged) => judged.language === language)
            ?.cleans_up,
      ),
    );
    return {
      model: null,
      why: "languages",
      languages: languages.length > 0 ? languages : offer.user_languages,
    };
  }
  // Freeing disk space would let one in: say that rather than memory.
  const disk = offer.models.some((model) => model.fit === "too_little_disk");
  return { model: null, why: disk ? "disk" : "memory", languages: [] };
};

/** The setup's reason for suggesting the offer's model: "Suggested for this
 * computer and for dictating in German." */
export const suggestedForText = (
  offer: LocalModelOffer,
  t: Translate,
  uiLanguage: string,
): string =>
  t(`${KEY}.suggestedFor`, {
    languages: offerLanguageList(offer.user_languages, uiLanguage),
  });
