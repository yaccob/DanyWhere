import type { AppendKey, AppendPart } from "../bindings";
import type { DropdownOption } from "../components/ui/Dropdown";
import { keycapLabel, type OSType } from "./utils/keyboard";

/**
 * DanyWhere: the words and the key selection of the "Append" field
 * (append_text.rs). Rust splits the stored value into text and key presses,
 * composes it again and says which key presses this system offers; this
 * puts the parts into words and the key presses into the app's notation.
 */

type Translate = (key: string, options?: Record<string, unknown>) => string;

const PREFIX = "settings.advanced.appendText";

/** The selection's entry for no key press. */
export const NO_KEY = "none";

/** Each key press as a shortcut binding, for the app's keycap labels. */
const BINDINGS: Record<AppendKey, string> = {
  enter: "enter",
  tab: "tab",
  shift_enter: "shift+enter",
  cmd_enter: "super+enter",
  ctrl_enter: "ctrl+enter",
};

/** A key press as a workflow's file has it: "Shift+Enter". */
export const appendKeyStored = (key: AppendKey): string =>
  BINDINGS[key]
    .split("+")
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join("+");

/**
 * A key press as the app shows shortcuts on `os`: "⌘↩" on the Mac,
 * "Strg+Eingabe" elsewhere in German.
 */
export const appendKeyLabel = (
  key: AppendKey,
  os: OSType,
  t: Translate,
): string => keycapLabel(BINDINGS[key], os, t);

/** One part in words, as the preview names it: "space", "the ↩ key". */
export const partWords = (
  part: AppendPart,
  t: Translate,
  os: OSType,
): string => {
  switch (part.kind) {
    case "text":
      return t(`${PREFIX}.preview.text`, { text: part.text });
    case "space":
      return t(`${PREFIX}.preview.space`);
    case "new_line":
      return t(`${PREFIX}.preview.newLine`);
    case "tab":
      return t(`${PREFIX}.preview.tab`);
    case "key":
      return t(`${PREFIX}.preview.key`, {
        key: appendKeyLabel(part.key, os, t),
      });
  }
};

/**
 * The parts in words, in their order, e.g. "Space, then the Enter key";
 * "Nothing is appended" for none. `locale` capitalizes the first letter.
 */
export const describeAppend = (
  parts: AppendPart[],
  t: Translate,
  os: OSType,
  locale?: string,
): string => {
  if (parts.length === 0) return t(`${PREFIX}.preview.nothing`);
  const sentence = parts
    .map((part) => partWords(part, t, os))
    .reduce((first, next) => t(`${PREFIX}.preview.then`, { first, next }));
  return sentence.charAt(0).toLocaleUpperCase(locale) + sentence.slice(1);
};

/**
 * The entries of the selection for key press `index` of `keys` (one past
 * the last for the selection that adds one): no key press, then the ones
 * `offered` here, and for a stored key press this system doesn't offer an
 * extra entry at the end, which keeps it until another is chosen. Each key
 * press has a selection of its own, so several follow each other: "Tab,
 * then Enter" (user, 2026-12-11, 271 a).
 */
export const keySlotOptions = (
  offered: AppendKey[],
  keys: AppendKey[],
  index: number,
  t: Translate,
  os: OSType,
): DropdownOption[] => {
  const options: DropdownOption[] = [
    { value: NO_KEY, label: t(`${PREFIX}.keyNone`) },
    ...offered.map((key) => ({
      value: key,
      label: appendKeyLabel(key, os, t),
    })),
  ];
  const stored = keys[index];
  if (stored !== undefined && !offered.includes(stored)) {
    options.push({
      value: stored,
      label: appendKeyLabel(stored, os, t),
      description: t(`${PREFIX}.keyKept`),
    });
  }
  return options;
};

/** The key presses once `value` is chosen in the selection of key press
 * `index`: it takes that one's place, or, one past the last, follows them;
 * no key press takes that one out, and the others keep their order. */
export const keysWithChoice = (
  keys: AppendKey[],
  index: number,
  value: string,
): AppendKey[] => {
  if (value === NO_KEY) return keys.filter((_, at) => at !== index);
  const key = value as AppendKey;
  return index < keys.length
    ? keys.map((old, at) => (at === index ? key : old))
    : [...keys, key];
};
