/**
 * DanyWhere: whether the diagram of the page "Workflow" is drawn compact, a key
 * tapped or held as one (user, 2026-12-30). It is how the window shows a
 * workflow, never a part of it, and is remembered as History's view is.
 */
import { browserStorage } from "../history/historyRow";

const COMPACT_STORAGE_KEY = "danywhere.workflow.compact";

/** As it was chosen last; false where nothing was or the storage refuses. */
export const readCompact = (): boolean => {
  try {
    return browserStorage()?.getItem(COMPACT_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
};

/** Remembers it; a storage that refuses only forgets it. */
export const writeCompact = (compact: boolean): void => {
  try {
    browserStorage()?.setItem(COMPACT_STORAGE_KEY, String(compact));
  } catch {
    // Not remembered; the page works all the same.
  }
};
