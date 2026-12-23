/**
 * DanyWhere: fields that save as they are left (`onBlur`) where nobody
 * leaves them by hand. A page or window taken away under the cursor tells
 * its fields nothing, so whatever takes one away without a click (a key, the
 * menu bar, a Quit) has the field left first (`leaveField`), and a Quit waits
 * until the backend answered what that saved (`quitOnceSaved`).
 */
import { commands } from "@/bindings";

/** How long a Quit waits for a saving at most. The backend's own wait for
 * the window is longer (`danywhere_core::quit::WINDOW_QUITS_WITHIN`). */
const SAVED_WITHIN_MS = 2000;

const running = new Set<Promise<unknown>>();

/** Notes `write`, a command that stores what a field holds, until it is
 * answered; hands it back. */
export const saving = <T>(write: Promise<T>): Promise<T> => {
  const over = () => running.delete(write);
  running.add(write);
  write.then(over, over);
  return write;
};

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

/** Ends DanyWhere as the tray's Quit does, once what is typed in a field
 * is saved. */
export const quitOnceSaved = async (): Promise<void> => {
  leaveField();
  if (running.size > 0) {
    await Promise.race([
      allSaved(),
      new Promise((resolve) => setTimeout(resolve, SAVED_WITHIN_MS)),
    ]);
  }
  await commands.quitApp();
};
