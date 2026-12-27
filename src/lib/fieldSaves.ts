/**
 * DanyWhere: fields that save as they are left (`onBlur`) where nobody
 * leaves them by hand. A page or window taken away under the cursor tells
 * its fields nothing, so whatever takes one away without a click (a key, the
 * menu bar, a Quit) has the field left first (`leaveField`), and a Quit, or a
 * restart the person asked for, waits until the backend answered what that
 * saved (`fieldSaved`).
 */
import { commands } from "@/bindings";

/** How long a Quit waits for a saving at most. The backend's own waits for
 * the window are longer (`danywhere_core::quit::WINDOW_QUITS_WITHIN`,
 * `danywhere_core::updates::replaced::WINDOW_ANSWERS_WITHIN`). */
const SAVED_WITHIN_MS = 2000;

const running = new Set<Promise<unknown>>();

/** Notes `write`, a command that stores what a field holds or one that has to
 * be answered before it can be, until it is answered; hands it back. */
export const saving = <T>(write: Promise<T>): Promise<T> => {
  const over = () => running.delete(write);
  running.add(write);
  write.then(over, over);
  return write;
};

/** Forgets every saving, answered or not: only for the component tests,
 * where a command one of them never answers would hold up the next one's
 * Quit (`src/test/putBack.ts`). */
export const forgetSavings = (): void => running.clear();

/** Takes the cursor out of the field it is in, which saves then as after a
 * click elsewhere. A button keeps the focus, so that whoever goes through
 * the sidebar by keyboard stays there. */
export const leaveField = (): void => {
  const field = document.activeElement;
  if (
    field instanceof HTMLElement &&
    (field.matches("input, textarea") || field.isContentEditable)
  )
    field.blur();
};

/** Until every saving is answered, also one that follows another (a
 * provider's address, then its model). */
const allSaved = async (): Promise<void> => {
  while (running.size > 0) {
    await Promise.allSettled([...running]);
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
};

/** Leaves the field with the cursor and waits until what that saved is
 * stored. */
export const fieldSaved = async (): Promise<void> => {
  leaveField();
  if (running.size > 0) {
    await Promise.race([
      allSaved(),
      new Promise((resolve) => setTimeout(resolve, SAVED_WITHIN_MS)),
    ]);
  }
};

/** Saves what is typed in a field as a Quit asks each window to, and says
 * so; DanyWhere quits once the last window did (`danywhere_core::quit`). */
export const saveBeforeQuit = async (): Promise<void> => {
  await fieldSaved();
  await commands.answerQuit();
};
