import { create } from "zustand";
import {
  CHINESE_SCRIPTS,
  suggestedLanguages,
  suggestedScript,
  type ChineseScriptChoice,
} from "@/lib/utils/languageSuggestions";
import type { Way } from "./serverWay";
import {
  freshNames,
  MAX_SETUP_TERMS,
  NAME_STAGES,
  type NamesProgress,
} from "./firstTerms";

export type OnboardingStep =
  | "welcome"
  | "where"
  | "signIn"
  | "permissions"
  | "insertDirectly"
  | "model"
  | "demo"
  | "try"
  | "postProcessSetup"
  | "done";

export const STEP_ORDER: OnboardingStep[] = [
  "welcome",
  // DanyWhere: where speech becomes text, on DanyWhere's server or on this
  // computer (sidecar qa 2026-12-11_1340, the user's 229 a). The server's
  // way signs in instead of downloading a model; this computer's way goes on
  // to the model (`stepsOf`).
  "where",
  "signIn",
  // DanyWhere: the speech model right after the languages its pick depends
  // on, so the chosen download runs while permissions are granted (sidecar
  // qa 2026-11-29_2235). Nothing downloads before it is chosen here.
  "model",
  "permissions",
  // DanyWhere: macOS without Accessibility, in a build with the input method.
  "insertDirectly",
  "demo",
  "try",
  // DanyWhere: setting up post-processing, with "Later" (sidecar qa
  // 2026-11-26_1840, section 5).
  "postProcessSetup",
  "done",
];

/**
 * DanyWhere: the steps of `way`: the server's way signs in and has no
 * speech model step, this computer's way the reverse. Before the choice
 * (null) the steps are this computer's, as they were before the choice
 * existed, so progress saved by an older version resumes where it was.
 */
export const stepsOf = (way: Way | null): OnboardingStep[] =>
  STEP_ORDER.filter((s) => (way === "server" ? s !== "model" : s !== "signIn"));

/** What the flow remembers between screens, and across a relaunch. */
interface Persisted {
  step: OnboardingStep;
  /** Spoken languages (codes), in the order they were picked. */
  languages: string[];
  script: ChineseScriptChoice;
  /** The selected model (catalog id); null means the recommendation. */
  modelId: string | null;
  /** A model picked from the full list: it stays on Model as a fourth row. */
  extraModelId: string | null;
  /** The model being downloaded, or already on disk (catalog id). */
  downloadId: string | null;
  /** Back after the Accessibility relaunch: Permissions says so. */
  welcomeBack: boolean;
  /** Which ways of using the shortcut they've done for real (Try it). */
  lessons: { hold: boolean; tap: boolean };
  /** Set when All set's panel jumps back to a screen; continuing returns here. */
  returnTo: OnboardingStep | null;
  /** Start Handy at login: set on All set, saved when they finish. */
  atLogin: boolean;
  /** DanyWhere: where speech becomes text, as chosen on `where`; null
   * until then (the choice shows what it starts on). */
  way: Way | null;
  /** DanyWhere: the onboarding made the Sharplight server the kind in use,
   * so choosing this computer puts the kind back. */
  kindSet: boolean;
  /** DanyWhere: the names exercise of Try it (`firstTerms.ts`). */
  names: NamesProgress;
  /** DanyWhere: the names and terms entered in the setup, as chips. */
  terms: string[];
  /** DanyWhere: those of them the setup put into the word list, as
   * `save_first_terms` answered last. */
  termsOurs: string[];
}

interface OnboardingState extends Persisted {
  /** Debug preview: no permission prompts, downloads or setting writes. */
  preview: boolean;
  /** The download of `downloadId` stopped (failed, or cut off by a quit). */
  downloadFailed: boolean;

  set: (patch: Partial<Persisted & { downloadFailed: boolean }>) => void;
  setLessons: (patch: Partial<{ hold: boolean; tap: boolean }>) => void;
  /** Start over (a new person, or a preview). */
  reset: (preview: boolean) => void;
}

const STORAGE_KEY = "handy.onboarding";

