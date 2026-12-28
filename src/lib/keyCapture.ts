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

/** Keeps every key pressed from now on from anything else in the window, until
 * what it returns is called: no shortcut of the page or the application
 * hears it, no button is pressed by it and the focus stays. Listeners of the
 * window itself in the capture phase, as the recording field's, still hear
 * it. A key that is down as that ends stays kept until it is up: its release
 * would press the button that has the focus by then (Space), or its
 * repeating the next one (Enter). */
export const keepKeys = (): (() => void) => {
  const down = new Set<string>();
  let over = false;
  const done = () => {
    window.removeEventListener("keydown", keep, true);
    window.removeEventListener("keyup", keep, true);
    window.removeEventListener("blur", done);
  };
  const keep = (event: KeyboardEvent) => {
    const pressed = event.type === "keydown";
    if (over && (!down.has(event.code) || (pressed && !event.repeat))) {
      // Pressed anew: its release got lost, as macOS loses some under ⌘.
      down.delete(event.code);
      if (down.size === 0) done();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (pressed) down.add(event.code);
    else down.delete(event.code);
    if (over && down.size === 0) done();
  };
  window.addEventListener("keydown", keep, true);
  window.addEventListener("keyup", keep, true);
  return () => {
    over = true;
    if (down.size === 0) done();
    else window.addEventListener("blur", done);
  };
};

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
