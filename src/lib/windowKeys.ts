/**
 * DanyWhere: the windows' own keys, the same in each. On Windows and Linux
 * Ctrl+, opens the settings, Ctrl+1 History, Ctrl+2 the manual, Ctrl+3
 * the editor, each in its window, Ctrl+F searches, and Ctrl+Q ends DanyWhere
 * as the tray's Quit does. On macOS the menu bar has them with ⌘
 * (`danywhere_core::menu_bar`); it gets a key only after the window's page
 * left it, so the window keeps from it what a press may not do now.
 *
 * Ctrl+F (⌘F) searches in the window it is pressed in: History, the settings,
 * whatever page they show, the manual, the editor's sheet. All but History's
 * window run it themselves on every system.
 *
 * ⌘? opens the manual too, and that one the window runs itself: macOS has it
 * for its own Help menu (System Settings › Keyboard, "Show Help menu") and
 * takes it from every item of a menu that was open once, so no item can keep
 * it. macOS sees the key only where the page left it.
 *
 * They are keys of the window, never registered with the system: they work
 * while the window is in front. A field that records a combination gets them
 * itself (`keyCapture.ts`). The pages' keys do nothing where the window shows
 * no pages (the first setup), nor for a page of the window itself, as any ask
 * for one, while a dialog is open over it (`openLocation` in
 * `stores/navigationRequestStore.ts`); Quit always works, once every window
 * saved what is typed in a field that saves as it is left
 * (`fieldSaves.ts`).
 *
 * Ctrl and +, − or 0 change the size of the window they are pressed in
 * (`windowSize.ts`), whatever it shows, also while the setup runs or a
 * dialog is open. On macOS they are the menu bar's alone, and the window
 * leaves them to it: with ⌘ held WebKit tells the page "0" for Shift+0 on a
 * German keyboard as on an English one, though it means "=" there, and AppKit
 * knows.
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { commands, type AskedPage, type ZoomStep } from "@/bindings";
import { keyCaptureRuns } from "./keyCapture";
import type { FindWay } from "./textFind";
import { formatWindowKeys, type OSType } from "./utils/keyboard";

export type WindowKey =
  | "settings"
  | "history"
  | "search"
  | "manual"
  | "editor"
  | "help"
  | "quit";

/** The settings' key, for `formatWindowKeys`. */
export const settingsKeys = (os: OSType): string =>
  os === "macos" ? "command+," : "ctrl+,";

/** The manual's. */
export const manualKeys = (os: OSType): string =>
  os === "macos" ? "command+2" : "ctrl+2";

/** The editor's. */
export const editorKeys = (os: OSType): string =>
  os === "macos" ? "command+3" : "ctrl+3";

/** The search's in whichever window, for `formatWindowKeys`. */
export const searchKeys = (os: OSType): string =>
  os === "macos" ? "command+f" : "ctrl+f";

type Press = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/** Whether the key says `latin`, or, on a layout whose key has a letter of
 * another script there, lies where `latin` does on an English keyboard.
 * Hebrew has no letter but "/" on the key of Q, where no layout with Latin
 * letters has it. */
export const says = (press: Press, latin: string, code: string): boolean =>
  press.key.toLowerCase() === latin ||
  (press.code === code &&
    (/^[^\p{ASCII}]$/u.test(press.key) ||
      (code === "KeyQ" && press.key === "/")));

/** Whether `press`, with ⌘ held, is Shift and the key of "?". With ⌘ WebKit
 * tells what a key says in the keyboard's ⌘ layer, which on most (the
 * English ones, German) is "/" for it. Where "?" lies on the key beside "0"
 * it may be "+" (Swedish, Danish, Norwegian, Finnish), "'" (Swiss, Spanish,
 * Portuguese, Italian) or "*" (Turkish): of macOS's 262 keyboards none says
 * one of these there without having "?" on it. The few with yet another
 * character (Hungarian, Polish) aren't known, and macOS opens its Help
 * menu. */
const asksForHelp = (press: Press): boolean =>
  press.key === "?" ||
  (press.shiftKey &&
    (press.key === "/" ||
      (press.code === "Minus" && ["+", "'", "*"].includes(press.key))));

/** The window's key that `press` is, if any. AltGr is Ctrl+Alt on Windows
 * and never one of them: "@" is AltGr+Q on a German keyboard. */
export const windowKeyOf = (press: Press, os: OSType): WindowKey | null => {
  const mac = os === "macos";
  const [main, other] = mac
    ? [press.metaKey, press.ctrlKey]
    : [press.ctrlKey, press.metaKey];
  if (!main || other || press.altKey) return null;
  if (mac && asksForHelp(press)) return "help";
  if (press.shiftKey) return null;
  if (says(press, ",", "Comma")) return "settings";
  // The digit's key, whatever it types without Shift ("&" in French).
  if (press.key === "1" || press.code === "Digit1") return "history";
  if (press.key === "2" || press.code === "Digit2") return "manual";
  if (press.key === "3" || press.code === "Digit3") return "editor";
  if (says(press, "f", "KeyF")) return "search";
  if (says(press, "q", "KeyQ")) return "quit";
  return null;
};

/** What `press` does to a text: takes its last change back (⌘Z, Ctrl+Z) or
 * makes it again (with Shift, and Ctrl+Y but on macOS). */
export const textUndoOf = (
  press: Press,
  os: OSType,
): "undo" | "redo" | null => {
  const mac = os === "macos";
  const [main, other] = mac
    ? [press.metaKey, press.ctrlKey]
    : [press.ctrlKey, press.metaKey];
  if (!main || other || press.altKey) return null;
  // What the key says decides where it says a letter: Z and Y change places
  // on a German keyboard.
  if (says(press, "z", "KeyZ")) return press.shiftKey ? "redo" : "undo";
  if (!mac && !press.shiftKey && says(press, "y", "KeyY")) return "redo";
  return null;
};

