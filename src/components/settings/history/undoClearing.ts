// DanyWhere: "Undo" of a clearing or of one deleted entry, and the wait for
// it. What it brings back is in History only once it is over, which takes a
// moment with many entries or beside another step of a clearing. A clearing
// is held to the newest entry its question counted (`counted_up_to`), so an
// older one that came back after the count would go without having been
// named: each question before a deletion counts after `undosOver`.
import { commands } from "@/bindings";

const underWay = new Set<Promise<unknown>>();

/** Takes the clearing `batch` back (`commands.undoHistoryClear`). */
export const undoClearing = (
  batch: number,
): ReturnType<typeof commands.undoHistoryClear> => {
  const undo = commands.undoHistoryClear(batch);
  const over = () => underWay.delete(undo);
  underWay.add(undo);
  undo.then(over, over);
  return undo;
};

/** Whether an "Undo" is under way. */
export const undoUnderWay = (): boolean => underWay.size > 0;

/** Comes back once every "Undo" asked for until now is over, also one that
 * failed. */
export const undosOver = async (): Promise<void> => {
  await Promise.allSettled(underWay);
};
