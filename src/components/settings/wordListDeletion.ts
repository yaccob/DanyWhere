// DanyWhere: deleting a named word list, and taking it back for ten seconds
// (`src/stores/wordListUndoStore.ts`, shown by `SettingsUndoNotices.tsx`).
import { commands, type DeletedWordList } from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { placeOfScope, type Scope } from "@/lib/profileScope";
import { keepDraft } from "@/stores/scopedDraftStore";
import { ordersKept, WORD_LISTS } from "@/stores/valueUndoStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { runCoupling } from "./profiles/scope/profileWriter";

/** The draft that says which list the page of a scope shows. */
export const CHOSEN_LIST = "word_lists/chosen";

/** Deletes the list `id` of `scope`; a Quit waits for it. */
export const deleteWordList = (scope: Scope, id: string): Promise<boolean> =>
  saving(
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
        useWordListUndoStore.getState().show(result.data);
      return result;
    }),
  );

/** Puts a deleted list back; the page of its scope shows it again. One that
 * couldn't be put back is offered again: nothing else holds its words. */
export const restoreWordList = async (
  deleted: DeletedWordList,
): Promise<boolean> => {
  const restored = await saving(
    runCoupling(() => commands.restoreWordList(deleted)),
  );
  if (restored)
    keepDraft(placeOfScope(deleted.scope), CHOSEN_LIST, {
      value: deleted.list.id,
      unsaved: false,
    });
  else useWordListUndoStore.getState().show(deleted);
  return restored;
};
