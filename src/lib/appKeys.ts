// DanyWhere: the shortcuts of the whole app (`danywhere_core::app_keys`):
// the same in every profile, kept once in the app's bindings, never in the
// defaults' or a profile's values.

/** Their ids, in the order Application settings › General shows them. */
export const APP_BINDINGS = [
  "paste_last_transcript",
  "copy_last_transcript",
  "cycle_profile",
  "toggle_profile_auto",
  "add_collected_context",
  "add_collected_text",
  "remove_newest_collected_context",
  "remove_all_collected_context",
] as const;

/** The shortcuts of the pieces (`danywhere_core::context_keys`), which do
 * nothing where no selection can be read on request. */
export const PIECE_BINDINGS: readonly string[] = [
  "add_collected_context",
  "add_collected_text",
  "remove_newest_collected_context",
  "remove_all_collected_context",
];
