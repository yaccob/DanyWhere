// DanyWhere: the notices after an entry was deleted with its trash can
// ("Entry “…” deleted. Undo"), one for each entry within its ten seconds.
// Like the one after a clearing (`historyClearStore.ts`) they live here and
// not in the page, so leaving it and coming back still finds them. The
// backend holds the entry as a clearing of its own (`batch`,
// `history_clear/clearings.rs`); what the window knew of it waits here.
import { create } from "zustand";
import type { EntryWork } from "@/components/settings/history/entryWork";
import { UNDO_MS } from "@/components/settings/history/historyClear";

/** What the window knew of an entry when it was deleted. */
export interface EntryLeft {
  /** Its text, which names it; empty: it has none. */
  text: string;
  /** What the user had under way in it. */
  work: EntryWork;
}

export interface EntryNotice extends EntryLeft {
  entryId: number;
  /** The clearing that holds it, which "Undo" names. */
  batch: number;
  /** When the backend stops holding it, in the window's clock. */
  expiresAt: number;
}

interface HistoryEntryState {
  /** The last one deleted comes last. */
  notices: EntryNotice[];
  show: (entryId: number, batch: number, left: EntryLeft) => void;
  hide: (batch: number) => void;
  /** Offers one again whose "Undo" failed, for the time it still has. */
  again: (notice: EntryNotice) => void;
}

export const useHistoryEntryStore = create<HistoryEntryState>((set) => ({
  notices: [],
  show: (entryId, batch, left) =>
    set(({ notices }) => ({
      notices: [
        ...notices,
        { ...left, entryId, batch, expiresAt: Date.now() + UNDO_MS },
      ],
    })),
  hide: (batch) =>
    set(({ notices }) => ({
      notices: notices.filter((notice) => notice.batch !== batch),
    })),
  again: (notice) =>
    set(({ notices }) => ({
      notices: [...notices, notice].sort((a, b) => a.batch - b.batch),
    })),
}));
