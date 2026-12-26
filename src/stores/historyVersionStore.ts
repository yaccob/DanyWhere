// DanyWhere: the notices after a version of an entry was deleted ("Version
// “…” deleted. Undo"), one for each version within its ten seconds. Like the
// one after a clearing (`historyClearStore.ts`) they live here and not in
// the page, so leaving it and coming back still finds them. The version is
// deleted at once; what "Undo" needs is the backend's answer
// (`history_versions/deleted.rs`), kept only here.
import { create } from "zustand";
import type { DeletedVersion } from "@/bindings";
import { UNDO_MS } from "@/components/settings/history/historyClear";

export interface VersionNotice {
  key: number;
  /** The entry it was deleted from. */
  entryId: number;
  deleted: DeletedVersion;
  /** When it goes, in the window's clock. */
  expiresAt: number;
  /** The entry is deleted and may come back: until then it doesn't show. */
  away?: true;
  /** "Undo" was pressed and isn't answered yet: it doesn't show, and a
   * version deleted meanwhile still knows it (`lastOf`), so both find their
   * places should this "Undo" fail. */
  undoing?: true;
}

interface HistoryVersionState {
  /** The last one deleted comes last. */
  notices: VersionNotice[];
  show: (entryId: number, deleted: DeletedVersion) => void;
  hide: (key: number) => void;
  /** "Undo" was pressed. */
  undo: (key: number) => void;
  /** One whose "Undo" failed, for another ten seconds, at its place among
   * the others: only one deleted later knows those before it. */
  again: (key: number) => void;
  /** One whose "Undo" found its entry deleted: like the entry's others it
   * hides, for the time it still has, until the entry is back. */
  foundNoEntry: (key: number) => void;
  /** The entry is gone, and with it what its versions could come back to. */
  entryGone: (entryId: number) => void;
  /** "Undo" brought the entry back: so are its notices, for the time they
   * still have. */
  entryBack: (entryId: number) => void;
  /** The version of the entry deleted last that can still come back, one
   * whose "Undo" is under way included. */
  lastOf: (entryId: number) => DeletedVersion | null;
}

let lastKey = 0;

export const useHistoryVersionStore = create<HistoryVersionState>(
  (set, get) => ({
    notices: [],
    show: (entryId, deleted) =>
      set(({ notices }) => ({
        notices: [
          ...notices,
          {
            key: ++lastKey,
            entryId,
            deleted,
            expiresAt: Date.now() + UNDO_MS,
          },
        ],
      })),
    hide: (key) =>
      set(({ notices }) => ({
        notices: notices.filter((notice) => notice.key !== key),
      })),
    undo: (key) =>
      set(({ notices }) => ({
        notices: notices.map((notice) =>
          notice.key === key ? { ...notice, undoing: true } : notice,
        ),
      })),
    again: (key) =>
      set(({ notices }) => ({
        notices: notices.map((notice) =>
          notice.key === key
            ? {
                ...notice,
                undoing: undefined,
                expiresAt: Date.now() + UNDO_MS,
              }
            : notice,
        ),
      })),
    foundNoEntry: (key) =>
      set(({ notices }) => ({
        notices: notices.map((notice) =>
          notice.key === key
            ? { ...notice, undoing: undefined, away: true }
            : notice,
        ),
      })),
    entryGone: (entryId) =>
      set(({ notices }) =>
        notices.some((notice) => notice.entryId === entryId && !notice.away)
          ? {
              notices: notices.map((notice) =>
                notice.entryId === entryId ? { ...notice, away: true } : notice,
              ),
            }
          : {},
      ),
    entryBack: (entryId) =>
      set(({ notices }) =>
        notices.some((notice) => notice.entryId === entryId && notice.away)
          ? {
              notices: notices.map((notice) =>
                notice.entryId === entryId
                  ? { ...notice, away: undefined }
                  : notice,
              ),
            }
          : {},
      ),
    lastOf: (entryId) =>
      get()
        .notices.filter((notice) => notice.entryId === entryId)
        .pop()?.deleted ?? null,
  }),
);
