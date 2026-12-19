import type { KeyChoiceProblem } from "@/bindings";
import type { Translate } from "./shortcutRefusal";

/**
 * DanyWhere: why keys chosen for a shortcut can't work on this computer
 * (`danywhere_core::key_choice`), in words: the field says it at once, in
 * the setup and in the settings alike, and a row says it of the keys it
 * holds. The same sentences as the rows' states (`describeEndKeyError.ts`);
 * the system shortcuts' with what helps on `os`.
 */
export const keyChoiceText = (
  problem: KeyChoiceProblem,
  t: Translate,
  os: string,
): string => {
  switch (problem) {
    case "fn_not_reported":
      return t("settings.startKeys.notTaken.fnNotReported");
    case "needs_modifier_here":
      return t("settings.startKeys.notTaken.notYetHere");
    case "taken_elsewhere":
      return t("settings.startKeys.notTaken.takenElsewhere");
    case "cannot_be_registered":
      return t("settings.startKeys.notTaken.cannotRegister");
    case "needs_modifier_on_system_shortcuts":
      return [
        t("settings.startKeys.notTaken.systemShortcuts"),
        ...(os === "macos"
          ? [t("settings.startKeys.notTaken.remedyMac")]
          : os === "linux"
            ? [t("settings.startKeys.notTaken.remedyLinux")]
            : []),
      ].join(" ");
  }
};

/** The start of the code a change refuses such keys with
 * (`key_choice::refusal`). */
const REFUSAL_PREFIX = "key-choice:";

const PROBLEMS: readonly KeyChoiceProblem[] = [
  "fn_not_reported",
  "needs_modifier_on_system_shortcuts",
  "needs_modifier_here",
  "taken_elsewhere",
  "cannot_be_registered",
];

/** The problem a refusal of the backend names (`key-choice:<problem>`);
 * null for any other refusal. */
export const keyChoiceRefusal = (error: string): KeyChoiceProblem | null => {
  const at = error.indexOf(REFUSAL_PREFIX);
  if (at < 0) return null;
  const name = error.slice(at + REFUSAL_PREFIX.length).trim();
  return PROBLEMS.find((problem) => problem === name) ?? null;
};