/** Which way `press` goes to another place the search in a text found: on
 * macOS ⌘G, elsewhere F3 and Ctrl+G, the other way with Shift. */
export const findStepOf = (press: Press, os: OSType): FindWay | null => {
  const { ctrlKey, metaKey, altKey, shiftKey } = press;
  if (altKey) return null;
  const g = says(press, "g", "KeyG");
  const asked =
    os === "macos"
      ? g && metaKey && !ctrlKey
      : !metaKey && (ctrlKey ? g : press.key === "F3");
  if (!asked) return null;
  return shiftKey ? "previous" : "next";
};

/** Its keys, for `formatWindowKeys`. */
export const findKeys = (way: FindWay, os: OSType): string =>
  (os === "macos" ? "command+" : "") +
  (way === "previous" ? "shift+" : "") +
  (os === "macos" ? "g" : "f3");

/** Whether `press` writes something where the cursor is: a character, or the
 * paste keys, with which a dictation comes too. A space presses a button. One
 * that is typed for the person comes on macOS as one key with several letters
 * and on Windows as a key without a name. */
export const writesText = (press: Press): boolean => {
  const { key, code, ctrlKey, metaKey, altKey, shiftKey } = press;
  if (key === "Insert") return shiftKey;
  if (says(press, "v", "KeyV") && ctrlKey !== metaKey && !altKey) return true;
  const isWritten =
    [...key].length === 1
      ? key !== " "
      : key === "Unidentified" || /^(Key|Digit)/.test(code);
  // AltGr is Ctrl+Alt on Windows.
  return isWritten && !metaKey && ctrlKey <= altKey;
};

/** Whether `press` takes the last change of a page back (⌘Z, Ctrl+Z) or makes
 * it again (⇧⌘Z; Ctrl+Y, Ctrl+Shift+Z), which only a page that has such a
 * change asks. Where one types it is the text's own. */
export const pageUndoOf = (
  press: Press & Pick<KeyboardEvent, "target">,
  os: OSType,
): "undo" | "redo" | null => {
  const at = press.target;
  const inText =
    at instanceof HTMLElement &&
    (at.isContentEditable ||
      at.matches(
        'textarea, input:not([type="checkbox"], [type="radio"], [type="button"], [type="range"])',
      ));
  return inText ? null : textUndoOf(press, os);
};

/** The keys of "Undo", as the system writes them. */
export const undoKeys = (
  os: OSType,
  t: Parameters<typeof formatWindowKeys>[2],
): string => formatWindowKeys(os === "macos" ? "cmd+z" : "ctrl+z", os, t);

/** Those of "Redo". */
export const redoKeys = (
  os: OSType,
  t: Parameters<typeof formatWindowKeys>[2],
): string => formatWindowKeys(os === "macos" ? "shift+cmd+z" : "ctrl+y", os, t);

/** The page each key asks for. The backend opens it, at the one place that
 * opens it for the tray's menu and macOS's menu bar too. */
const PAGES: Record<Exclude<WindowKey, "quit">, AskedPage> = {
  settings: "settings",
  history: "history",
  search: "history_search",
  manual: "manual",
  editor: "editor",
  help: "manual",
};

/** A letter or a sign of a script other than the Latin one. */
const OTHER_SCRIPT =
  /^(?!\p{Script=Latin}|\p{Script=Common}|\p{Script=Inherited})\P{ASCII}$/u;

/** The step in a window's size that `press` asks for, on Windows and Linux,
 * by what the key types: "+" and "=" lie on many keys, with Shift or
 * without, and what is "0" with Shift on one keyboard is "=" on another. The
 * key of the digit 0 counts too where it types a letter of its own without
 * Shift ("à" in French) or another script's digit, and so do the keys that
 * are "=" and "−" on an English keyboard where they type another script's
 * letters (Hindi, Thai). */
export const zoomStepOf = (press: Press, os: OSType): ZoomStep | null => {
  if (os === "macos") return null;
  if (!press.ctrlKey || press.metaKey || press.altKey) return null;
  if (press.key === "+" || press.key === "=") return "larger";
  if (press.key === "-" || press.key === "_") return "smaller";
  if (press.key === "0") return "normal";
  if (press.code === "Digit0" && !press.shiftKey) return "normal";
  if (!OTHER_SCRIPT.test(press.key)) return null;
  if (press.code === "Equal") return "larger";
  return press.code === "Minus" ? "smaller" : null;
};

const run = (key: WindowKey): void => {
  if (key === "quit") void commands.quitApp();
  else void commands.openPage(PAGES[key]);
};

/** What a key pressed in the window does. `pagesShown`: the window shows its
 * pages, not the first setup. `search`: opens the search the window has of its
 * own, in History's place; whether it could. */
export const pressWindowKey = (
  event: KeyboardEvent,
  os: OSType,
  pagesShown: boolean,
  search?: () => boolean,
): void => {
  // The field that records takes it.
  if (keyCaptureRuns()) return;
  const key = windowKeyOf(event, os);
  const step = key ? null : zoomStepOf(event, os);
  if (step) {
    event.preventDefault();
    // Held it goes on, as in every application.
    void commands.zoomWindow(getCurrentWindow().label, step);
    return;
  }
  if (!key) return;
  const works = key === "quit" || pagesShown;
  if (key === "search" && works && search?.()) {
    event.preventDefault();
    return;
  }
  // The menu bar runs it once the page left it.
  if (os === "macos" && works && key !== "help") return;
  event.preventDefault();
  if (works && !event.repeat) run(key);
};