const fresh = (): Persisted => ({
  step: "welcome",
  languages: suggestedLanguages(),
  script: suggestedScript(),
  modelId: null,
  extraModelId: null,
  downloadId: null,
  welcomeBack: false,
  lessons: { hold: false, tap: false },
  returnTo: null,
  atLogin: true,
  way: null,
  kindSet: false,
  names: freshNames(),
  terms: [],
  termsOurs: [],
});

const isStringList = (v: unknown): v is string[] =>
  Array.isArray(v) && v.every((x) => typeof x === "string");

const isNames = (v: unknown): v is NamesProgress => {
  if (!v || typeof v !== "object") return false;
  const names = v as Record<string, unknown>;
  const textOrNull = (x: unknown) => x === null || typeof x === "string";
  return (
    NAME_STAGES.includes(names.stage as NamesProgress["stage"]) &&
    textOrNull(names.heard) &&
    textOrNull(names.fixed) &&
    typeof names.rightAgain === "boolean"
  );
};

/** Saved progress, field by field: anything malformed starts fresh. */
const load = (): Persisted => {
  const base = fresh();
  try {
    const saved: unknown = JSON.parse(
      localStorage.getItem(STORAGE_KEY) ?? "null",
    );
    if (!saved || typeof saved !== "object") return base;
    const fields = saved as Record<string, unknown>;
    const pick = <K extends keyof Persisted>(
      key: K,
      ok: (v: unknown) => boolean,
    ): Persisted[K] =>
      ok(fields[key]) ? (fields[key] as Persisted[K]) : base[key];
    const isId = (v: unknown) => v === null || typeof v === "string";
    const isBool = (v: unknown) => typeof v === "boolean";
    return {
      step: pick("step", (v) => STEP_ORDER.includes(v as OnboardingStep)),
      languages: pick("languages", isStringList),
      script: pick("script", (v) => CHINESE_SCRIPTS.some((c) => c.id === v)),
      modelId: pick("modelId", isId),
      extraModelId: pick("extraModelId", isId),
      downloadId: pick("downloadId", isId),
      welcomeBack: pick("welcomeBack", isBool),
      returnTo: pick(
        "returnTo",
        (v) => v === null || STEP_ORDER.includes(v as OnboardingStep),
      ),
      atLogin: pick("atLogin", isBool),
      lessons: pick(
        "lessons",
        (v) =>
          !!v &&
          typeof v === "object" &&
          isBool((v as Persisted["lessons"]).hold) &&
          isBool((v as Persisted["lessons"]).tap),
      ),
      way: pick("way", (v) => v === null || v === "server" || v === "local"),
      kindSet: pick("kindSet", isBool),
      names: pick("names", isNames),
      terms: pick(
        "terms",
        (v) => isStringList(v) && v.length <= MAX_SETUP_TERMS,
      ),
      termsOurs: pick("termsOurs", isStringList),
    };
  } catch {
    return base;
  }
};

const save = (state: OnboardingState) => {
  if (state.preview) return;
  const persisted: Persisted = {
    step: state.step,
    languages: state.languages,
    script: state.script,
    modelId: state.modelId,
    extraModelId: state.extraModelId,
    downloadId: state.downloadId,
    welcomeBack: state.welcomeBack,
    lessons: state.lessons,
    returnTo: state.returnTo,
    atLogin: state.atLogin,
    way: state.way,
    kindSet: state.kindSet,
    names: state.names,
    terms: state.terms,
    termsOurs: state.termsOurs,
  };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(persisted));
  } catch {
    // localStorage unavailable: a relaunch starts over, nothing worse
  }
};

/** Forget the flow (it's done, or starting over), saved and in memory. */
export const clearOnboardingProgress = () => {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // ignore
  }
  useOnboardingStore.getState().reset(false);
};

export const useOnboardingStore = create<OnboardingState>()((set, get) => ({
  ...load(),
  preview: false,
  downloadFailed: false,

  set: (patch) => {
    set(patch);
    save(get());
  },
  setLessons: (patch) => {
    set({ lessons: { ...get().lessons, ...patch } });
    save(get());
  },
  reset: (preview) => {
    set({ ...(preview ? fresh() : load()), preview, downloadFailed: false });
  },
}));
