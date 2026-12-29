/**
 * DanyWhere: what runs once a step of a workflow ran, by the rules file, in its
 * words: `none`, `secret`, `text` or `instruction`. The one place in the window
 * that reads it: the picture, the page's forms and what a key is called go by
 * it.
 */
import rules from "../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";

/** Undefined where `action` leaves it as it is. */
export const recordingAfter = (action: string): string | undefined => {
  const changes = rules.effects.find(({ id }) => id === action)?.cases[0]
    .changes;
  return changes && "recording" in changes ? changes.recording : undefined;
};
