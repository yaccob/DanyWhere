// DanyWhere: the notices after a profile's own value was reset to the default,
// or the default was replaced by "Change the Default Instead" ("Own value of
// “Paste Method” reset in “Work”. Undo"), one for each within its ten
// seconds. Like those of the word lists (`wordListUndoStore.ts`) they live
// here and not in the page, so another page or profile leaves them where they
// are. The change is stored at once; what "Undo" needs is the backend's
// answer (`profile_layers/taken_back.rs`), kept only here.
import { create } from "zustand";
import type {
  DeletedPrompt,
  ListOrder,
  RemovedWords,
  TakenItem,
  TakenValues,
  TakenWorkflow,
} from "@/bindings";
import type { DefaultsPage } from "@/lib/navigation";
import {
  useRemovedWordsStore,
  type RemovedWordsNotice,
} from "./removedWordsStore";
import { UNDO_MS } from "@/components/settings/history/historyClear";
import {
  nextNoticeId,
  useWordListUndoStore,
  type WordListNotice,
} from "./wordListUndoStore";

/** The list field deleted word lists come from. */
export const WORD_LISTS = "word_lists";

/** What a notice is about. */
export interface TakenWhat {
  /** "value": reset in the profile; "default": the default took its value;
   * "page", "profile": every own value of a page or of the whole profile
   * reset at once. */
  kind: "value" | "default" | "page" | "profile";
  profileId: string;
  /** The value or values of one setting (serde names), or all that were
   * reset at once. */
  fields: readonly string[];
  /** With one list field: the entry. */
  entry?: string;
  /** With "page": which. */
  page?: DefaultsPage;
}

/** Who used the prompts deleted before a change, by the id of their notice
 * (`promptUndoStore.ts`). */
export type PromptOrdersThen = ReadonlyMap<number, DeletedPrompt["before"]>;

/** The words removed before a change, by the id of their notice
 * (`removedWordsStore.ts`), as it was before the change. */
export type RemovedWordsThen = ReadonlyMap<number, RemovedWords>;

export const removedWordsNow = (): RemovedWordsThen =>
  new Map(
    useRemovedWordsStore
      .getState()
      .notices.map(({ id, removed }) => [id, removed]),
  );

export interface ValueNotice {
  id: number;
  what: TakenWhat;
  /** The backend's answers, in the order the changes were made. */
  taken: TakenValues[];
  /** The workflows of the ones taken back since: one that didn't fit beside
   * the lists while this change stood comes back with it. */
  owed: TakenWorkflow[];
  promptOrders: PromptOrdersThen;
  removedWords: RemovedWordsThen;
  /** When it goes, in the window's clock. */
  expiresAt: number;
  /** Its "Undo" is on its way: it isn't offered meanwhile. */
  undoing: boolean;
}

interface ValueUndoState {
  /** The last one done comes last. */
  notices: ValueNotice[];
  /** A change that takes values is on its way: the settings may show it
   * before its answer is here. */
  taking: boolean;
  setTaking: (taking: boolean) => void;
  show: (
    what: TakenWhat,
    taken: TakenValues[],
    promptOrders: PromptOrdersThen,
    removedWords: RemovedWordsThen,
  ) => void;
  hide: (id: number) => void;
  /** It was taken back: it goes, the others are owed its workflows, and those
   * made after it, which may keep its lists from standing as they did, hear
   * their orders. */
  takenBack: (notice: ValueNotice) => void;
  /** Its "Undo" was pressed, or failed: then it is offered again for the
   * time it still has. */
  setUndoing: (id: number, undoing: boolean) => void;
}

/** `removed`, from the defaults, without the profiles that lost the words
 * only because `back` had made them follow: they have their own list again.
 * `then`: as it was before `back`, where the words were removed before it. */
const withoutOwn = (
  removed: RemovedWords,
  { taken }: ValueNotice,
  then: RemovedWords | undefined,
): RemovedWords => {
  if (removed.scope.kind !== "defaults") return removed;
  const place = placeOfWords(removed);
  const own = taken
    .flatMap(({ items }) => items)
    .filter(({ before }) => before.kind !== "nothing")
    .flatMap(({ scope, field, entry }) =>
      scope.kind === "profile" &&
      placeOf({ scope: { kind: "defaults" }, field, entry }) === place
        ? [scope.id]
        : [],
    );
  const words = removed.words.map((one) => {
    const did = then?.words.find(({ word }) => word === one.word)?.followers;
    const followers = one.followers.filter(
      (id) => !own.includes(id) || did?.includes(id),
    );
    return { ...one, followers };
  });
  return words.some(
    (one, at) => one.followers.length < removed.words[at].followers.length,
  )
    ? { ...removed, words }
    : removed;
};

/** The words `notice` found removed are removed where they were again: the
 * list it took is back. */
