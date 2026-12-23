/**
 * DanyWhere: the window's own keys. On Windows and Linux Ctrl+, opens the
 * settings, Ctrl+1 History, Ctrl+F its search, and Ctrl+Q ends DanyWhere as
 * the tray's Quit does. On macOS the menu bar has them with ⌘
 * (`danywhere_core::menu_bar`) and one more, ⌘? for the manual; it gets a key
 * only after the window's page left it, so the window keeps from it what a
 * press may not do now.
 *
 * They are keys of the window, never registered with the system: they work
 * while the window is in front. A field that records a combination gets them
 * itself (`keyCapture.ts`). The pages' keys do nothing where the window shows
 * no pages (the first setup) or a dialog is open over one, whose text a
 * change of the page would drop; Quit always works, once what is typed in a
 * field that saves as it is left is saved (`fieldSaves.ts`).
 */
import { commands, type SettingsPage } from "@/bindings";
import { quitOnceSaved } from "./fieldSaves";
import { keyCaptureRuns } from "./keyCapture";
import type { OSType } from "./utils/keyboard";

export type WindowKey = "settings" | "history" | "search" | "manual" | "quit";

/** The settings' key where the window itself has it (Windows and Linux), for
 * `formatKeyCombination`. */
export const SETTINGS_KEYS = "ctrl+,";

type Press = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/** Whether the key says `latin`, or, on a layout whose key has a letter of
 * another script there, lies where `latin` does on an English keyboard.
 * Hebrew has no letter but "/" on the key of Q, where no layout with Latin
 * letters has it. */
const says = (press: Press, latin: string, code: string): boolean =>
  press.key.toLowerCase() === latin ||
  (press.code === code &&
    (/^[^\p{ASCII}]$/u.test(press.key) ||
      (code === "KeyQ" && press.key === "/")));

/** The window's key that `press` is, if any. AltGr is Ctrl+Alt on Windows
 * and never one of them: "@" is AltGr+Q on a German keyboard. */
export const windowKeyOf = (press: Press, os: OSType): WindowKey | null => {
  const mac = os === "macos";
  const [main, other] = mac
    ? [press.metaKey, press.ctrlKey]
    : [press.ctrlKey, press.metaKey];
  if (!main || other || press.altKey) return null;
  // The manual's key is a "?", which most layouts have on Shift.
  if (mac && press.key === "?") return "manual";
  if (press.shiftKey) return null;
  if (says(press, ",", "Comma")) return "settings";
  // The digit's key, whatever it types without Shift ("&" in French).
  if (press.key === "1" || press.code === "Digit1") return "history";
  if (says(press, "f", "KeyF")) return "search";
  if (says(press, "q", "KeyQ")) return "quit";
  return null;
};

const dialogOpen = (): boolean =>
  document.querySelector('[role="dialog"][aria-modal="true"]') !== null;

/** The page each key asks for. The backend opens it, at the one place that
 * opens it for the tray's menu and macOS's menu bar too. */
const PAGES: Record<Exclude<WindowKey, "quit">, SettingsPage> = {
  settings: "settings",
  history: "history",
  search: "history_search",
  manual: "manual",
};

const run = (key: WindowKey): void => {
  if (key === "quit") void quitOnceSaved();
  else void commands.openPage(PAGES[key]);
};

/** What a key pressed in the window does. `pagesShown`: the window shows its
 * pages, not the first setup. */
export const pressWindowKey = (
  event: KeyboardEvent,
  os: OSType,
  pagesShown: boolean,
): void => {
  // The field that records takes it.
  if (keyCaptureRuns()) return;
  const key = windowKeyOf(event, os);
  if (!key) return;
  const works = key === "quit" || (pagesShown && !dialogOpen());
  // The menu bar runs it once the page left it.
  if (os === "macos" && works) return;
  event.preventDefault();
  if (works && !event.repeat) run(key);
};
