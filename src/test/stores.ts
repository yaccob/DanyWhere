// DanyWhere: the app's zustand stores live as long as the test run, and all
// test files share one process. After every test each store goes back to
// how it started, so no test sees another's settings, notices, onboarding
// progress or pending jump, whichever file ran before it.
//
// The preload (`src/test/setup.ts`) puts `tracking`'s `create` in the place of
// zustand's `create` before any store is made, so every store the app makes
// is reset, also one added later without being listed here.
import type { create as zustandCreate, StateCreator } from "zustand";

interface Resettable {
  getInitialState: () => unknown;
  setState: (state: unknown, replace: true) => void;
}

const made = new Set<Resettable>();

/** zustand's `create`, which also notes the store it made. Both forms:
 * `create(initializer)` and the curried `create<T>()(initializer)`. */
export const tracking = (realCreate: typeof zustandCreate) => {
  const make = <T>(initializer: StateCreator<T, [], []>) => {
    const store = realCreate<T>()(initializer);
    made.add(store as unknown as Resettable);
    return store;
  };
  return (<T>(initializer?: StateCreator<T, [], []>) =>
    initializer === undefined
      ? make
      : make(initializer)) as unknown as typeof zustandCreate;
};

/** How many stores were made so far (`environment.test.tsx`). */
export const storesMade = (): number => made.size;

export const resetStores = (): void => {
  for (const store of made) store.setState(store.getInitialState(), true);
};
