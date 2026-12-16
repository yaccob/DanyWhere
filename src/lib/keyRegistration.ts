import type { KeyboardImplementation } from "../bindings";

/**
 * DanyWhere: how a start or hold shortcut registers on this computer, the
 * settings page's copy of `key_combo::registration` in the core (user,
 * 2026-12-06; sidecar notes
 * `2026-12-06_0545_haltetasten-loeschen-und-nachbearbeitung-je-taste`,
 * sections 5 and 6, and `2026-12-06_0715_auftrag-haltetaste-durchreichen`).
 * Both are checked against one table,
 * `src-tauri/crates/danywhere-core/src/key_combo/registration_cases.json`.
 *
 * - `tap_through`: a hold shortcut that is no start shortcut, with a
 *   keyboard key, on macOS with "Read the keyboard directly" (handy-keys):
 *   its short tap reaches the app in front.
 * - `needs_modifier_on_system_shortcuts`: no Ctrl, Alt or ⌘/Win (Shift and
 *   Fn don't count), and system shortcuts listen here, which would take the
 *   key from typing for good: not registered.
 * - `needs_modifier_here`: the same on Windows and Linux with handy-keys,
 *   until tap-through has been checked there for real.
 * - `fn_not_reported`: Fn on Windows, which the keyboard doesn't report
 *   there, whatever listens: not registered.
 * - `plain`: as always.
 */
export type KeyRegistration =
  | "plain"
  | "tap_through"
  | "needs_modifier_on_system_shortcuts"
  | "needs_modifier_here"
  | "fn_not_reported";

/** Whether `combination` holds Fn where the keyboard doesn't report it:
 * on Windows (`key_combo::registration::fn_not_reported`). */
export const fnNotReported = (combination: string, os: string): boolean =>
  os === "windows" &&
  parts(combination).some((part) => part === "fn" || part === "function");

/** Whether `combination` holds Ctrl, Alt (⌥) or ⌘/Win/Super: with none of
 * them, its key types. */
export const hasTypingGuard = (combination: string): boolean =>
  parts(combination).some((part) => GUARDS.has(part));

/** How an entry of the start (`kind` "start") or hold list registers on
 * `os` with `implementation`; a hold shortcut with the combination of a
 * start shortcut (`alsoStart`) registers as that one. */
export const keyRegistration = (
  kind: "start" | "hold",
  combination: string,
  alsoStart: boolean,
  os: string,
  implementation: KeyboardImplementation | undefined,
): KeyRegistration => {
  const isHold = kind === "hold" && !alsoStart;
  const guarded = hasTypingGuard(combination);
  if (
    (implementation === "tauri" || implementation === "handy_keys") &&
    fnNotReported(combination, os)
  ) {
    return "fn_not_reported";
  }
  switch (implementation) {
    case "tauri":
      return guarded ? "plain" : "needs_modifier_on_system_shortcuts";
    case "handy_keys":
      if (os === "macos") {
        return isHold && hasKeyboardKey(combination) ? "tap_through" : "plain";
      }
      return guarded ? "plain" : "needs_modifier_here";
    default:
      return "plain";
  }
};

/** The names of a combination, lower case (`ctrl+Space` → `ctrl`, `space`). */
const parts = (combination: string): string[] =>
  combination
    .split("+")
    .map((part) => part.trim().toLowerCase())
    .filter((part) => part !== "");

/** The names of Ctrl, Alt (⌥) and ⌘/Win/Super, either side, as the core
 * reads them (`key_combo::modifiers`, `parse_single`). */
const GUARDS = new Set([
  "ctrl",
  "control",
  "ctrlleft",
  "ctrl_left",
  "lctrl",
  "controlleft",
  "control_left",
  "lcontrol",
  "ctrlright",
  "ctrl_right",
  "rctrl",
  "controlright",
  "control_right",
  "rcontrol",
  "opt",
  "option",
  "alt",
  "optleft",
  "opt_left",
  "lopt",
  "optionleft",
  "option_left",
  "loption",
  "altleft",
  "alt_left",
  "lalt",
  "optright",
  "opt_right",
  "ropt",
  "optionright",
  "option_right",
  "roption",
  "altright",
  "alt_right",
  "ralt",
  "altgr",
  "cmd",
  "command",
  "meta",
  "super",
  "win",
  "windows",
  "cmdleft",
  "cmd_left",
  "lcmd",
  "commandleft",
  "command_left",
  "lcommand",
  "superleft",
  "super_left",
  "winleft",
  "win_left",
  "windowsleft",
  "windows_left",
  "metaleft",
  "meta_left",
  "cmdright",
  "cmd_right",
  "rcmd",
  "commandright",
  "command_right",
  "rcommand",
  "superright",
  "super_right",
  "winright",
  "win_right",
  "windowsright",
  "windows_right",
  "metaright",
  "meta_right",
]);

/** The other modifiers' names: Shift and Fn, either side. */
const OTHER_MODIFIERS = new Set([
  "shift",
  "shiftleft",
  "shift_left",
  "lshift",
  "shiftright",
  "shift_right",
  "rshift",
  "fn",
  "function",
]);

/** The mouse buttons' names (`key_combo::key`). */
const MOUSE = new Set([
  "mouseleft",
  "leftclick",
  "lmb",
  "mouse1",
  "mouseright",
  "rightclick",
  "rmb",
  "mouse2",
  "mousemiddle",
  "middleclick",
  "mmb",
  "mouse3",
  "mousex1",
  "mouse4",
  "back",
  "xbutton1",
  "mousex2",
  "mouse5",
  "forward",
  "xbutton2",
]);

/** Whether `combination` has a keyboard key (not modifiers alone, not a
 * mouse button): only such a key can be handed back to the app. */
const hasKeyboardKey = (combination: string): boolean =>
  parts(combination).some(
    (part) =>
      !GUARDS.has(part) && !OTHER_MODIFIERS.has(part) && !MOUSE.has(part),
  );
