// DanyWhere: the notices after single words were removed from a word list
// ("Removed: “Sayuri” and “Jakob” Undo"). Like those of a deleted list
// (`wordListUndoStore.ts`) they live here and not in the page, so another
// page or profile leaves them where they are. Words removed from the same
// list while its notice shows join it, and its ten seconds begin anew: one
// click takes back what was cleared out in one go. What "Undo" needs is the
// backend's answer (`word_lists/removed.rs`), kept only here.
import { create } from "zustand";
import type { RemovedWords } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";
import { nextNoticeId } from "./wordListUndoStore";

export interface RemovedWordsNotice {
  id: number;
  removed: RemovedWords;
  /** When it goes, in the window's clock. */
  expiresAt: number;
  /** Its "Undo" is on its way: it isn't offered meanwhile. */
  undoing: boolean;
}

interface RemovedWordsState {
  /** The last one shown first comes last. */
  notices: RemovedWordsNotice[];
  /** Shows `removed`, in place of the notice `id` whose words it holds too;
   * as one of its own where that is gone. */
  show: (removed: RemovedWords, id?: number) => void;
  hide: (id: number) => void;
  /** The notice `id` is about `removed` from now on; its time goes on. */
  replace: (id: number, removed: RemovedWords) => void;
  /** Its "Undo" was pressed, or failed: then it is offered again for the
   * time it still has. */
  setUndoing: (id: number, undoing: boolean) => void;
}

export const useRemovedWordsStore = create<RemovedWordsState>((set) => ({
  notices: [],
  show: (removed, id) =>
    set((state) => {
      // One that is hidden, since its list is gone, ends unseen.
      const now = Date.now();
      const notices = state.notices.filter(
        (notice) => notice.id === id || notice.expiresAt > now,
      );
      const expiresAt = now + UNDO_MS;
      return {
        notices: notices.some((notice) => notice.id === id)
          ? notices.map((notice) =>
              notice.id === id ? { ...notice, removed, expiresAt } : notice,
            )
          : [
              ...notices,
              { id: nextNoticeId(), removed, expiresAt, undoing: false },
            ],
      };
    }),
  hide: (id) =>
    set(({ notices }) => ({
      notices: notices.filter((notice) => notice.id !== id),
    })),
  replace: (id, removed) =>
    set(({ notices }) => ({
      notices: notices.map((notice) =>
        notice.id === id ? { ...notice, removed } : notice,
      ),
    })),
  setUndoing: (id, undoing) =>
    set(({ notices }) => ({
      notices: notices.map((notice) =>
        notice.id === id ? { ...notice, undoing } : notice,
      ),
    })),
}));
