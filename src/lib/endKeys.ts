import type {
  AppendPart,
  EndKey,
  EndKeyInsertion,
  LLMPrompt,
  PostProcessMode,
} from "../bindings";
import { partWords } from "./appendText";
import type { OSType } from "./utils/keyboard";

/**
 * DanyWhere: the end shortcuts (end_keys.rs, qa 2026-11-22_2134). A
 * recording ends with one of them; each has a key combination of its own
 * and says what is appended and whether earlier dictations go along as
 * context, which counts only when the dictation is post-processed. Hold and
 * instruction shortcuts have the same shape (qa 2026-11-26_1810; the start,
 * hold and instruction shortcuts' own helpers: `startKeys.ts`). Whether a
 * dictation is post-processed the profile's mode decides; with "On Request"
 * an instruction shortcut or the box "Post-process" of the end or hold
 * shortcut it ends with asks for it (sidecar qa 2026-12-06_0545, question
 * 1 (a)). These helpers keep the editor a controlled component: it gets a
 * list and gives back a changed one.
 */

/** Writes a stored combination as the shortcut controls do
 * (`formatKeyCombination` with the system and the interface's language). */
export type FormatShortcut = (keys: string) => string;

/** The name to show: its own, or else its combination, which it follows
 * (also the interface's language). */
export const endKeyName = (end: EndKey, formatShortcut: FormatShortcut) =>
  end.name.trim() !== "" ? end.name : formatShortcut(end.shortcut);

/** What to store for a typed name: nothing ("no own name") when it is
 * blank or just the name it follows without one (`followed`: the
 * combination, or for a hold shortcut "<keys> held"), else the name. */
export const nameToStore = (typed: string, followed: string): string => {
  const name = typed.trim();
  return name === "" || name === followed.trim() ? "" : name;
};

/** A new entry with combination `shortcut` for `existing`, with an id none
 * has, no own name and the collected context on (as the backend's
 * `EndKey::default`): an end shortcut (`end_<now>`) or, with `prefix`
 * "hold" or "instruction", a hold (`hold_<now>`) or instruction shortcut
 * (`instruction_<now>`). */
export const newEndKey = (
  existing: readonly { id: string }[],
  shortcut: string,
  now: number,
  prefix = "end",
): EndKey => {
  const ids = new Set(existing.map((end) => end.id));
  let id = `${prefix}_${now}`;
  for (let n = 2; ids.has(id); n += 1) id = `${prefix}_${now}_${n}`;
  return {
    id,
    name: "",
    shortcut,
    append_text: "",
    send_context: false,
    post_processes: false,
    prompt_id: "",
    send_collected_context: true,
  };
};

/** `list` with entry `id` changed by `change`. */
export const updateEndKey = <T extends { id: string }>(
  list: readonly T[],
  id: string,
  change: Partial<T>,
): T[] => list.map((end) => (end.id === id ? { ...end, ...change } : end));

/** `list` without entry `id`. */
export const removeEndKey = <T extends { id: string }>(
  list: readonly T[],
  id: string,
): T[] => list.filter((end) => end.id !== id);

/** Whether an entry of `list` may go: one must stay, so that a recording
 * can always be ended. */
export const canRemove = (list: readonly EndKey[]): boolean => list.length > 1;

/** Whether two stored combinations are the same, compared without spacing
 * and case; a side (`ctrl_left`) is another combination. */
export const sameKeys = (a: string, b: string): boolean => {
  const normal = (keys: string) =>
    keys
      .split("+")
      .map((part) => part.trim().toLowerCase())
      .join("+");
  return normal(a) === normal(b);
};

/** The translation key for a refusal of the end shortcuts' own codes, if
 * it is one. */
export const endKeyErrorKey = (error: string): string | null => {
  if (error.includes("end-key-needs-shortcut:"))
    return "settings.endKeys.errors.needsShortcut";
  if (error.includes("end-key-shortcut-twice:"))
    return "settings.endKeys.errors.shortcutTwice";
  if (error.includes("end-key-last")) return "settings.endKeys.errors.last";
  if (error.includes("end-key-cannot-end"))
    return "settings.endKeys.errors.cannotEnd";
  return null;
};

/** What [`postProcessingOn`] reads: a profile's values, the defaults' or
 * the flat values in use. */
