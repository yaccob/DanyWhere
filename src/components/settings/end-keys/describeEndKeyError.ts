import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import { shortcutRefusalText } from "@/lib/shortcutRefusal";
import type { KeyProblem } from "@/lib/keyProblems";
import { storeKeyRefLabel } from "./keyRefLabel";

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
      shortcutRefusalText(error, t, storeKeyRefLabel(t)) ??
      t(saveKey, { error }),
    [t, saveKey],
  );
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
            : problem.code.startsWith("key-needs-modifier-on-system-shortcuts:")
              ? // DanyWhere: why a start or hold shortcut isn't taken, and
                // what helps on this system (`keyRegistration`).
                [
                  t("settings.startKeys.notTaken.systemShortcuts"),
                  ...(os === "macos"
                    ? [t("settings.startKeys.notTaken.remedyMac")]
                    : os === "linux"
                      ? [t("settings.startKeys.notTaken.remedyLinux")]
                      : []),
                ].join(" ")
              : problem.code.startsWith("key-needs-modifier-here:")
                ? t("settings.startKeys.notTaken.notYetHere")
                : describe(problem.code),
      })),
    [t, os, describe],
  );
};
