import type { EndKey, EndKeyInsertion, PostProcessMode } from "../bindings";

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
 * has and no own name: an end shortcut (`end_<now>`) or, with `prefix`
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
