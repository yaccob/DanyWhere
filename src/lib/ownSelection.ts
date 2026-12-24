// DanyWhere: this window's answer to the backend's question what is selected
// in it (`OwnSelectionAsked`), for "Add to Text" and "Add to Context" pressed
// while this window is in front
// (`danywhere_core::selection_request::own_window`).
//
// Only the text field with the focus counts, and a field for a key or a
// password never gives its text: one of the type "password", and one marked
// `data-secret`, which stays one while its eye shows the key as text, or
// which holds an address with a password or a key in it (`addressIsSecret`).
// Its text doesn't leave the page.
//
// Every window listens from its start (`src/main.tsx`), so a new window of
// the app's needs nothing of its own.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { commands, events, type WindowSelection } from "@/bindings";

/** The input types whose selected part a page can read. */
const TEXT_INPUTS = new Set(["text", "search", "url", "tel", "email"]);

export const isTextInput = (field: Element | null): field is HTMLInputElement =>
  field instanceof HTMLInputElement && TEXT_INPUTS.has(field.type);

const isSecret = (field: HTMLElement): boolean =>
  (field instanceof HTMLInputElement && field.type === "password") ||
  field.closest("[data-secret]") !== null;

/** An address without a secret part: scheme, host, port and path. */
const PLAIN_ADDRESS =
  /^\s*(?:[a-z][a-z0-9+.-]*:\/\/)?(?:\[[0-9a-f:.]*\]|[^\s/:;@?#[\]]*)(?::\d{0,5})?(?:\/[^\s:;@?#]*)?\s*$/i;

/** Whether `address`, as a person types it, may hold a password or a key: a
 * part that is neither scheme, host, port nor path, such as a password before
 * its "@" is typed or a key behind a "?" (the backend keeps none of them
 * either: `server_key`, `failed_step`), or a word between two dots or slashes
 * as long as a key and with a digit in it. Its field is marked `data-secret`
 * then. */
export const addressIsSecret = (address: string): boolean =>
  !PLAIN_ADDRESS.test(address) ||
  address.split(/[/.]/).some((word) => word.length >= 20 && /\d/.test(word));

/** What is selected in `field`, which is edited in place: nothing where the
 * selection reaches beyond it. */
const selectedInPlace = (field: HTMLElement): string => {
  const selection = document.getSelection();
  return selection !== null &&
    field.contains(selection.anchorNode) &&
    field.contains(selection.focusNode)
    ? selection.toString()
    : "";
};

/** What is selected in this window's text field with the focus. */
export function ownSelection(): WindowSelection {
  const field = document.activeElement;
  if (!(field instanceof HTMLElement)) return { kind: "no_field" };
  if (isSecret(field)) return { kind: "secret" };
  let text: string;
  if (field instanceof HTMLTextAreaElement || isTextInput(field))
    text = field.value.slice(
      field.selectionStart ?? 0,
      field.selectionEnd ?? 0,
    );
  else if (field.isContentEditable) text = selectedInPlace(field);
  else return { kind: "no_field" };
  return text === "" ? { kind: "nothing" } : { kind: "selected", text };
}

/** Answers each question asked of this window; returns what stops it. */
export const answerSelectionAsks = (): Promise<() => void> =>
  events.ownSelectionAsked.listen(({ payload }) => {
    if (payload.window !== getCurrentWindow().label) return;
    void commands.answerOwnSelection(payload.asked, ownSelection());
  });
