// DanyWhere: the notice after a clearing of History ("1,234 entries deleted.
// Undo"). It lives here and not in the page, so leaving the page and coming
// back within the ten seconds still finds it, with the time that is left.
import { create } from "zustand";
import { UNDO_MS } from "@/components/settings/history/historyClear";

export interface ClearNotice {
  batch: number;
  count: number;
  recordingsOnly: boolean;
  /** When the backend stops holding the clearing, in the window's clock. */
  expiresAt: number;
}

interface HistoryClearState {
  notice: ClearNotice | null;
  show: (batch: number, count: number, recordingsOnly: boolean) => void;
  hide: () => void;
}

export const useHistoryClearStore = create<HistoryClearState>((set) => ({
  notice: null,
  show: (batch, count, recordingsOnly) =>
    set({
      notice: {
        batch,
        count,
        recordingsOnly,
        expiresAt: Date.now() + UNDO_MS,
      },
    }),
  hide: () => set({ notice: null }),
}));
