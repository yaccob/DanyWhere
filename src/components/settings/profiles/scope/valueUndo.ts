// DanyWhere: resetting a profile's own value and "Change the Default Instead",
// and taking either back for ten seconds (`src/stores/valueUndoStore.ts`,
// shown by `../../SettingsUndoNotices.tsx`).
import {
  commands,
  type ListOrder,
  type PlannedChange,
  type ResetRefused,
  type Result,
  type TakenValues,
} from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { inTurn } from "@/lib/inTurn";
import {
  promptOrdersNow,
  promptOrdersTakenBack,
} from "@/stores/promptOrderCoupling";
import {
  ordersKept,
  useValueUndoStore,
  type TakenWhat,
  type ValueNotice,
} from "@/stores/valueUndoStore";
import { plannedReset, runCoupling } from "./profileWriter";

/** The changes that take values and those that bring them back go one after
 * the other: each builds on what the one before it left for "Undo". */
const oneByOne = <T>(change: () => Promise<T>): Promise<T> =>
  inTurn("values taken", change);

/** Makes `planned` with `command` and offers to take it back; a Quit waits
 * for it. */
const takeValues = (
  what: TakenWhat,
  command: (
    earlier: ListOrder[],
  ) => Promise<Result<TakenValues, string | ResetRefused>>,
  planned: PlannedChange[],
): Promise<boolean> =>
  runCoupling(() => {
    const make = async () => {
      const result = await command(ordersKept());
      if (result.status === "ok") {
        const { items, workflows } = result.data;
        if (items.length + workflows.length > 0)
          useValueUndoStore
            .getState()
            .show(what, [result.data], promptOrdersNow());
      }
      return result;
    };
    return saving(oneByOne(make));
  }, planned);

/** Couples the setting `fields` of `profileId`, or the entry `entry` of its
 * one list, to the defaults again. */
export const resetValue = (
  profileId: string,
  fields: readonly string[],
  entry?: string,
): Promise<boolean> =>
  takeValues(
    { kind: "value", profileId, fields, entry },
    (earlier) =>
      entry !== undefined
        ? commands.resetProfileEntry(profileId, fields[0], entry, earlier)
        : commands.resetProfileValues(profileId, [...fields], earlier),
    [plannedReset(profileId, fields, entry)],
  );

/** The default takes the profile's value of `field`, or its entry `entry`,
 * and the profile follows it again. */
export const changeDefaultInstead = (
  profileId: string,
  field: string,
  entry: string | undefined,
  planned: PlannedChange[],
): Promise<boolean> =>
  takeValues(
    { kind: "default", profileId, fields: [field], entry },
    (earlier) =>
      commands.useProfileValueAsDefault(
        profileId,
        field,
        entry ?? null,
        earlier,
      ),
    planned,
  );

/** Takes back what `notice` is about; whether it worked. Where it didn't, it
 * is offered again until its time is over. */
export const takeBackValues = ({ id }: ValueNotice): Promise<boolean> => {
  useValueUndoStore.getState().setUndoing(id, true);
  return oneByOne(async () => {
    const { notices, setUndoing, takenBack } = useValueUndoStore.getState();
    // As it is by now: one taken back meanwhile may owe it a workflow.
    const notice = notices.find((one) => one.id === id);
    if (!notice) return false;
    const { taken, owed, promptOrders } = notice;
    const told = promptOrdersTakenBack(taken, promptOrders);
    // A Quit waits for the command, not for the person's answer before it.
    const back = await runCoupling(
      () => saving(commands.takeBackProfileValues(taken, owed)),
      [{ kind: "take_back_values", taken }],
    );
    if (!back) {
      setUndoing(id, false);
      return false;
    }
    told();
    takenBack(notice);
    return true;
  });
};
