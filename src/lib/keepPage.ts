/**
 * DanyWhere: a window keeps its page. A browser's page may be loaded anew or
 * left at any time, and the webviews offer that here too: "Reload" (on Linux
 * also "Back", "Forward" and "Stop") in the menu of a right click on
 * anything but a text field or selected text, and on Windows the browser's
 * keys. Either throws away what is typed and not saved, without asking.
 *
 * So the menu opens only where it is one for text (Copy, spelling, Look Up),
 * and the keys and mouse buttons for loading anew, back and forward do
 * nothing. `bun run tauri dev` leaves all that as it is, with "Inspect".
 *
 * WebKit has no such keys of its own (macOS, Linux); they are kept from
 * doing anything there too, except ⌥← and ⌥→, which go a word on in a text
 * on macOS. On macOS and Linux the mouse's back and forward buttons are
 * wry's doing, which leaves them alone once their event is prevented.
 */
/** Inputs that hold no text: their menu is the page's. */
const NO_TEXT = [
  "button",
  "checkbox",
  "color",
  "file",
  "image",
  "radio",
  "range",
  "reset",
  "submit",
]
  .map((type) => `[type="${type}"]`)
  .join(", ");

const TEXT_FIELD = `textarea, input:not(${NO_TEXT}), [contenteditable]:not([contenteditable="false"])`;

/** `target` as an element, also one of a frame's document, whose classes
 * are its own. */
const elementOf = (target: EventTarget | null): Element | null => {
  const node = target as Node | null;
  if (node?.nodeType === 1) return node as Element;
  return node?.parentElement ?? null;
};

/** Whether the menu in `field` is one for text. Where nothing can be typed,
 * only with all of its text selected: with a part of it selected the
 * webview offers "Reload" beside that part, and no page can tell where. */
const hasTextMenu = (field: Element): boolean => {
  const input = field as Partial<HTMLInputElement>;
  if (!input.readOnly && !input.disabled) return true;
  return (
    !!input.value &&
    input.selectionStart === 0 &&
    input.selectionEnd === input.value.length
  );
};

/** Whether the point lies on the selected text: beside it the menu is the
 * page's, though the text stays selected. */
const onSelection = (doc: Document, x: number, y: number): boolean => {
  const selection = doc.getSelection();
  if (!selection || selection.isCollapsed) return false;
  for (let i = 0; i < selection.rangeCount; i++) {
    for (const box of selection.getRangeAt(i).getClientRects()) {
      if (
        x >= box.left &&
        x <= box.right &&
        y >= box.top &&
        y <= box.bottom &&
        box.width > 0
      )
        return true;
    }
  }
  return false;
};

/** Whether the webview's menu for `event` is one for text. */
export const isTextMenu = (event: MouseEvent): boolean => {
  const at = elementOf(event.target);
  if (!at) return false;
  const field = at.closest(TEXT_FIELD);
  if (field) return hasTextMenu(field);
  return onSelection(at.ownerDocument, event.clientX, event.clientY);
};

type Press = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/** Whether `press` loads the page anew in a browser: F5 and Ctrl+R (⌘R),
 * each also with Shift, F5 also with Ctrl, and a keyboard's own key. */
export const reloads = (press: Press): boolean => {
  if (press.key === "BrowserRefresh") return true;
  if (press.altKey) return false;
  if (press.key === "F5") return true;
  // Ctrl+R goes by the letter, or by its place on a layout without Latin
  // letters.
  const saysR =
    press.key.toLowerCase() === "r" ||
    (press.code === "KeyR" && /^[^\p{ASCII}]$/u.test(press.key));
  return saysR && press.ctrlKey !== press.metaKey;
};

/** Whether `press` goes a page back or forward in a browser. */
export const leaves = (press: Press, os: string): boolean =>
  press.key === "BrowserBack" ||
  press.key === "BrowserForward" ||
  (os !== "macos" &&
    press.altKey &&
    !press.ctrlKey &&
    !press.metaKey &&
    (press.key === "ArrowLeft" || press.key === "ArrowRight"));

/** The mouse's buttons "back" and "forward". */
const leavesByMouse = (event: MouseEvent): boolean =>
  event.button === 3 || event.button === 4;

/** Keeps the page of `doc` as it is. The keys go on to the page, which may
 * record them for a shortcut; only the webview does nothing with them.
 * `goesBack`: `doc` is the manual's, where "back" is the page read before. */
export const keepPage = (
  doc: Document,
  os: string,
  { goesBack = false } = {},
): void => {
  if (import.meta.env.DEV) return;
  doc.addEventListener(
    "contextmenu",
    (event) => {
      if (!isTextMenu(event)) event.preventDefault();
    },
    true,
  );
  doc.addEventListener(
    "keydown",
    (event) => {
      if (reloads(event) || (!goesBack && leaves(event, os)))
        event.preventDefault();
    },
    true,
  );
  if (goesBack) return;
  for (const type of ["mousedown", "mouseup", "auxclick"] as const) {
    doc.addEventListener(
      type,
      (event) => {
        // Over the manual's frame wry tells the window around it, and "back"
        // is the manual's there too.
        const inFrame = elementOf(event.target)?.tagName === "IFRAME";
        if (leavesByMouse(event) && !inFrame) event.preventDefault();
      },
      true,
    );
  }
};
