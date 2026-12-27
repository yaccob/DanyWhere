// DanyWhere: the notices after a profile was deleted ("Profile “Work”
// deleted. Undo"), one for each within its ten seconds. Like those of the
// word lists (`wordListUndoStore.ts`) they live here and not in the page, so
// another page or profile leaves them where they are. The profile is deleted
// at once; what "Undo" needs is the backend's answer (`profiles/deleted.rs`),
// its keys as marks, kept only here.
import { create } from "zustand";
import type { DeletedProfile } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";
import type { KeptDrafts } from "./scopedDraftStore";
import { nextNoticeId } from "./wordListUndoStore";

export interface ProfileNotice {
  id: number;
  deleted: DeletedProfile;
  /** What was begun on its pages, which went with it. */
  drafts: KeptDrafts;
  /** When it goes, in the window's clock. */
  expiresAt: number;
  /** Its "Undo" is on its way: it isn't offered meanwhile. */
  undoing: boolean;
}

interface ProfileUndoState {
  /** The last one deleted comes last. */
  notices: ProfileNotice[];
  show: (deleted: DeletedProfile, drafts: KeptDrafts) => void;
  hide: (id: number) => void;
  /** Its "Undo" was pressed, or failed: then it is offered again for the
   * time it still has. */
  setUndoing: (id: number, undoing: boolean) => void;
}

export const useProfileUndoStore = create<ProfileUndoState>((set) => ({
  notices: [],
  show: (deleted, drafts) =>
    set(({ notices }) => ({
      notices: [
        ...notices,
        {
          id: nextNoticeId(),
          deleted,
          drafts,
          expiresAt: Date.now() + UNDO_MS,
          undoing: false,
        },
      ],
    })),
  hide: (id) =>
    set(({ notices }) => ({
      notices: notices.filter((notice) => notice.id !== id),
    })),
  setUndoing: (id, undoing) =>
    set(({ notices }) => ({
      notices: notices.map((notice) =>
        notice.id === id ? { ...notice, undoing } : notice,
      ),
    })),
}));
