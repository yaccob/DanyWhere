// DanyWhere: the words for the keys another app holds
// (`danywhere_core::key_lock`), which the overlay and the settings window's
// bar share.
import type { KeyLock, KeyLockRemedy } from "@/bindings";
import { getLanguageDirection } from "@/lib/utils/rtl";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";

type Translate = (key: string, options?: Record<string, unknown>) => string;

const STEPS: Record<KeyLockRemedy, string> = {
  text_field: "overlay.keyLock.textField",
  terminal_menu: "overlay.keyLock.terminalMenu",
  iterm_menu: "overlay.keyLock.itermMenu",
  password_manager: "overlay.keyLock.passwordManager",
  lock_screen: "overlay.keyLock.lockScreen",
};

/** The step that most likely lets go of the keys. */
export const keyLockStep = (lock: KeyLock, t: Translate): string =>
  t(STEPS[lock.remedy], { name: lock.holder ?? "" });

// Unicode's left-to-right isolate and its end.
const LTR = "\u2066";
const END = "\u2069";

/**
 * Names a combination for a sentence in `language`. In an Arabic or Hebrew
 * one its keys stay left to right, as `ReadyNotice.tsx` explains.
 */
export const combinationNamer =
  (osType: OSType, t: Translate, language: string) =>
  (combination: string): string => {
    const name = formatKeyCombination(combination, osType, t);
    return getLanguageDirection(language) === "rtl"
      ? `${LTR}${name}${END}`
      : name;
  };
