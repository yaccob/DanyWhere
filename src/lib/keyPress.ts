/**
 * DanyWhere: whether two stored combinations are the same, as the recording
 * decides it: the window's copy of `key_sides::same_press` and
 * `key_sides::identical_press` in the core, with the core's names for every
 * modifier and key (`key_combo::modifiers`, `key_combo::key`). Both are
 * checked against one table,
 * `src-tauri/crates/danywhere-core/src/key_sides_cases.json`.
 *
 * A copy rather than a command, so that the shortcut editors check a list
 * while it is typed, without waiting for the backend.
 */

/** The modifier bits, as `key_combo::Modifiers` has them. */
const CMD_LEFT = 1 << 0;
const SHIFT_LEFT = 1 << 1;
const CTRL_LEFT = 1 << 2;
const OPT_LEFT = 1 << 3;
const FN = 1 << 4;
const CMD_RIGHT = 1 << 5;
const SHIFT_RIGHT = 1 << 6;
const CTRL_RIGHT = 1 << 7;
const OPT_RIGHT = 1 << 8;

/** The modifier groups, each as (left, right). */
const GROUPS: readonly (readonly [number, number])[] = [
  [CTRL_LEFT, CTRL_RIGHT],
  [OPT_LEFT, OPT_RIGHT],
  [SHIFT_LEFT, SHIFT_RIGHT],
  [CMD_LEFT, CMD_RIGHT],
];

/** Every name of a modifier with its bits (`Modifiers::parse_single`). */
const MODIFIERS = new Map<string, number>();
const name = (bits: number, ...names: string[]) => {
  for (const n of names) MODIFIERS.set(n, bits);
};
name(CMD_LEFT | CMD_RIGHT, "cmd", "command", "meta", "super", "win", "windows");
name(SHIFT_LEFT | SHIFT_RIGHT, "shift");
name(CTRL_LEFT | CTRL_RIGHT, "ctrl", "control");
name(OPT_LEFT | OPT_RIGHT, "opt", "option", "alt");
name(FN, "fn", "function");
name(
  CMD_LEFT,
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
);
name(SHIFT_LEFT, "shiftleft", "shift_left", "lshift");
name(
  CTRL_LEFT,
  "ctrlleft",
  "ctrl_left",
  "lctrl",
  "controlleft",
  "control_left",
  "lcontrol",
);
name(
  OPT_LEFT,
  "optleft",
  "opt_left",
  "lopt",
  "optionleft",
  "option_left",
  "loption",
  "altleft",
  "alt_left",
  "lalt",
);
name(
  CMD_RIGHT,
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
);
name(SHIFT_RIGHT, "shiftright", "shift_right", "rshift");
name(
  CTRL_RIGHT,
  "ctrlright",
  "ctrl_right",
  "rctrl",
  "controlright",
  "control_right",
  "rcontrol",
);
name(
  OPT_RIGHT,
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
);

/** Every name of a key, lower case, with the key it stands for
 * (`Key::from_str`); a key with one name stands for itself. */
const KEYS = new Map<string, string>();
const key = (...names: string[]) => {
  for (const n of names) KEYS.set(n, names[0]);
};
for (const c of "abcdefghijklmnopqrstuvwxyz") key(c);
for (let n = 0; n <= 9; n += 1) {
  key(`${n}`, `num${n}`);
  key(`keypad${n}`);
}
for (let n = 1; n <= 24; n += 1) key(`f${n}`);
for (const k of ["playpause", "stop", "prevtrack", "nexttrack"]) key(k);
key("space", " ");
key("return", "enter");
key("tab");
key("escape", "esc");
key("delete", "backspace");
key("forwarddelete", "del");
key("insert", "ins");
key("pause", "break");
for (const k of ["home", "end", "pageup", "pagedown"]) key(k);
key("left", "leftarrow");
key("right", "rightarrow");
key("up", "uparrow");
key("down", "downarrow");
key("-", "minus");
key("=", "equal", "equals");
key("[", "leftbracket");
key("]", "rightbracket");
key("\\", "backslash");
key(";", "semicolon");
key("'", "quote");
key(",", "comma");
key(".", "period");
key("/", "slash");
key("`", "grave", "backtick");
key("§", "section");
key("¥", "jisyen", "yen");
key("jisunderscore");
key("eisu", "jiseisu", "英数");
key("kana", "jiskana", "かな");
key("keypad.", "keypaddecimal");
key("keypad*", "keypadmultiply");
key("keypad+", "keypadplus");
key("keypadclear");
key("keypad/", "keypaddivide");
key("keypadenter");
key("keypad-", "keypadminus");
key("keypad=", "keypadequals");
key("keypad,", "keypadcomma");
key("capslock", "caps");
key("scrolllock", "scroll");
key("numlock");
key("printscreen", "prtsc", "sysrq");
key("contextmenu", "menu", "apps", "application");
key("mouseleft", "leftclick", "lmb", "mouse1");
key("mouseright", "rightclick", "rmb", "mouse2");
key("mousemiddle", "middleclick", "mmb", "mouse3");
key("mousex1", "mouse4", "back", "xbutton1");
key("mousex2", "mouse5", "forward", "xbutton2");
key("dictation", "voice", "globe");

