import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import type { KeyChoiceProblem } from "@/bindings";
import { keyChoiceText } from "@/lib/keyChoice";
import { shortcutRefusalText, type Translate } from "@/lib/shortcutRefusal";
import type { KeyProblem } from "@/lib/keyProblems";
import { storeKeyRefLabel, storeLayerName } from "./keyRefLabel";

/**
 * DanyWhere: a refusal of the backend for start, hold, instruction or end
 * shortcuts (qa 2026-11-26_1810, "Prüfung und Garantien", "Schnittstelle
 * Phase 2"), as the notice says it: its own text for the codes the backend
 * gives, the shortcut a combination belongs to for a conflict
 * (`shortcutRefusalText`, a start, hold, instruction or end shortcut by its
 * keys or name), else `saveKey` ("Couldn't save the end shortcuts", the
 * start, hold or instruction shortcuts) with the reason.
 */
export const useDescribeEndKeyError = (
  saveKey = "settings.endKeys.errors.save",
) => {
  const { t } = useTranslation();
  return useCallback(
    (error: string): string =>
      shortcutRefusalText(
        error,
        t,
        storeKeyRefLabel(t),
        "",
        storeLayerName(t),
      ) ?? t(saveKey, { error }),
    [t, saveKey],
  );
};

/** The problems of a row's own keys that the field names too
 * (`keyChoiceText`), by their codes in `keyProblems`. */
const ROW_CHOICE_CODES: Record<string, KeyChoiceProblem> = {
  "key-needs-modifier-on-system-shortcuts:":
    "needs_modifier_on_system_shortcuts",
  "key-needs-modifier-here:": "needs_modifier_here",
  "key-fn-not-reported:": "fn_not_reported",
  "key-taken-elsewhere:": "taken_elsewhere",
  "key-cannot-be-registered:": "cannot_be_registered",
};

const rowChoiceText = (
  code: string,
  t: Translate,
  os: string,
): string | null => {
  const prefix = Object.keys(ROW_CHOICE_CODES).find((start) =>
    code.startsWith(start),
  );
  return prefix ? keyChoiceText(ROW_CHOICE_CODES[prefix], t, os) : null;
};

/** A problem of a shortcut's row in words (`keyProblems`). */
export interface ShownProblem {
  text: string;
  level: "error" | "warning";
}

/**
 * DanyWhere: the problems of a start, hold, instruction or end shortcut's
 * row (sidecar qa 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2)
 * in the words of the backend's refusals; an instruction or end shortcut
 * Linux doesn't take says so as a state ("Not taken on Linux: …") rather
 * than as a refusal.
 */
export const useDescribeKeyProblems = () => {
  const { t } = useTranslation();
  const os = useOsType();
  const describe = useDescribeEndKeyError();
  return useCallback(
    (problems: KeyProblem[]): ShownProblem[] =>
      problems.map((problem) => ({
        level: problem.level,
        text: problem.code.startsWith("instruction-key-needs-start-or-hold:")
          ? t("settings.instructionKeys.linuxNotTaken")
          : problem.code.startsWith("end-key-needs-start-or-hold:")
            ? t("settings.endKeys.linuxNotTaken")
            : // DanyWhere: why a start or hold shortcut isn't taken, and
              // what helps on this system (`keyRegistration`, `keyChoice`).
              (rowChoiceText(problem.code, t, os) ?? describe(problem.code)),
      })),
    [t, os, describe],
  );
};
