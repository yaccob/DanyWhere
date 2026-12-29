/**
 * DanyWhere: the steps "Undo" takes back and "Redo" makes again, newest first
 * and never one alone from further back: what a step brings back was the state
 * right before it, and only the steps after it lead there. "Redo" goes exactly
 * the way back that "Undo" came, until something new is changed. Knows nothing of what a step is, so
 * that any page can keep its own in it (`stores/workflowStepsStore.ts` for the
 * page "Workflow").
 */

/** How many changes are kept of each history: beyond it the oldest go. */
export const MOST_KEPT = 100;

/** A change of a history. */
export interface Change {
  /** It belongs to the one before it: both are one step. */
  goesOn?: boolean;
  /** What it is about, in the words the person saw then. */
  what?: string;
}

export interface History<C extends Change, Why> {
  /** What takes each change back, newest last. */
  readonly done: readonly C[];
  /** What makes each change taken back again, the one taken back last, last. */
  readonly undone: readonly C[];
  /** Why there is nothing from further back: something else changed what the
   * steps would write over, so they ended there. `null`: there was nothing. */
  readonly ended: Why | null;
  /** Whether something else than a new change ended what was undone. */
  readonly undoneEnded: boolean;
}

export const EMPTY: History<never, never> = {
  done: [],
  undone: [],
  ended: null,
  undoneEnded: false,
};

/** The last step of `changes`, oldest first. */
export const lastStep = <C extends Change>(changes: readonly C[]): C[] =>
  changes.slice(
    Math.max(0, changes.map((one) => !one.goesOn).lastIndexOf(true)),
  );

/** Of `undone`, what one "Redo" makes again, in this order: what goes on from
 * another change was taken back before it. */
export const nextStep = <C extends Change>(undone: readonly C[]): C[] => {
  const [first, ...others] = [...undone].reverse();
  if (first === undefined) return [];
  const next = others.findIndex(({ goesOn }) => !goesOn);
  return [first, ...(next < 0 ? others : others.slice(0, next))];
};

/** `changes` without the oldest steps beyond `MOST_KEPT`, none cut in two. */
const kept = <C extends Change>(changes: readonly C[]): readonly C[] => {
  if (changes.length <= MOST_KEPT) return changes;
  const from = changes.findIndex(
    ({ goesOn }, at) => at >= changes.length - MOST_KEPT && !goesOn,
  );
  return from < 0 ? changes : changes.slice(from);
};

/** `change` was made: nothing taken back before can be made again. */
export const withChange = <C extends Change, Why>(
  history: History<C, Why>,
  change: C,
): History<C, Why> => ({
  ...history,
  done: kept([...history.done, change]),
  undone: [],
  undoneEnded: false,
});

/** What turns a change round that was just taken back or made again: `null`
 * where that changed nothing, `"none"` where nothing does exactly that. */
export type Turned<C> = C | null | "none";

const turnedOver = <C extends Change>(
  to: readonly C[],
  change: C,
  turned: Turned<C>,
): readonly C[] =>
  turned === "none"
    ? []
    : turned === null
      ? to
      : [...to, { ...turned, goesOn: change.goesOn, what: change.what }];

/** `change` of `done` was taken back. */
export const takenBack = <C extends Change, Why>(
  history: History<C, Why>,
  change: C,
  again: Turned<C>,
): History<C, Why> => ({
  ...history,
  done: history.done.filter((one) => one !== change),
  undone: turnedOver(history.undone, change, again),
});

/** `change` of `undone` was made again. */
export const madeAgain = <C extends Change, Why>(
  history: History<C, Why>,
  change: C,
  back: Turned<C>,
): History<C, Why> => ({
  ...history,
  done: turnedOver(history.done, change, back),
  undone: history.undone.filter((one) => one !== change),
});

/** Something else changed what the steps would write over: none is left. */
export const endedBy = <C extends Change, Why>(
  history: History<C, Why>,
  ended: Why,
): History<C, Why> => ({ ...undoneEndedBy(history), done: [], ended });

/** Something else changed what only making again would write over. */
export const undoneEndedBy = <C extends Change, Why>(
  history: History<C, Why>,
): History<C, Why> => ({
  ...history,
  undone: [],
  undoneEnded: history.undoneEnded || history.undone.length > 0,
});
