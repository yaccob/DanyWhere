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
  type Scope,
} from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";

/** An entry of a list among a place's values, or of the library of prompts
 * all places share. */
export interface DraftEntry {
  field: "word_lists" | "post_process_prompts";
  id: string;
}

interface Kept {
  value: unknown;
  /** Something somebody typed or chose that nothing saved yet: a restart
   * would lose it (`useUnsavedInputNote`). */
  unsaved: boolean;
  /** The entry it was begun for: without it no field shows it again. */
  entry?: DraftEntry;
}

/** What is begun in one place, by name. */
export type KeptDrafts = Readonly<Record<string, Kept>>;

interface ScopedDrafts {
  /** Per place (`placeOfScope`) and name. */
  drafts: Record<string, Record<string, Kept>>;
}

/** The place of a page outside the defaults and the profiles, and of what
 * they all share (the library of prompts). */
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

/** What is begun in `place` now. */
export const draftsOf = (place: string): KeptDrafts =>
  useScopedDrafts.getState().drafts[place] ?? {};

/** Puts `kept` back as what was begun in `place`, which was gone; what was
 * begun there since stays. */
export const putDraftsBack = (place: string, kept: KeptDrafts): void => {
  if (Object.keys(kept).length === 0) return;
  useScopedDrafts.setState(({ drafts }) => ({
    drafts: { ...drafts, [place]: { ...kept, ...drafts[place] } },
  }));
  draftsChanged();
};

/** A draft with the place and the name it is kept under. */
export interface PlacedDraft {
  place: string;
  name: string;
  kept: Kept;
}

/** What is begun for `entry`, wherever it shows. */
export const draftsFor = (entry: DraftEntry): PlacedDraft[] =>
  Object.entries(useScopedDrafts.getState().drafts).flatMap(([place, names]) =>
    Object.entries(names)
      .filter(
        ([, kept]) =>
          kept.entry?.field === entry.field && kept.entry.id === entry.id,
      )
      .map(([name, kept]) => ({ place, name, kept })),
  );

/** Puts in the place of what is begun at `place` under each name that begins
 * with `prefix` what `next` makes of it; `null` forgets it. */
export const changeDrafts = (
  place: string,
  prefix: string,
  next: (value: unknown) => unknown,
) => {
  const { drafts } = useScopedDrafts.getState();
  const before = Object.entries(drafts[place] ?? {});
  const now = before.flatMap(([name, kept]): [string, Kept][] => {
    if (!name.startsWith(prefix)) return [[name, kept]];
    const value = next(kept.value);
    if (value === null) return [];
    return [[name, Object.is(value, kept.value) ? kept : { ...kept, value }]];
  });
  if (
    now.length === before.length &&
    now.every(([, kept], i) => kept === before[i][1])
  )
    return;
  useScopedDrafts.setState({
    drafts: { ...drafts, [place]: Object.fromEntries(now) },
  });
  draftsChanged();
};

/** Whether the profile at `place` holds `field` as its own. */
const holdsOwn = (place: string, field: string) =>
  (
    useSettingsStore.getState().settings as unknown as LayeredSettings | null
  )?.profiles
    ?.find(({ id }) => id === place)
    ?.own?.includes(field) ?? false;

/** Forgets what was begun for the value of `field` that `scope` shows, once
 * something else took its place: every name that begins with `prefix`, for
 * the defaults also where a profile follows them in it. */
export const forgetDrafts = (scope: Scope, field: string, prefix: string) => {
  const shows = (place: string) =>
    place === placeOfScope(scope) ||
    (scope.kind === "defaults" && !holdsOwn(place, field));
  const { drafts } = useScopedDrafts.getState();
  useScopedDrafts.setState({
    drafts: Object.fromEntries(
      Object.entries(drafts).map(([place, names]) => [
        place,
        shows(place)
          ? Object.fromEntries(
              Object.entries(names).filter(
                ([name]) => !name.startsWith(prefix),
              ),
            )
          : names,
      ]),
    ),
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

// What was begun for a deleted profile, list or prompt would only hold a
// restart up, and its id is given to no other. "Undo" of each brings its own
// back (`profileDeletion.ts`, `wordListDeletion.ts`, `promptUndo.ts`).
useSettingsStore.subscribe(
  (state) => state.settings,
  (settings) => {
    if (!settings) return;
    const { drafts } = useScopedDrafts.getState();
    let gone = false;
    const left: ScopedDrafts["drafts"] = {};
    for (const [place, names] of Object.entries(drafts)) {
      const values = valuesOf(settings as unknown as LayeredSettings, place);
      // Every place shows the same library.
      const held = values && {
        ...values,
        post_process_prompts: settings.post_process_prompts,
      };
      const kept = Object.entries(names).filter(
        ([, { entry }]) => held && (!entry || isThere(held, entry)),
      );
      if (values) left[place] = Object.fromEntries(kept);
      if (!values || kept.length < Object.keys(names).length) gone = true;
    }
    if (!gone) return;
    useScopedDrafts.setState({ drafts: left });
    draftsChanged();
  },
);
