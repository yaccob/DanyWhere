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
  /** What it was begun at isn't on the page now, so no field shows it
   * (`noteShown`): it is kept, but holds no restart up. */
  outOfSight?: boolean;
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

/** What was begun at `place` under names that begin with `prefix` is shown
 * under the name `shownAs` gives, now that the page is another, or by no
 * field (`null`). It goes under that name, unless something is begun there. */
export const noteShown = (
  place: string,
  prefix: string,
  shownAs: (name: string) => string | null,
) => {
  const { drafts } = useScopedDrafts.getState();
  // What is begun comes first: a form chosen back to how it opened holds no
  // name against it.
  const all = Object.entries(drafts[place] ?? {});
  const names = [
    ...all.filter(([, { unsaved }]) => unsaved),
    ...all.filter(([, { unsaved }]) => !unsaved),
  ];
  const taken = new Set(
    names.filter(([, { unsaved }]) => unsaved).map(([name]) => name),
  );
  const now = names.map(([before, kept]): [string, Kept] => {
    if (!before.startsWith(prefix)) return [before, kept];
    let name = before;
    const shown = shownAs(before);
    if (shown !== null && !taken.has(shown)) {
      taken.add(shown);
      name = shown;
    }
    const outOfSight = name !== shown;
    return outOfSight === (kept.outOfSight ?? false)
      ? [name, kept]
      : [name, { ...kept, outOfSight }];
  });
  if (
    now.every(([name, kept], i) => name === names[i][0] && kept === names[i][1])
  )
    return;
  useScopedDrafts.setState({
    // Of two under one name the first is the one begun.
    drafts: { ...drafts, [place]: Object.fromEntries(now.reverse()) },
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
      Object.values(names).some((kept) => kept.unsaved && !kept.outOfSight),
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
