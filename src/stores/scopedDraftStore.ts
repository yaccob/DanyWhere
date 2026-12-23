// DanyWhere: what was begun on a page of the defaults or of a profile and
// not confirmed, kept under the place it was begun in for as long as the
// window is open (`useScopedDraft`). A profile that goes takes its own along,
// and so does a list's entry (a word list) that goes from the place.
import { create } from "zustand";
import { draftsChanged, holdDrafts } from "@/lib/heldDrafts";
import {
  DEFAULTS_SCOPE,
  entriesOf,
  placeOfScope,
  scopeValues,
  type LayeredSettings,
} from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";

/** An entry of a list among a place's values. */
export interface DraftEntry {
  field: "word_lists";
  id: string;
}

interface Kept {
  value: unknown;
  /** Text somebody typed that nothing saved yet: a restart would lose it
   * (`useUnsavedInputNote`). */
  unsaved: boolean;
  /** The entry it was begun for: without it no field shows it again. */
  entry?: DraftEntry;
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

/** The values a page of `place` reads; `null` where the place is gone. */
const valuesOf = (
  settings: LayeredSettings,
  place: string,
): Record<string, unknown> | null => {
  const flat = settings as unknown as Record<string, unknown>;
  if (place === NO_PLACE) return flat;
  if (place === placeOfScope(DEFAULTS_SCOPE))
    return scopeValues(settings, DEFAULTS_SCOPE) ?? flat;
  return scopeValues(settings, { kind: "profile", id: place });
};

const isThere = (values: Record<string, unknown>, { field, id }: DraftEntry) =>
  entriesOf({ kind: "list", key: "id" }, values[field]).some(
    ([entry]) => entry === id,
  );

// A deleted profile's page never comes back, nor does a deleted list's
// field, and their ids are given to no other: what was begun there would
// only hold a restart up.
useSettingsStore.subscribe(
  (state) => state.settings,
  (settings) => {
    if (!settings) return;
    const { drafts } = useScopedDrafts.getState();
    let gone = false;
    const left: ScopedDrafts["drafts"] = {};
    for (const [place, names] of Object.entries(drafts)) {
      const values = valuesOf(settings as unknown as LayeredSettings, place);
      const kept = Object.entries(names).filter(
        ([, { entry }]) => values && (!entry || isThere(values, entry)),
      );
      if (values) left[place] = Object.fromEntries(kept);
      if (!values || kept.length < Object.keys(names).length) gone = true;
    }
    if (!gone) return;
    useScopedDrafts.setState({ drafts: left });
    draftsChanged();
  },
);
