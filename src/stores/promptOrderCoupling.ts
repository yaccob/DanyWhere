// DanyWhere: who used a deleted prompt, kept up while its "Undo" is offered.
// The backend's answer to the deleting (`prompt_library/taken_back.rs`) says
// for the defaults and each profile whether the prompt was active there. A
// profile that takes the defaults' prompts meanwhile, or whose prompts the
// defaults take, would have given up or passed on the deleted one's too; so
// "Undo" makes a prompt active only where it would be active without the
// deleting, and nothing goes to a language model that wouldn't have.
import type {
  DeletedPrompt,
  Held,
  PlannedChange,
  PromptOrderEntry,
  TakenValues,
} from "@/bindings";
import { usePromptUndoStore } from "./promptUndoStore";
import { useSettingsStore } from "./settingsStore";
import type { PromptOrdersThen } from "./valueUndoStore";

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

/** The profiles that have prompts of their own. */
const withOwn = (): Set<string> => {
  const profiles = useSettingsStore.getState().settings?.profiles ?? [];
  const own = profiles.filter((profile) => (profile.own ?? []).includes(ORDER));
  return new Set(own.map((profile) => profile.id));
};

/** Who used each deleted prompt as things are now, for a change that may be
 * taken back (`promptOrdersTakenBack`). */
export const promptOrdersNow = (): PromptOrdersThen =>
  new Map(
    usePromptUndoStore
      .getState()
      .notices.flatMap(({ id, undo }) =>
        undo.kind === "deleted" ? [[id, undo.deleted.before] as const] : [],
      ),
  );

/** `orders` once a profile got its own prompts back and, where the change had
 * given the defaults its prompts, they got theirs. `then`: `orders` before
 * the change, for a prompt deleted before it. */
export const ordersTakenBack = (
  orders: Orders,
  then: Orders | undefined,
  taken: readonly TakenValues[],
  returned: ReadonlySet<string>,
  followers: readonly string[],
): Orders => {
  const items = taken
    .flatMap((one) => one.items)
    .filter((item) => item.field === ORDER);
  const orderOf = (held: Held) =>
    held.kind === "value"
      ? (held.value as unknown as PromptOrderEntry[])
      : undefined;
  let { defaults, profiles } = orders;
  for (const { scope, before } of items) {
    if (scope.kind !== "profile" || !returned.has(scope.id)) continue;
    const own = then?.profiles[scope.id] ?? orderOf(before);
    if (own) profiles = { ...profiles, [scope.id]: own };
  }
  const old = items.find(({ scope }) => scope.kind === "defaults");
  if (old && returned.size > 0) {
    defaults = then?.defaults ?? orderOf(old.before) ?? defaults;
    const following = followers.map(
      (id) => [id, then?.profiles[id] ?? defaults] as const,
    );
    profiles = { ...profiles, ...Object.fromEntries(following) };
  }
  return { ...orders, defaults, profiles };
};

/** Before `taken` is taken back; call the answer once it is and the window
 * read the settings. A profile that has prompts of its own by then without
 * having had them got them back: its use of a deleted prompt is what it was. */
export const promptOrdersTakenBack = (
  taken: readonly TakenValues[],
  then: PromptOrdersThen,
): (() => void) => {
  const before = withOwn();
  return () => {
    const now = withOwn();
    const returned = new Set([...now].filter((id) => !before.has(id)));
    const all = useSettingsStore.getState().settings?.profiles ?? [];
    const followers = all.map(({ id }) => id).filter((id) => !now.has(id));
    usePromptUndoStore
      .getState()
      .changeOrders((orders, id) =>
        ordersTakenBack(orders, then.get(id), taken, returned, followers),
      );
  };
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
