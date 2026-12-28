/**
 * The number of each state in the picture of a stored workflow: the one the
 * core calls it by (`workflow/numbers/drawn.rs`), its circle's own or, for a
 * circle drawn more than once, another that a change keeps too, so a state is
 * called the same before and after a change wherever the layout puts it
 * (user, 2026-12-27: a state added made 3, 4 and 5 into 4, 5 and 6). Rest is
 * 0. A state drawn for several has the lowest of theirs.
 */
export interface Numberable {
  id: number;
  /** The numbers the core calls those it stands for by. */
  called: readonly number[];
}

/** By the state's id; null where a state stands for no stored circle, as in
 * a pattern, which the layout numbers. */
export function stateNumbers(
  states: readonly Numberable[],
  rest: number,
): Map<number, number> | null {
  if (states.some((s) => s.called.length === 0)) return null;
  return new Map(
    states.map((s) => [s.id, s.id === rest ? 0 : Math.min(...s.called)]),
  );
}
