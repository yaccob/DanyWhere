// DanyWhere: the notices after a named word list was deleted ("List “Names”
// deleted. Undo"), one for each list within its ten seconds. Like the ones
// above History's list (`historyClearStore.ts`) they live here and not in
// the page, so another page or profile leaves them where they are. The list
// is deleted at once; what "Undo" needs is the backend's answer
// (`word_lists/deleted.rs`), kept only here.
import { create } from "zustand";
import type { DeletedWordList } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";

export interface WordListNotice {
  id: number;
  deleted: DeletedWordList;
  /** When it goes, in the window's clock. */
  expiresAt: number;
}

interface WordListUndoState {
  /** The last one deleted comes last. */
  notices: WordListNotice[];
  show: (deleted: DeletedWordList) => void;
  hide: (id: number) => void;
}

let lastId = 0;

/** The id of the next notice, here and in `valueUndoStore.ts`: of two the
 * greater one is about the later change. */
export const nextNoticeId = (): number => ++lastId;

export const useWordListUndoStore = create<WordListUndoState>((set) => ({
  notices: [],
  show: (deleted) =>
    set(({ notices }) => ({
      notices: [
        ...notices,
        { id: nextNoticeId(), deleted, expiresAt: Date.now() + UNDO_MS },
      ],
    })),
  hide: (id) =>
    set(({ notices }) => ({
      notices: notices.filter((notice) => notice.id !== id),
    })),
}));
