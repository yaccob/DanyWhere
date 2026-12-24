/**
 * DanyWhere: Tab on the page "Workflow" on macOS. There the window skips
 * every button, check box and list for Tab, until the person has switched on
 * "Keyboard navigation" in the system's settings, which it isn't on a new
 * Mac: from the key's button of an open field Tab would leave the page, and
 * nothing in the field could be reached without the mouse. So the page takes
 * the step itself, in the order the browser has with that setting on. Where
 * the page or a window over it ends the key stays the browser's, or that
 * window's (`Dialog`). Windows and Linux go to every control by themselves.
 */
import { keyCaptureRuns } from "@/lib/keyCapture";

const STOPS =
  'a[href], button, input, select, textarea, summary, [tabindex="0"]';

const isStop = (one: HTMLElement): boolean => {
  if (one.matches('[tabindex^="-"], :disabled')) return false;
  // Closed rows hold what is in them out of sight, all but their own line.
  let row = one.closest("details:not([open])");
  if (row && one.closest("summary")?.parentElement === row)
    row = row.parentElement!.closest("details:not([open])");
  if (row) return false;
  if (one.closest("[hidden], .hidden, .invisible")) return false;
  // Of a group of radio buttons the chosen one is the stop.
  if (one instanceof HTMLInputElement && one.type === "radio" && one.name) {
    const group = [
      ...document.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
    ].filter((other) => other.name === one.name && other.form === one.form);
    if (!one.checked && group.some((other) => other.checked)) return false;
  }
  return one.checkVisibility?.({ visibilityProperty: true }) ?? true;
};

/** The stop after `from` in `within`, or before it with `back`. */
export const nextStop = (
  within: Element,
  from: Element,
  back: boolean,
): HTMLElement | undefined => {
  const side = back
    ? Node.DOCUMENT_POSITION_PRECEDING
    : Node.DOCUMENT_POSITION_FOLLOWING;
  const all = [...within.querySelectorAll<HTMLElement>(STOPS)].filter(
    (one) =>
      // What holds `from` comes before it.
      from.compareDocumentPosition(one) & side && isStop(one),
  );
  return back ? all[all.length - 1] : all[0];
};

/** Takes the step a press of Tab asks for, in the page or, where the focus
 * is in a window over it, in that one. */
export const stepByTab = (event: React.KeyboardEvent): void => {
  if (event.key !== "Tab" || event.defaultPrevented || keyCaptureRuns()) return;
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const from = event.target as Element;
  const within = from.closest('[aria-modal="true"]') ?? event.currentTarget;
  const next = nextStop(within, from, event.shiftKey);
  if (!next) return;
  event.preventDefault();
  next.focus();
  // What one types replaces what stands there, as after any Tab.
  if (next instanceof HTMLInputElement) next.select();
};
