/**
 * DanyWhere: the workflow's defaults as the page "Workflow" shows them on
 * six tabs (W11). They are a view: the layer's 43 values
 * (`danywhere_core::workflow::step_values::PARAMETERS`), read and written
 * as the other pages read and write them (`set_profile_value`), and the
 * workflow's own defaults, whether earlier dictations go along and what
 * becomes of the pieces, with its hold time (`edit_workflow`). Each row
 * says which tab it is on, how it is changed and when it has no effect,
 * with the reason the page names. Pure: the component gives it the values.
 */
import type { OSType } from "@/lib/utils/keyboard";

export type DefaultsTab =
  | "recording"
  | "recognize"
  | "postProcess"
  | "insert"
  | "pieces"
  | "time";

export const DEFAULTS_TABS: readonly DefaultsTab[] = [
  "recording",
  "recognize",
  "postProcess",
  "insert",
  "pieces",
  "time",
];

/** How a value is changed on the page: a switch, a choice, a number, a
 * text, words separated by commas (a list of words of its own, the
 * factory's `null` back by "From the Factory"), or on the page it is
 * changed on today (a list, a value per provider, the prompts). */
export type RowKind = "bool" | "select" | "number" | "text" | "words" | "page";

/** A value of the workflow's own (not one of the layer's 43). */
export type WorkflowValue =
  | "earlier_dictations"
  | "text_along"
  | "text_after"
  | "context_along"
  | "context_after"
  | "hold_ms";

/** When a value has an effect: another value of the page (`field`) in
 * `is`, not in `isNot`, a list not empty, or a list holding `has`; else it
 * is grey, with the sentence `settings.workflow.defaults.why.<why>`. */
export interface Condition {
  field: string;
  is?: readonly unknown[];
  isNot?: readonly unknown[];
  nonEmpty?: true;
  has?: string;
  why: string;
}

export interface NumberShape {
  min: number;
  max: number;
  step: number;
  /** Stored value × scale = the shown value (ms shown as s). */
  scale?: number;
  /** The unit's key under `settings.workflow.defaults.units`. */
  unit?: string;
}

export interface DefaultsRow {
  /** The layer's field, or the workflow's own value. */
  field: string;
  tab: DefaultsTab;
  kind: RowKind;
  /** Of the workflow, not of the layer. */
  workflow?: WorkflowValue;
  /** The systems it exists on; all where none. */
  os?: readonly OSType[];
  /** Shown only on a laptop (`is_laptop`, a Mac with a lid). */
  laptop?: true;
  /** A list that belongs to a profile, as on the page it is changed on: the
   * defaults show it only while they still hold some, without its hint. */
  profileOnly?: true;
  when?: readonly Condition[];
  number?: NumberShape;
  /** Its own name under `settings.workflow.defaults.labels`, where the
   * page names it otherwise than the app's other pages. */
  ownLabel?: string;
  /** Its explanation under `settings.workflow.defaults.hints`. */
  hint?: string;
}

const AUDIO: Condition = {
  field: "audio_feedback",
  is: [true],
  why: "audioFeedback",
};
const AUTO: Condition = {
  field: "selected_language",
  is: ["auto"],
  why: "autoLanguage",
};
const CONTEXT: Condition = {
  field: "earlier_dictations",
  is: [true],
  why: "sendContext",
};

