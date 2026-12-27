/**
 * The number of each state in the picture of a stored workflow: the stored
 * circle's own, which a change keeps and which a new circle gets as the next
 * one, so a state is called the same before and after a change, in the
 * overlay and the tray too, wherever the layout puts it (user, 2026-12-27: a
 * state added made 3, 4 and 5 into 4, 5 and 6). Rest is 0. A number whose
 * state is gone stays free.
 *
 * A state drawn for several circles has the lowest of theirs. Where a circle
 * is drawn more than once, by the keys down in it, the one with the fewest
 * down has its number and the others count on after the highest circle, in
 * the order of the circles and of their keys.
 */
export interface Numberable {
  id: number;
  held: readonly string[];
  /** The stored circles it stands for. */
  circles: readonly number[];
}

/** By the state's id; null where a state stands for no stored circle, as in
 * a pattern, which the layout numbers. */
export function stateNumbers(
  states: readonly Numberable[],
  rest: number,
): Map<number, number> | null {
  if (states.some((s) => s.circles.length === 0)) return null;
  const numbers = new Map([[rest, 0]]);
  const taken = new Set([0]);
  const others = states
    .filter((s) => s.id !== rest)
    .map((s) => ({
      id: s.id,
      circle: Math.min(...s.circles),
      held: s.held.length,
      keys: JSON.stringify([...s.held].sort()),
    }))
    .sort(
      (a, b) =>
        a.circle - b.circle ||
        a.held - b.held ||
        (a.keys < b.keys ? -1 : a.keys > b.keys ? 1 : 0),
    );
  const again: number[] = [];
  for (const { id, circle } of others)
    if (taken.has(circle)) again.push(id);
    else {
      taken.add(circle);
      numbers.set(id, circle);
    }
  let next = Math.max(...states.flatMap((s) => s.circles));
  for (const id of again) numbers.set(id, (next += 1));
  return numbers;
}
