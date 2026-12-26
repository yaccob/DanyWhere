// DanyWhere: the notices after a prompt was deleted or changed, or a draft
// of one discarded ("Prompt “Email” deleted. Undo"), one for each within its
// ten seconds. Like those of the word lists (`wordListUndoStore.ts`) they
// live here and not in the page, so another page or profile leaves them
// where they are. Deleting and changing store at once; what "Undo" needs is
// the backend's answer (`prompt_library/taken_back.rs`), kept only here.
import { create } from "zustand";
import type { DeletedPrompt, UpdatedPrompt } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";

/** A prompt's name and text as they stand in the editor. */
export interface PromptDraft {
  name: string;
  text: string;
}

export type PromptUndo =
  | {
      kind: "deleted";
      deleted: DeletedPrompt;
      /** What was begun for it, which went with it. */
      draft: PromptDraft | null;
    }
  | { kind: "updated"; updated: UpdatedPrompt }
  /** `id`: the prompt it is of; `null` for a new one. */
  | { kind: "discarded"; id: string | null; draft: PromptDraft };

export interface PromptNotice {
  id: number;
  undo: PromptUndo;
  /** When it goes, in the window's clock. */
  expiresAt: number;
  /** Its "Undo" is on its way: it isn't offered meanwhile. */
  undoing: boolean;
}

interface PromptUndoState {
  /** The last one done comes last. */
  notices: PromptNotice[];
  show: (undo: PromptUndo) => void;
  hide: (id: number) => void;
  /** Its "Undo" was pressed, or failed: then it is offered again for the
   * time it still has. */
  setUndoing: (id: number, undoing: boolean) => void;
  /** Changes what the deleted prompts remember of who used them
   * (`promptOrderCoupling.ts`). */
  changeOrders: (
    change: (
      orders: DeletedPrompt["before"],
      id: number,
    ) => DeletedPrompt["before"],
  ) => void;
}

let lastId = 0;

export const usePromptUndoStore = create<PromptUndoState>((set) => ({
  notices: [],
  show: (undo) =>
    set(({ notices }) => ({
      notices: [
        ...notices,
        { id: ++lastId, undo, expiresAt: Date.now() + UNDO_MS, undoing: false },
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
  changeOrders: (change) =>
    set(({ notices }) => ({
      notices: notices.map((notice) => {
        const { undo } = notice;
        if (undo.kind !== "deleted") return notice;
        const before = change(undo.deleted.before, notice.id);
        const deleted = { ...undo.deleted, before };
        return { ...notice, undo: { ...undo, deleted } };
      }),
    })),
}));

/** The prompt `undo` is about; `null` for one that isn't stored yet. */
export const promptOf = (undo: PromptUndo): string | null =>
  undo.kind === "deleted"
    ? undo.deleted.prompt.id
    : undo.kind === "updated"
      ? undo.updated.before.id
      : undo.id;

/** Whether `later` has to be taken back before `earlier` can be: the same
 * prompt was changed or deleted once more, or deleted after its draft was
 * discarded. Taking one back shows the one before it again, so nothing
 * written is skipped. */
export const waitsFor = (earlier: PromptUndo, later: PromptUndo): boolean => {
  const id = promptOf(earlier);
  if (id === null || id !== promptOf(later)) return false;
  return earlier.kind === "discarded"
    ? later.kind === "deleted"
    : later.kind !== "discarded";
};