export const DEFAULTS_ROWS: readonly DefaultsRow[] = [
  // Recording.
  { field: "selected_microphone", tab: "recording", kind: "select" },
  { field: "selected_channel", tab: "recording", kind: "page" },
  {
    field: "clamshell_microphone",
    tab: "recording",
    kind: "select",
    os: ["macos"],
    laptop: true,
  },
  { field: "audio_feedback", tab: "recording", kind: "bool" },
  {
    field: "audio_feedback_volume",
    tab: "recording",
    kind: "number",
    when: [AUDIO],
    number: { min: 0, max: 100, step: 1, scale: 100, unit: "percent" },
  },
  { field: "sound_theme", tab: "recording", kind: "select", when: [AUDIO] },
  {
    field: "selected_output_device",
    tab: "recording",
    kind: "select",
    when: [AUDIO],
  },
  { field: "mute_while_recording", tab: "recording", kind: "bool" },
  { field: "raise_microphone_level", tab: "recording", kind: "bool" },
  { field: "airpods_mode", tab: "recording", kind: "bool", os: ["macos"] },
  { field: "overlay_style", tab: "recording", kind: "select" },
  {
    field: "overlay_position",
    tab: "recording",
    kind: "select",
    when: [{ field: "overlay_style", isNot: ["none"], why: "noOverlay" }],
  },
  {
    field: "live_preview_beside_model",
    tab: "recording",
    kind: "bool",
    when: [{ field: "overlay_style", is: ["live"], why: "liveOverlay" }],
  },
  { field: "vad_enabled", tab: "recording", kind: "bool" },

  // Recognize.
  { field: "selected_model", tab: "recognize", kind: "select" },
  { field: "selected_language", tab: "recognize", kind: "select" },
  { field: "spoken_languages", tab: "recognize", kind: "page" },
  {
    field: "language_detection",
    tab: "recognize",
    kind: "select",
    when: [AUTO],
  },
  {
    field: "language_detection_window_secs",
    tab: "recognize",
    kind: "number",
    when: [AUTO],
    number: { min: 2, max: 30, step: 1, unit: "seconds" },
  },
  {
    field: "translate_to_english",
    tab: "recognize",
    kind: "bool",
    when: [{ field: "model_translates", is: [true], why: "noTranslation" }],
  },
  {
    field: "chinese_script",
    tab: "recognize",
    kind: "select",
    when: [{ field: "spoken_languages", has: "zh", why: "chinese" }],
  },
  {
    field: "custom_words",
    tab: "recognize",
    kind: "page",
    ownLabel: "customWords",
  },
  {
    field: "profile_words",
    tab: "recognize",
    kind: "page",
    profileOnly: true,
    hint: "profileWords",
  },
  { field: "word_lists", tab: "recognize", kind: "page" },
  {
    field: "active_word_list_id",
    tab: "recognize",
    kind: "select",
    when: [{ field: "word_lists", nonEmpty: true, why: "noWordList" }],
    hint: "activeWordList",
  },
  { field: "filler_word_removal_enabled", tab: "recognize", kind: "bool" },
  {
    field: "custom_filler_words",
    tab: "recognize",
    kind: "words",
    when: [
      {
        field: "filler_word_removal_enabled",
        is: [true],
        why: "fillerWords",
      },
    ],
  },
  { field: "long_form_chunking", tab: "recognize", kind: "bool" },

  // Post-process.
  { field: "post_process_provider_id", tab: "postProcess", kind: "select" },
  { field: "post_process_models", tab: "postProcess", kind: "page" },
  { field: "post_process_efforts", tab: "postProcess", kind: "page" },
  { field: "post_process_prompt_order", tab: "postProcess", kind: "page" },
  {
    field: "post_process_timeout_secs",
    tab: "postProcess",
    kind: "number",
    number: { min: 5, max: 600, step: 1, unit: "seconds" },
  },
  {
    field: "earlier_dictations",
    tab: "postProcess",
    kind: "bool",
    workflow: "earlier_dictations",
    ownLabel: "earlierDictations",
    hint: "earlierDictations",
  },
  {
    field: "context_max_entries",
    tab: "postProcess",
    kind: "number",
    when: [CONTEXT],
    number: { min: 1, max: 20, step: 1 },
  },
  {
    field: "context_char_budget",
    tab: "postProcess",
    kind: "number",
    when: [CONTEXT],
    number: { min: 200, max: 20000, step: 100 },
  },
  {
    field: "context_age_limit_minutes",
    tab: "postProcess",
    kind: "number",
    when: [CONTEXT],
    number: { min: 1, max: 1440, step: 1, unit: "minutes" },
  },
  {
    field: "context_scope",
    tab: "postProcess",
    kind: "select",
    when: [CONTEXT],
  },

  // Insert.
  { field: "paste_method", tab: "insert", kind: "select" },
  {
    field: "typing_tool",
    tab: "insert",
    kind: "select",
    os: ["linux"],
    when: [{ field: "paste_method", is: ["direct"], why: "direct" }],
  },
  {
    field: "external_script_path",
    tab: "insert",
    kind: "text",
    os: ["linux"],
    when: [
      { field: "paste_method", is: ["external_script"], why: "externalScript" },
    ],
  },
  { field: "clipboard_handling", tab: "insert", kind: "select" },
  {
    field: "clipboard_notice_ms",
    tab: "insert",
    kind: "number",
    number: { min: 0, max: 30, step: 0.5, scale: 0.001, unit: "seconds" },
  },
  { field: "done_sound", tab: "insert", kind: "bool", when: [AUDIO] },

  // Pieces: the workflow's, once for the whole workflow.
  {
    field: "text_along",
    tab: "pieces",
    kind: "bool",
    workflow: "text_along",
    ownLabel: "textAlong",
    hint: "textAlong",
  },
  {
    field: "text_after",
    tab: "pieces",
    kind: "select",
    workflow: "text_after",
    ownLabel: "textAfter",
    hint: "textAfter",
    when: [{ field: "text_along", is: [true], why: "textAlong" }],
  },
  {
    field: "context_along",
    tab: "pieces",
    kind: "bool",
    workflow: "context_along",
    ownLabel: "contextAlong",
    hint: "contextAlong",
  },
  {
    field: "context_after",
    tab: "pieces",
    kind: "select",
    workflow: "context_after",
    ownLabel: "contextAfter",
    hint: "contextAfter",
    when: [{ field: "context_along", is: [true], why: "contextAlong" }],
  },

  // Time.
  {
    field: "hold_ms",
    tab: "time",
    kind: "number",
    workflow: "hold_ms",
    ownLabel: "holdMs",
    hint: "holdMs",
    number: { min: 50, max: 3000, step: 50, unit: "ms" },
  },
];

