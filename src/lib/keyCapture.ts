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
