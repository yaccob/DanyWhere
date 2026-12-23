// DanyWhere: what was begun on a page of the defaults or of a profile and
// not confirmed, kept under the place it was begun in for as long as the
// window is open (`useScopedDraft`). A profile that goes takes its own along.
import { create } from "zustand";
import { draftsChanged, holdDrafts } from "@/lib/heldDrafts";
import { DEFAULTS_SCOPE, placeOfScope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";

interface Kept {
  value: unknown;
  /** Text somebody typed that nothing saved yet: a restart would lose it
   * (`useUnsavedInputNote`). */
  unsaved: boolean;
}

interface ScopedDrafts {
  /** Per place (`placeOfScope`) and name. */
  drafts: Record<string, Record<string, Kept>>;
}

/** The place of a page outside the defaults and the profiles. */
export const NO_PLACE = "";

export const useScopedDrafts = create<ScopedDrafts>()(() => ({ drafts: {} }));

/** Keeps `kept` as `name` of `place`; `null` forgets it. */
export const keepDraft = (place: string, name: string, kept: Kept | null) => {
  useScopedDrafts.setState(({ drafts }) => {
    const { [name]: _before, ...others } = drafts[place] ?? {};
    return {
      drafts: {
        ...drafts,
        [place]: kept ? { ...others, [name]: kept } : others,
      },
    };
  });
  draftsChanged();
};

holdDrafts({
  holdsDraft: () =>
    Object.values(useScopedDrafts.getState().drafts).some((names) =>
      Object.values(names).some((kept) => kept.unsaved),
    ),
});

// A deleted profile's page never comes back, and its id is given to no
// other.
useSettingsStore.subscribe(
  (state) => state.settings?.profiles,
  (profiles) => {
    if (!profiles) return;
    const there = new Set([
      NO_PLACE,
      placeOfScope(DEFAULTS_SCOPE),
      ...profiles.map((profile) => profile.id),
    ]);
    const { drafts } = useScopedDrafts.getState();
    const left = Object.entries(drafts).filter(([place]) => there.has(place));
    if (left.length === Object.keys(drafts).length) return;
    useScopedDrafts.setState({ drafts: Object.fromEntries(left) });
    draftsChanged();
  },
);
