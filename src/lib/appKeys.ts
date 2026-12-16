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
  "clear_collected_text",
  "clear_collected_context",
  "remove_all_collected_context",
] as const;

/** "Remove All Pieces", which "Clear Text" and "Clear Context" took the
 * place of: listed only while it has a combination somebody gave it. */
export const LISTED_WITH_KEYS_ONLY: readonly string[] = [
  "remove_all_collected_context",
];

/** The shortcuts of the pieces (`danywhere_core::context_keys`), which do
 * nothing where no selection can be read on request. */
export const PIECE_BINDINGS: readonly string[] = [
  "add_collected_context",
  "add_collected_text",
  "remove_newest_collected_context",
  "clear_collected_text",
  "clear_collected_context",
  "remove_all_collected_context",
];
