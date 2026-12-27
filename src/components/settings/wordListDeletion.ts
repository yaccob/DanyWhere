// DanyWhere: deleting a named word list, and taking it back for ten seconds
// (`src/stores/wordListUndoStore.ts`, shown by `SettingsUndoNotices.tsx`).
import { commands, type DeletedWordList } from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { DEFAULTS_SCOPE, placeOfScope, type Scope } from "@/lib/profileScope";
import {
  draftsFor,
  keepDraft,
  useScopedDrafts,
  type PlacedDraft,
} from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { ordersKept, WORD_LISTS } from "@/stores/valueUndoStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { runCoupling } from "./profiles/scope/profileWriter";

/** The draft that says which list the page of a scope shows. */
export const CHOSEN_LIST = "word_lists/chosen";

/** Whether the list `id` goes from the page of `place` as it is deleted in
 * `scope`: from the defaults also where a profile hasn't its own version. */
const goesFrom = (place: string, scope: Scope, id: string): boolean => {
  if (scope.kind === "profile" || place === placeOfScope(scope))
    return place === placeOfScope(scope);
  const profiles = useSettingsStore.getState().settings?.profiles ?? [];
  const held = profiles.find((profile) => profile.id === place)?.own_entries;
  return !held?.word_lists?.own?.includes(id);
};

/** Deletes the list `id` of `scope`; a Quit waits for it. */
export const deleteWordList = (scope: Scope, id: string): Promise<boolean> => {
  // They go as soon as the window reads the settings without the list; until
  // then one can type on.
  const typed = () =>
    draftsFor({ field: "word_lists", id }).filter(({ place }) =>
      goesFrom(place, scope, id),
    );
  let drafts = typed();
  const stop = useScopedDrafts.subscribe(() => {
    const now = typed();
    if (now.length > 0) drafts = now;
  });
  return saving(
    runCoupling(async () => {
      // The places of lists that went there before and may come back too.
      const earlier = ordersKept()
        .filter(
          (order) =>
            order.field === WORD_LISTS &&
            placeOfScope(order.scope) === placeOfScope(scope),
        )
        .pop();
      const result = await commands.deleteWordList(
        scope,
        id,
        earlier?.ids ?? [],
      );
      if (result.status === "ok")
        useWordListUndoStore.getState().show(result.data, drafts);
      return result;
    }).finally(stop),
  );
};

/** Puts a deleted list back, with what was typed for it (`drafts`); the page
 * of its scope shows it again. One that couldn't be put back is offered
 * again: nothing else holds its words. */
export const restoreWordList = async (
  deleted: DeletedWordList,
  drafts: PlacedDraft[],
): Promise<boolean> => {
  const restored = await saving(
    runCoupling(() => commands.restoreWordList(deleted)),
  );
  if (restored) {
    const profiles = useSettingsStore.getState().settings?.profiles ?? [];
    const there = [
      placeOfScope(DEFAULTS_SCOPE),
      ...profiles.map((profile) => profile.id),
    ];
    for (const { place, name, kept } of drafts)
      if (there.includes(place)) keepDraft(place, name, kept);
    keepDraft(placeOfScope(deleted.scope), CHOSEN_LIST, {
      value: deleted.list.id,
      unsaved: false,
    });
  } else useWordListUndoStore.getState().show(deleted, drafts);
  return restored;
};
