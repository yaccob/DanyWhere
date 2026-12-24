/**
 * DanyWhere: the name of the key a person presses for the system's shortcuts
 * (Tauri's plugin). The event tells a key's place ("KeyY"), and macOS
 * registers places. Windows and X11 register what a key says: on a German
 * keyboard the key at the place of "Y" says Z, and a field that stored its
 * place got the other key. So Windows' virtual key names it there, and on
 * Linux the names that end at its place (`key_combo::pressed_keys`, asked
 * from the backend as a field begins to listen and as the keys go up). Both
 * sides read one table, `pressed_keys_cases.json`.
 */
import { commands } from "@/bindings";
import { recordedKeyName, type OSType } from "./keyboard";

/** The names that take the key at each place on this keyboard
 * (`get_pressed_key_names`); empty where the window decides alone. */
export type PressedKeyNames = Partial<Record<string, string[]>>;

/** How long a field waits for the names before it goes by the places. */
const NAMES_WITHIN_MS = 1000;

/** Asks for the names of this keyboard; none where nobody answers in time. */
export const askPressedKeyNames = async (
  os: OSType,
): Promise<PressedKeyNames> => {
  if (os !== "linux") return {};
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<PressedKeyNames>((resolve) => {
    timer = setTimeout(() => resolve({}), NAMES_WITHIN_MS);
  });
  try {
    return (await Promise.race([commands.getPressedKeyNames(), late])) ?? {};
  } catch (error) {
    console.error("Couldn't ask for the keyboard's keys:", error);
    return {};
  } finally {
    clearTimeout(timer);
  }
};

export interface PressedKey {
  name: string;
  /** The system's shortcuts have no name for this key: `name` is only what
   * it says, and would take another key or none. */
  refused: boolean;
}

/** The keys one writes with, whose sign depends on the layout. */
const WRITES =
  /^(Key[A-Z]|Digit\d|Minus|Equal|BracketLeft|BracketRight|Semicolon|Quote|Backquote|Backslash|Comma|Period|Slash|Intl\w+)$/;

/** Windows' virtual keys for signs, by the name with which global-hotkey 0.8
 * registers each: the signs of the English keyboard, whatever is printed on
 * the key that has the virtual key here. */
const VIRTUAL_SIGNS: Record<number, string | undefined> = {
  186: ";",
  187: "=",
  188: ",",
  189: "-",
  190: ".",
  191: "/",
  192: "`",
  219: "[",
  220: "\\",
  221: "]",
  222: "'",
};

/** 0 and 229 name no key: none was told, or an input method has it. */
const virtualKeyKnown = (e: KeyboardEvent): boolean =>
  !!e.keyCode && e.keyCode !== 229;

const virtualKeyName = (keyCode: number): string | undefined =>
  (keyCode >= 48 && keyCode <= 57) || (keyCode >= 65 && keyCode <= 90)
    ? String.fromCharCode(keyCode).toLowerCase()
    : VIRTUAL_SIGNS[keyCode];

/** What the key says, for the field that refuses it; "+" joins keys. */
const said = (e: KeyboardEvent, os: OSType): string => {
  if (e.key === "+") return "plus";
  return [...(e.key ?? "")].length === 1
    ? e.key.toLowerCase()
    : recordedKeyName(e, os);
};

export const pressedKey = (
  e: KeyboardEvent,
  os: OSType,
  names: PressedKeyNames,
): PressedKey => {
  const byPlace = { name: recordedKeyName(e, os), refused: false };
  if (!WRITES.test(e.code ?? "")) return byPlace;
  let name: string | undefined;
  if (os === "windows" && virtualKeyKnown(e)) {
    name = virtualKeyName(e.keyCode);
  } else if (os === "linux" && names[e.code]) {
    const here = names[e.code] ?? [];
    // Two layouts beside each other give one key two letters.
    const letter = e.key?.toLowerCase();
    name = /^[a-z]$/.test(letter ?? "")
      ? (here.find((one) => one === letter) ?? here[0])
      : here[0];
  } else {
    return byPlace;
  }
  return name === undefined
    ? { name: said(e, os), refused: true }
    : { name, refused: false };
};