export interface PostProcessSwitch {
  post_process_mode?: PostProcessMode | null;
}

/** Whether a dictation with `values` may post-process: their mode isn't
 * "never" (qa 2026-11-26_1810, "Schnittstelle Phase 2"). With
 * "with_instruction_key" a dictation is post-processed once an instruction
 * shortcut was pressed in it, with "always" every one. A mode not known
 * counts as "never", so nothing goes out. */
export const postProcessingOn = (values: PostProcessSwitch): boolean =>
  values.post_process_mode === "with_instruction_key" ||
  values.post_process_mode === "always";

/** What the box "Post-process" of an end or hold shortcut does under a
 * level's `mode` (sidecar qa 2026-12-06_0545, section 3): it counts only
 * with "On Request" (`with_instruction_key`); with "Never" (and a mode not
 * known, which counts as "Never") and "Always" the mode decides alone, so
 * the box is greyed out and `hint` says why. */
export const postProcessBox = (
  mode: PostProcessMode | null | undefined,
): { counts: boolean; hint: string | null } => {
  if (mode === "with_instruction_key") return { counts: true, hint: null };
  if (mode === "always")
    return { counts: false, hint: "settings.endKeys.postProcessAlways" };
  return { counts: false, hint: "settings.endKeys.postProcessNever" };
};

/** Whether a dictation that ends with the end or hold shortcut `entry` is
 * post-processed without an instruction shortcut, under a level's `mode`:
 * with "On Request" its box says, with "Always" every one is, with "Never"
 * (and a mode not known) none. Its row marks this (user, 2026-12-06: the
 * row showed only Context, which counts only with post-processing). */
export const endKeyPostProcesses = (
  mode: PostProcessMode | null | undefined,
  entry: { post_processes: boolean },
): boolean =>
  mode === "always" ||
  (mode === "with_instruction_key" && entry.post_processes);

/** Whether context can go along with a dictation that ends with a
 * shortcut: "yes", "after_instruction" (only once an instruction shortcut
 * was pressed in it) or "never". */
export type ContextReach = "yes" | "after_instruction" | "never";

/**
 * DanyWhere: whether "Send Context" and "Send Collected Context" of `entry`,
 * an end, hold or instruction shortcut (`kind`) of a level, can have an
 * effect, under the level's `mode` and with its `instructionKeys`. Context
 * goes along only with post-processing (`dictation_snapshot::build` in the
 * core): never with "Never" (and a mode not known); always with "Always";
 * with "On Request" where the shortcut asks for it (its box "Post-process",
 * or an instruction shortcut, which always asks), else only after an
 * instruction shortcut, so only where the level has one with a key
 * combination. The table `context_reach_cases.json` in the core holds the
 * cases, which the core's test of what a dictation sends reads too.
 */
export const contextReach = (
  mode: PostProcessMode | null | undefined,
  kind: "end" | "hold" | "instruction",
  entry: { post_processes: boolean },
  instructionKeys: readonly { shortcut: string }[],
): ContextReach => {
  if (mode === "always") return "yes";
  if (mode !== "with_instruction_key") return "never";
  if (kind === "instruction" || entry.post_processes) return "yes";
  return instructionKeys.some((key) => key.shortcut.trim() !== "")
    ? "after_instruction"
    : "never";
};

/** DanyWhere: the translation key of the hint next to "Send Context" on
 * `os`, which says where the selected text goes along (sidecar qa
 * 2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen, way D): on macOS
 * with Accessibility wherever DanyWhere can read it; `withoutAccessibility`
 * (the mode without it) only from fields one can type into, once DanyWhere's
 * input source is added; elsewhere not yet, so the hint names only earlier
 * dictations (`selected_text::wanted` in the backend). */
export const sendContextHintKey = (
  os: string,
  withoutAccessibility: boolean,
): string => {
  if (os !== "macos") return "settings.endKeys.sendContextHintWithoutSelection";
  return withoutAccessibility
    ? "settings.endKeys.sendContextHintWithoutAccessibility"
    : "settings.endKeys.sendContextHint";
};

/** DanyWhere: the translation key of the line under an end shortcut that
 * says how its text gets in on macOS without Accessibility, by the way the
 * backend found (`dictation_key_inserts::end_key_insertions`); none for any
 * other way (sidecar qa 2026-12-01_1125_auftrag-markierung-ohne-
 * bedienungshilfen, question 3). */
