/** The changes under way, per place, each with the last one asked for. */
const under = new Map<string, Promise<unknown>>();

/** DanyWhere: runs `change` once every change of the same `place` before it
 * is over, stored or not: a list goes to the backend as a whole, so each
 * change builds on what the one before it left, and two never overtake each
 * other. The first one begins at once. */
export const inTurn = <T>(
  place: string,
  change: () => Promise<T>,
): Promise<T> => {
  const before = under.get(place);
  const own = (before ? before.then(change, change) : change()).finally(() => {
    if (under.get(place) === own) under.delete(place);
  });
  under.set(place, own);
  return own;
};

/** Forgets every change under way: only for the component tests, where one
 * that is never over would hold up the next test's (`src/test/putBack.ts`). */
export const forgetTurns = (): void => under.clear();
