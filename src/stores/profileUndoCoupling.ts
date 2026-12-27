// DanyWhere: a deleted profile and what else was deleted around it and may
// still come back, a prompt or a word list of the defaults. Each notice with
// "Undo" remembers what the profiles had of its own thing; one that goes or
// comes back while the profile is gone finds nothing there. So a deleted
// profile takes along what the others still remember of it, and one that is
// back tells those made meanwhile, whichever comes back first.
//
// Here also ends the claim to be put in use again: another profile was chosen
// since. The backend sees only which one is in use as it comes back, and that
// may be the defaults again.
import type { DeletedProfile, PromptOrderEntry, TakenValues } from "@/bindings";
import { DEFAULT_PROFILE_ID } from "@/lib/utils/profiles";
import { useProfileUndoStore } from "./profileUndoStore";
import { usePromptUndoStore } from "./promptUndoStore";
import { useSettingsStore } from "./settingsStore";
import { useWordListUndoStore } from "./wordListUndoStore";

const ORDER = "post_process_prompt_order";
const LISTS = "word_lists";

/** `deleted` with the prompts it used and the defaults' word lists it had
 * switched off that were deleted before it. */
export const withEarlierDeleted = (deleted: DeletedProfile): DeletedProfile => {
  const { profile } = deleted;
  const prompts = usePromptUndoStore
    .getState()
    .notices.flatMap(({ undo }) =>
      undo.kind === "deleted"
        ? [undo.deleted.before.profiles[profile.id] ?? []]
        : [],
    )
    .pop();
  const off = useWordListUndoStore
    .getState()
    .notices.filter(({ deleted: { off_in } }) => off_in.includes(profile.id))
    .map(({ deleted: { list } }) => list.id);
  const held = profile.own_entries?.[LISTS];
  return {
    ...deleted,
    prompts: prompts ?? [],
    profile: {
      ...profile,
      own_entries:
        off.length === 0
          ? profile.own_entries
          : {
              ...profile.own_entries,
              [LISTS]: {
                own: held?.own ?? [],
                off: [...new Set([...(held?.off ?? []), ...off])],
                gone: held?.gone ?? [],
              },
            },
    },
  };
};

/** `order` with the entries of `earlier` it doesn't have at their places among
 * them, as `back_in_place.rs` puts them. */
const withEarlier = (
  order: readonly PromptOrderEntry[],
  earlier: readonly PromptOrderEntry[],
): PromptOrderEntry[] => {
  const whole = [...order];
  const at = (id: string) => whole.findIndex((entry) => entry.id === id);
  earlier.forEach((entry, index) => {
    if (at(entry.id) >= 0) return;
    const before = earlier
      .slice(0, index)
      .reverse()
      .find(({ id }) => at(id) >= 0);
    const after = earlier.slice(index + 1).find(({ id }) => at(id) >= 0);
    const place = before ? at(before.id) + 1 : after ? at(after.id) : 0;
    whole.splice(place, 0, entry);
  });
  return whole;
};

/** The profile of `deleted` is back: the prompts and lists deleted while it
 * was gone learn what it had of them. */
export const profileCameBack = ({ profile, prompts }: DeletedProfile): void => {
  const own = profile.own?.includes(ORDER)
    ? withEarlier(profile.values.post_process_prompt_order ?? [], prompts ?? [])
    : null;
  usePromptUndoStore.getState().changeOrders((orders) => ({
    ...orders,
    // One that follows the defaults' prompts had theirs.
    profiles: { [profile.id]: own ?? orders.defaults, ...orders.profiles },
  }));
  const off = profile.own_entries?.[LISTS]?.off ?? [];
  useWordListUndoStore.setState(({ notices }) => ({
    notices: notices.map((notice) => {
      const { deleted } = notice;
      const missing =
        deleted.scope.kind === "defaults" &&
        off.includes(deleted.list.id) &&
        !deleted.off_in.includes(profile.id);
      return missing
        ? {
            ...notice,
            deleted: { ...deleted, off_in: [...deleted.off_in, profile.id] },
          }
        : notice;
    }),
  }));
};

/** `taken` was taken back: a deleted profile gets its part once it is back,
 * such as its own value the defaults had got from it. */
export const valuesCameBack = (taken: TakenValues[]): void => {
  const of = (id: string) =>
    taken.filter(({ items, workflows }) =>
      [...items, ...workflows].some(
        ({ scope }) => scope.kind === "profile" && scope.id === id,
      ),
    );
  useProfileUndoStore.setState(({ notices }) => ({
    notices: notices.map((notice) => {
      const { deleted } = notice;
      // Of several changes made one after the other the last came back first.
      const its = of(deleted.profile.id).reverse();
      return its.length === 0
        ? notice
        : {
            ...notice,
            deleted: { ...deleted, taken: [...(deleted.taken ?? []), ...its] },
          };
    }),
  }));
};

useSettingsStore.subscribe(
  (state) => state.settings?.active_profile_id,
  (chosen) => {
    if (!chosen || chosen === DEFAULT_PROFILE_ID) return;
    // Settings read before the deleting still name the deleted one.
    const over = ({ in_use, profile }: DeletedProfile) =>
      in_use && profile.id !== chosen;
    const { notices } = useProfileUndoStore.getState();
    if (!notices.some(({ deleted }) => over(deleted))) return;
    useProfileUndoStore.setState({
      notices: notices.map((notice) =>
        over(notice.deleted)
          ? { ...notice, deleted: { ...notice.deleted, in_use: false } }
          : notice,
      ),
    });
  },
);