/** What becomes of pieces after use, as the file names it. */
export const PIECE_AFTER = ["disabled", "removed", "kept"] as const;

/** Whether `row` is shown on `os` (and a laptop where required). */
export const rowShown = (
  row: DefaultsRow,
  os: OSType,
  laptop = false,
): boolean => (!row.os || row.os.includes(os)) && (!row.laptop || laptop);

/** The rows on `os`, in the table's order; rows that need a laptop appear
 * only once `laptop` is true. */
export const rowsOn = (os: OSType, laptop = false): DefaultsRow[] =>
  DEFAULTS_ROWS.filter((row) => rowShown(row, os, laptop));

/** The row of a layer's value `field`, where the defaults have one. */
export const defaultsRowOf = (field: string): DefaultsRow | undefined =>
  DEFAULTS_ROWS.find((row) => row.field === field && !row.workflow);

/** Whether a layer's `field` is hidden on `os` / `laptop` because its row
 * in `DEFAULTS_ROWS` has no effect on this computer. */
export const isFieldHiddenOn = (
  field: string,
  os: OSType,
  laptop = false,
): boolean => {
  const row = defaultsRowOf(field);
  return row !== undefined && !rowShown(row, os, laptop);
};

/** The reason `row` has no effect with `values`, or null where it has. */
export const greyReason = (
  row: DefaultsRow,
  values: Readonly<Record<string, unknown>>,
): string | null => {
  for (const condition of row.when ?? []) {
    const value = values[condition.field];
    const holds =
      (condition.is === undefined || condition.is.includes(value)) &&
      (condition.isNot === undefined || !condition.isNot.includes(value)) &&
      (condition.nonEmpty === undefined ||
        (Array.isArray(value) && value.length > 0)) &&
      (condition.has === undefined ||
        (Array.isArray(value) && value.includes(condition.has)));
    if (!holds) return condition.why;
  }
  return null;
};

/** Whether two values are the same, a list or a map whole. */
export const sameAs = (a: unknown, b: unknown): boolean =>
  JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