const wordsAsBefore = (notice: ValueNotice) => {
  const { notices, replace } = useRemovedWordsStore.getState();
  for (const { id, removed } of notices) {
    const then = notice.removedWords.get(id);
    const others = withoutOwn(removed, notice, then);
    if (others !== removed) replace(id, others);
    // One that names another word by now goes on as it is.
    if (then?.words.length !== removed.words.length) continue;
    if (wordsWaitFor({ id, removed: then }, [notice])) replace(id, then);
  }
};

export const useValueUndoStore = create<ValueUndoState>((set) => ({
  notices: [],
  taking: false,
  setTaking: (taking) => set({ taking }),
  show: (what, taken, promptOrders, removedWords) =>
    set(({ notices }) => ({
      notices: [
        ...notices,
        {
          id: nextNoticeId(),
          what,
          taken,
          owed: [],
          promptOrders,
          removedWords,
          expiresAt: Date.now() + UNDO_MS,
          undoing: false,
        },
      ],
    })),
  hide: (id) =>
    set(({ notices }) => ({
      notices: notices.filter((notice) => notice.id !== id),
    })),
  takenBack: (back) => {
    wordsAsBefore(back);
    const { id, taken, owed } = back;
    set(({ notices }) => {
      const more = [...owed, ...taken.flatMap(({ workflows }) => workflows)];
      const orders = taken.flatMap((one) => [
        ...one.orders,
        ...(one.moved ?? []),
      ]);
      const withOrders = (one: TakenValues): TakenValues => ({
        ...one,
        moved: [...(one.moved ?? []), ...orders],
      });
      return {
        notices: notices
          .filter((notice) => notice.id !== id)
          .map((notice) => ({
            ...notice,
            owed: [...notice.owed, ...more],
            taken:
              notice.id > id && orders.length > 0
                ? notice.taken.map(withOrders)
                : notice.taken,
          })),
      };
    });
  },
  setUndoing: (id, undoing) =>
    set(({ notices }) => ({
      notices: notices.map((notice) =>
        notice.id === id ? { ...notice, undoing } : notice,
      ),
    })),
}));

/** The orders of the lists that entries still to come back stood in, a deleted
 * word list too, for the next change that takes one: the last change's come
 * last. */
export const ordersKept = (): ListOrder[] => {
  const ofValues = useValueUndoStore.getState().notices.map((notice) => ({
    id: notice.id,
    orders: notice.taken.flatMap(({ orders }) => orders),
  }));
  const ofLists = useWordListUndoStore
    .getState()
    .notices.map(({ id, deleted: { scope, order } }) => ({
      id,
      orders: [{ scope, field: WORD_LISTS, ids: order }],
    }));
  return [...ofValues, ...ofLists]
    .sort((a, b) => a.id - b.id)
    .flatMap(({ orders }) => orders);
};

type Place = Pick<TakenItem, "scope" | "field" | "entry">;

const placeOf = ({ scope, field, entry }: Place): string =>
  JSON.stringify([scope.kind === "profile" ? scope.id : null, field, entry]);

const placesOf = ({ taken }: ValueNotice): string[] =>
  taken.flatMap(({ items }) => items.map(placeOf));

/** Whether `later` has to be taken back before `earlier` can be: it changed
 * the same value once more. */
export const waitsFor = (earlier: ValueNotice, later: ValueNotice): boolean => {
  const places = placesOf(earlier);
  return placesOf(later).some((place) => places.includes(place));
};

/** Whether one of `later` took or replaced the word list of `earlier`, deleted
 * before, once more: the list has no place until that one is taken back. */
export const listWaitsFor = (
  { id, deleted: { scope, list } }: WordListNotice,
  later: readonly ValueNotice[],
): boolean => {
  const place = placeOf({ scope, field: WORD_LISTS, entry: list.id });
  return later.some(
    (notice) => notice.id > id && placesOf(notice).includes(place),
  );
};

/** Every setting was replaced, by "Reset All Settings" or its backup: a value
 * from before has no place among them. */
export const forgetTakenValues = (): void =>
  useValueUndoStore.setState({ notices: [] });

const placeOfWords = ({ scope, of }: RemovedWords): string =>
  placeOf(
    of.kind === "list"
      ? { scope, field: WORD_LISTS, entry: of.id }
      : { scope, field: of.kind, entry: null },
  );

/** Whether words were removed since from a list `earlier` took or replaced:
 * `later`, those that would come back now. Taken back before them, it would
 * find the list changed once more and leave it so. */
export const waitsForWords = (
  earlier: ValueNotice,
  later: readonly RemovedWordsNotice[],
): boolean => {
  const places = placesOf(earlier);
  return later.some(
    ({ id, removed }) =>
      id > earlier.id && places.includes(placeOfWords(removed)),
  );
};

/** Whether one of `later` took or replaced the list of the words `removed`
 * before: put back alone they would change it once more, and what was taken
 * couldn't come back any more. */
export const wordsWaitFor = (
  { id, removed }: Pick<RemovedWordsNotice, "id" | "removed">,
  later: readonly ValueNotice[],
): boolean => {
  const place = placeOfWords(removed);
  return later.some(
    (notice) => notice.id > id && placesOf(notice).includes(place),
  );
};
