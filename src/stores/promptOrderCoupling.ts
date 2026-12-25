// DanyWhere: who used a deleted prompt, kept up while its "Undo" is offered.
// The backend's answer to the deleting (`prompt_library/taken_back.rs`) says
// for the defaults and each profile whether the prompt was active there. A
// profile that takes the defaults' prompts meanwhile, or whose prompts the
// defaults take, would have given up or passed on the deleted one's too; so
// "Undo" makes a prompt active only where it would be active without the
// deleting, and nothing goes to a language model that wouldn't have.
import type {
  DeletedPrompt,
  PlannedChange,
  PromptOrderEntry,
} from "@/bindings";
import { usePromptUndoStore } from "./promptUndoStore";
import { useSettingsStore } from "./settingsStore";

const ORDER = "post_process_prompt_order";

type Orders = DeletedPrompt["before"];

const unused = (order: PromptOrderEntry[]): PromptOrderEntry[] =>
  order.map((entry) => ({ ...entry, active: false }));

/** `orders` after `change`. `followers`: the profiles without prompts of
 * their own, which take the defaults'. */
export const coupledOrders = (
  orders: Orders,
  change: PlannedChange,
  followers: readonly string[],
): Orders => {
  const { defaults, profiles } = orders;
  if (
    change.kind === "reset_profile" ||
    (change.kind === "reset_values" && change.fields.includes(ORDER))
  )
    return { ...orders, profiles: { ...profiles, [change.id]: defaults } };
  if (change.kind !== "use_as_default" || change.field !== ORDER) return orders;
  // A profile made since the deleting never used the prompt.
  const taken = profiles[change.id] ?? unused(defaults);
  const following = followers.map((id) => [id, taken] as const);
  return {
    ...orders,
    defaults: taken,
    profiles: { ...profiles, ...Object.fromEntries(following) },
  };
};

/** The backend made `planned`; the window hasn't read the settings since. */
export const promptOrdersCoupled = (
  planned: readonly PlannedChange[],
): void => {
  const profiles = useSettingsStore.getState().settings?.profiles ?? [];
  const followers = profiles
    .filter((profile) => !(profile.own ?? []).includes(ORDER))
    .map((profile) => profile.id);
  usePromptUndoStore
    .getState()
    .changeOrders((orders) =>
      planned.reduce(
        (now, change) => coupledOrders(now, change, followers),
        orders,
      ),
    );
};

/** The profile `id` was imported. Where it takes the defaults' prompts, it
 * may do so only because the deleted one is missing there; its file didn't
 * bring that one, which an order without it says (`follows_without` in
 * `taken_back.rs`). */
export const promptOrderImported = (id: string): void =>
  usePromptUndoStore.getState().changeOrders((orders) => ({
    ...orders,
    profiles: { ...orders.profiles, [id]: [] },
  }));

/** Every setting was replaced, by "Reset All Settings" or its backup: the
 * prompt can still come back, but nobody uses it. */
export const promptOrdersReplaced = (): void =>
  usePromptUndoStore.getState().changeOrders((orders) => ({
    ...orders,
    defaults: unused(orders.defaults),
    profiles: {},
  }));
