// DanyWhere: the setting the search in the settings leads to, or a jump to a
// value of the workflow's defaults (`WorkflowSettings`), until its page shows
// it (`hooks/useFoundSetting.ts`). What is folded or stands in a window
// of its own opens by it: the providers and the exceptions on the page Post
// Process, the workflow's defaults at their tab.
import { create } from "zustand";
import type { DefaultsTab } from "@/components/settings/workflow/defaultsTable";
import { locationKey } from "@/lib/navigation";
import type { SearchHit } from "@/lib/settingsSearch";
import { rowsOf } from "@/lib/settingsIndex";

export interface SettingHunt {
  /** The page it is on (`locationKey`). */
  page: string;
  /** The keys of the titles its row may have, the best first. */
  rows: readonly string[];
  tab?: DefaultsTab;
  field?: string;
  /** When it was asked for (ms, `Date.now()`). */
  askedAt: number;
}

interface SettingHuntState {
  hunt: SettingHunt | null;
  /** Looks for the setting of `hit`; it replaces one still looked for. */
  begin: (hit: Pick<SearchHit, "entry" | "location">) => void;
  done: () => void;
}

export const useSettingHunt = create<SettingHuntState>()((set) => ({
  hunt: null,
  begin: ({ entry, location }) =>
    set({
      hunt: entry
        ? {
            page: locationKey(location),
            rows: rowsOf(entry),
            tab: entry.tab,
            field: entry.field,
            askedAt: Date.now(),
          }
        : null,
    }),
  done: () => set({ hunt: null }),
}));

/** Whether a setting of `fields` is looked for now. */
export const useIsHunted = (fields: readonly string[]): boolean =>
  useSettingHunt(
    ({ hunt }) => hunt?.field !== undefined && fields.includes(hunt.field),
  );
