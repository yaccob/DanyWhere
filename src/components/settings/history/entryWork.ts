// DanyWhere: what the user has under way in History's entries: the version
// chosen, a correction being typed, an instruction of one's own. It belongs
// to the page, not to an entry's row or view, which come and go: beside the
// list another entry takes the view's place, in the list an entry is closed,
// and a search or a filter hides whole rows. What was being typed waits
// here until its entry shows again. The page left, it is gone.
import type { StepName } from "@/bindings";
import { type DraftHolder, draftsChanged } from "@/lib/heldDrafts";
import type { TextMatcher } from "./historySearch";

export interface EntryWork {
  /** The version the user chose on the track (null: the top), and the
   * search during which they chose it: during that search the entry keeps
   * their choice instead of showing the version that matches. */
  chosen: number | null;
  switchedIn: TextMatcher | null;
  /** The version being corrected (null: none), and the text so far. */
  editing: number | null;
  draft: string;
  /** That version's text as the correction began, what is stored of it, and
   * what made it: saving means this one, wherever it is by then. */
  stored: string;
  steps: readonly StepName[];
  /** Whether the field for an instruction of one's own is open, and what
   * stands in it. */
  instructing: boolean;
  instruction: string;
  /** The one the job under way was sent with, for its field to have again
   * should the version it was for be gone (empty: none). */
  sent: string;
}

export const NO_WORK: EntryWork = {
  chosen: null,
  switchedIn: null,
  editing: null,
  draft: "",
  stored: "",
  steps: [],
  instructing: false,
  instruction: "",
  sent: "",
};

/** The work of every entry of the page. An entry hears of its own only
 * (`useSyncExternalStore`), so a key pressed in one draws no other. */
export class EntryWorks implements DraftHolder {
  private readonly works = new Map<number, EntryWork>();
  private readonly told = new Map<number, Set<() => void>>();

  of(id: number): EntryWork {
    return this.works.get(id) ?? NO_WORK;
  }

  change(id: number, change: Partial<EntryWork>): void {
    this.works.set(id, { ...this.of(id), ...change });
    this.tell(id);
    draftsChanged();
  }

  /** The entry was deleted. */
  forget(id: number): void {
    if (!this.works.delete(id)) return;
    this.tell(id);
    draftsChanged();
  }

  /** Whether an entry holds a correction that differs from what is stored,
   * or an instruction, neither saved nor sent: whether it shows or not. */
  holdsDraft(): boolean {
    return [...this.works.values()].some(
      (work) =>
        (work.editing !== null && work.draft.trim() !== work.stored.trim()) ||
        (work.instructing && work.instruction.trim() !== ""),
    );
  }

  subscribe(id: number, tell: () => void): () => void {
    const of = this.told.get(id) ?? new Set();
    this.told.set(id, of.add(tell));
    return () => {
      of.delete(tell);
      if (of.size === 0) this.told.delete(id);
    };
  }

  private tell(id: number): void {
    for (const tell of [...(this.told.get(id) ?? [])]) tell();
  }
}
