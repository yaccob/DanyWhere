// DanyWhere: the notice after an entry was given another app or window
// ("The entry now belongs to …. Undo"). Like the one after a clearing
// (`historyClearStore.ts`) it lives here and not in the page, so leaving the
// page and coming back within its ten seconds still finds it.
import { create } from "zustand";
import type { EntryPlace } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";

export interface PlaceNotice {
  /** The entry that was changed. */
  id: number;
  /** What "Undo" gives it back. */
  before: EntryPlace;
  after: EntryPlace;
  /** When the notice goes, in the window's clock. */
  expiresAt: number;
  /** The entry is deleted and may come back: until then it doesn't show. */
  away?: true;
}

interface HistoryPlaceState {
  notice: PlaceNotice | null;
  /** The entry had `before` and has `after` now. An app and then its window,
   * chosen while the notice stands, are one change: "Undo" gives back what
   * the entry had before both. */
  show: (id: number, before: EntryPlace, after: EntryPlace) => void;
  hide: () => void;
  /** The entry is gone, and with it what there was to undo. */
  entryGone: (id: number) => void;
  /** "Undo" brought the entry back: so is its notice, for the time it still
   * has, unless a later one took its place. */
  entryBack: (id: number) => void;
}

const samePlace = (a: EntryPlace, b: EntryPlace): boolean =>
  a.app_id === b.app_id && a.app_name === b.app_name && a.title === b.title;

export const useHistoryPlaceStore = create<HistoryPlaceState>((set) => ({
  notice: null,
  show: (id, before, after) =>
    set(({ notice }) => {
      const first = notice?.id === id ? notice.before : before;
      return {
        notice: samePlace(first, after)
          ? null
          : { id, before: first, after, expiresAt: Date.now() + UNDO_MS },
      };
    }),
  hide: () => set({ notice: null }),
  entryGone: (id) =>
    set(({ notice }) =>
      notice?.id === id ? { notice: { ...notice, away: true } } : {},
    ),
  entryBack: (id) =>
    set(({ notice }) =>
      notice?.id === id ? { notice: { ...notice, away: undefined } } : {},
    ),
}));