export const endKeyInsertionKey = (
  insertion: EndKeyInsertion | undefined,
): string | null => {
  switch (insertion) {
    case "service":
      return "settings.endKeys.insertsThroughService";
    case "input_source":
      return "settings.endKeys.insertsThroughInputSource";
    case "waits_for_insert_last":
      return "settings.endKeys.waitsForInsertLast";
    default:
      return null;
  }
};

/** The prompt a step "Post-process" goes with: only the profile's, one of
 * the library by its name, one that was deleted since, or one whose text is
 * empty, which the backend skips as a deleted one (`end_steps::key_prompt`). */
export type StepPrompt =
  | { kind: "profile" }
  | { kind: "library"; name: string }
  | { kind: "missing" }
  | { kind: "empty"; name: string };

/** One step of what follows an end, as its row shows it. */
export type EndStepShown =
  | { kind: "post_process"; prompt: StepPrompt }
  | { kind: "insert" }
  | { kind: "part"; part: AppendPart };

/** The prompt of `library` that `entry` post-processes with, as a step
 * says it: only with its box "Post-process" and an id (`key_prompt`). */
const stepPrompt = (
  entry: Pick<EndKey, "post_processes" | "prompt_id">,
  library: readonly LLMPrompt[],
): StepPrompt => {
  const id = (entry.prompt_id ?? "").trim();
  if (!entry.post_processes || id === "") return { kind: "profile" };
  const found = library.find((prompt) => prompt.id === id);
  if (!found) return { kind: "missing" };
  return found.prompt.trim() === ""
    ? { kind: "empty", name: found.name }
    : { kind: "library", name: found.name };
};

/**
 * DanyWhere: what follows `entry`, an end or hold shortcut, under a
 * level's `mode`, as a sequence of steps (user, 2026-12-11, questions 271 a
 * and 272 a, stage 1 of the workflows): post-processing where
 * [`endKeyPostProcesses`] says so, with the end's prompt of `library` in a
 * spoken instruction's place; then the insertion; then each part of what
 * is appended (`parts`, as Rust composes the "Append" value), the text
 * before the key presses. The one order the delivery runs (276 a); the
 * same rule as the backend's `end_steps::steps_of`, kept in step by hand.
 */
export const endSteps = (
  mode: PostProcessMode | null | undefined,
  entry: Pick<EndKey, "post_processes" | "prompt_id">,
  parts: readonly AppendPart[],
  library: readonly LLMPrompt[],
): EndStepShown[] => [
  ...(endKeyPostProcesses(mode, entry)
    ? [
        {
          kind: "post_process" as const,
          prompt: stepPrompt(entry, library),
        },
      ]
    : []),
  { kind: "insert" as const },
  ...parts.map((part) => ({ kind: "part" as const, part })),
];

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** One step in words, with a capital letter (`locale`): "Post-process:
 * Auf Englisch", "Insert", "The ↩ key". */
export const endStepWords = (
  step: EndStepShown,
  t: Translate,
  os: OSType,
  locale?: string,
): string => {
  switch (step.kind) {
    case "insert":
      return t("settings.endKeys.steps.insert");
    case "part": {
      const words = partWords(step.part, t, os);
      return words.charAt(0).toLocaleUpperCase(locale) + words.slice(1);
    }
    case "post_process":
      switch (step.prompt.kind) {
        case "profile":
          return t("settings.endKeys.steps.postProcess");
        case "library":
          return t("settings.endKeys.steps.postProcessWith", {
            prompt: step.prompt.name,
          });
        case "missing":
          return t("settings.endKeys.steps.promptMissing");
        case "empty":
          return t("settings.endKeys.steps.promptEmpty", {
            prompt: step.prompt.name,
          });
      }
  }
};

/** The steps in words in one line, joined by the language's arrow:
 * "Post-process: Auf Englisch ▸ Insert ▸ The ↩ key". */
export const endStepsLine = (
  steps: EndStepShown[],
  t: Translate,
  os: OSType,
  locale?: string,
): string =>
  steps
    .map((step) => endStepWords(step, t, os, locale))
    .join(t("settings.endKeys.steps.separator"));
