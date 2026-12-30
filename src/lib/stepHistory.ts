/**
 * DanyWhere: the steps "Undo" takes back, newest first and never one alone
 * from further back: what a step brings back was the state right before it,
 * and only the steps after it lead there. Knows nothing of what a step is, so
 * that any page can keep its own in it (`stores/workflowStepsStore.ts` for the
 * page "Workflow").
 */

/** How many changes are kept of each history: beyond it the oldest go. */
export const MOST_KEPT = 100;

/** A change of a history. */
export interface Change {
  /** It belongs to the one before it: both are one step. */
  goesOn?: boolean;
}

export interface History<C extends Change, Why> {
  /** What takes each change back, newest last. */
  readonly done: readonly C[];
  /** Why there is nothing from further back: something else changed what the
   * steps would write over, so they ended there. `null`: there was nothing. */
  readonly ended: Why | null;
}

export const EMPTY: History<never, never> = { done: [], ended: null };

/** The last step of `changes`, oldest first. */
export const lastStep = <C extends Change>(changes: readonly C[]): C[] =>
  changes.slice(
    Math.max(0, changes.map((one) => !one.goesOn).lastIndexOf(true)),
  );

/** `changes` without the oldest steps beyond `MOST_KEPT`, none cut in two. */
const kept = <C extends Change>(changes: readonly C[]): readonly C[] => {
  if (changes.length <= MOST_KEPT) return changes;
  const from = changes.findIndex(
    ({ goesOn }, at) => at >= changes.length - MOST_KEPT && !goesOn,
  );
  return from < 0 ? changes : changes.slice(from);
};

/** `change` was made. */
export const withChange = <C extends Change, Why>(
  history: History<C, Why>,
  change: C,
): History<C, Why> => ({ ...history, done: kept([...history.done, change]) });

/** `change` was taken back. */
export const withoutChange = <C extends Change, Why>(
  history: History<C, Why>,
  change: C,
): History<C, Why> => ({
  ...history,
  done: history.done.filter((one) => one !== change),
});

/** Something else changed what the steps would write over: none is left. */
export const endedBy = <Why>(ended: Why): History<never, Why> => ({
  done: [],
  ended,
});