/** A parsed combination: its modifier bits and its key, if any. */
interface Combination {
  modifiers: number;
  key: string | null;
}

/** `keys` as `Hotkey::from_str` reads it; null where it doesn't parse (an
 * unknown name, two keys, or nothing at all). */
const parse = (keys: string): Combination | null => {
  const text = keys.trim();
  if (text === "") return null;
  let modifiers = 0;
  let found: string | null = null;
  for (const raw of text.split("+")) {
    const part = raw.trim();
    if (part === "") continue;
    const lower = part.toLowerCase();
    const bits = MODIFIERS.get(lower);
    if (bits !== undefined) {
      modifiers |= bits;
      continue;
    }
    const k = KEYS.get(lower);
    if (k === undefined || found !== null) return null;
    found = k;
  }
  if (modifiers === 0 && found === null) return null;
  return { modifiers, key: found };
};

const NO_KEY = 1;
const LEFT = 2;
const RIGHT = 4;

/** Which keys of group (`left`, `right`) a press may hold for `modifiers`
 * to fire: none, the left, the right, or either. */
const held = (modifiers: number, left: number, right: number): number => {
  const l = (modifiers & left) !== 0;
  const r = (modifiers & right) !== 0;
  if (l && r) return LEFT | RIGHT;
  if (l) return LEFT;
  if (r) return RIGHT;
  return NO_KEY;
};

/** Whether every press that fires `inner` fires `outer` too. */
const covers = (outer: Combination, inner: Combination): boolean =>
  outer.key === inner.key &&
  (outer.modifiers & FN) === (inner.modifiers & FN) &&
  GROUPS.every(
    ([left, right]) =>
      (held(inner.modifiers, left, right) &
        ~held(outer.modifiers, left, right)) ===
      0,
  );

/** What doesn't parse counts as the same only when written the same, case
 * aside (Rust's `eq_ignore_ascii_case` on the trimmed text). */
const writtenTheSame = (a: string, b: string): boolean => {
  const ascii = (text: string) =>
    text.trim().replace(/[A-Z]/g, (c) => c.toLowerCase());
  return ascii(a) === ascii(b);
};

/** Whether one press fires both `a` and `b`, holding one key of each
 * modifier: `ctrl+return` and `ctrl_left+return` are (the left Ctrl), the
 * left and the right Ctrl with Return aren't. Two entries of one list, and
 * an end and an instruction shortcut, can't be such a pair. */
export const samePress = (a: string, b: string): boolean => {
  const first = parse(a);
  const second = parse(b);
  if (!first || !second) return writtenTheSame(a, b);
  return (
    first.key === second.key &&
    (first.modifiers & FN) === (second.modifiers & FN) &&
    GROUPS.every(
      ([left, right]) =>
        (held(first.modifiers, left, right) &
          held(second.modifiers, left, right)) !==
        0,
    )
  );
};

/** Whether `a` and `b` fire on exactly the same presses: the same
 * combination, however it is written (`ctrl+return` and `Control+Enter`,
 * but not `ctrl_left+return`). */
export const identicalPress = (a: string, b: string): boolean => {
  const first = parse(a);
  const second = parse(b);
  if (!first || !second) return writtenTheSame(a, b);
  return covers(first, second) && covers(second, first);
};

/** The key of a combination that goes down last and is let go of
 * (`Down::main_key` in the core), however it is written; one of modifiers
 * alone is its own, whichever side they are on (`keys::same_key` in the core).
 * Two combinations with the same one can't be down
 * beside each other. */
export const mainKeyOf = (keys: string): string => {
  const read = parse(keys);
  if (!read) return keys.trim().toLowerCase();
  const kinds = GROUPS.map(([left, right]) => read.modifiers & (left | right));
  const pressed = kinds.map((sides) => (sides ? 1 : 0)).join("");
  return read.key ?? `modifiers ${pressed}${read.modifiers & FN ? "1" : "0"}`;
};

/** The keys macOS reports with Fn, whether or not a finger is on that
 * (`key_codes::comes_with_fn` in the core). */
const WITH_FN = new Set([
  ...["left", "right", "up", "down", "home", "end", "pageup", "pagedown"],
  ...["forwarddelete", "insert", "dictation"],
  ...Array.from({ length: 20 }, (_, n) => `f${n + 1}`),
]);

/** Whether DanyWhere can press `keys` in the app in front, the window's copy
 * of `key_codes::can_be_pressed`: a key of the keyboard, not modifiers alone, a
 * mouse button or a key held with Fn. Both are held to
 * `src-tauri/crates/danywhere-core/src/key_combo/sent_keys_cases.json`. */
export const canBePressed = (keys: string): boolean => {
  const read = parse(keys);
  if (!read?.key || read.key.startsWith("mouse")) return false;
  return (read.modifiers & FN) === 0 || WITH_FN.has(read.key);
};
