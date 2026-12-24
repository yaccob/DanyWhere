/**
 * DanyWhere: whether a field records a combination in this window right now
 * (`useShortcutCapture`). Every key belongs to that field then: the window's
 * own keys (`windowKeys.ts`) do nothing meanwhile, and the field keeps each
 * key from the menu bar on macOS.
 */
let running = 0;

/** A field begins to record; what it returns ends that, once. */
export const beginKeyCapture = (): (() => void) => {
  running += 1;
  let over = false;
  return () => {
    if (over) return;
    over = true;
    running -= 1;
  };
};

export const keyCaptureRuns = (): boolean => running > 0;

/** The last capture to begin or end whose answer isn't here yet. */
let last: Promise<unknown> | null = null;

/** Runs `work`, which has the shortcuts off for a capture or gives them back,
 * after the one before it is answered: the backend takes them beside each
 * other, and the end of one field's capture would else bring the shortcuts
 * back while the next field already listens. */
export const inCaptureTurn = <T>(work: () => Promise<T>): Promise<T> => {
  const turn = last ? last.then(work) : work();
  const answered: Promise<unknown> = turn
    .catch(() => undefined)
    .then(() => {
      if (last === answered) last = null;
    });
  last = answered;
  return turn;
};

/** What ends the capture asked for last. */
let latest: (() => void) | null = null;

/** A capture takes the place of the one asked for before, which ends; `end`
 * ends this one once another is asked for. */
export const captureInstead = (end: () => void): void => {
  const before = latest;
  latest = end;
  before?.();
};
