import React from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { typesACharacter } from "./circleFacts";

/** DanyWhere: said at a key that types a character by itself: while
 * its circle applies, nobody can type it. Nothing at any other key. */
export const TakesFromTyping: React.FC<{
  keys: string;
  os: OSType;
}> = ({ keys, os }) => {
  const { t } = useTranslation();
  if (!typesACharacter(keys)) return null;
  return (
    <p className="text-ink-2" data-testid="workflow-takes-letter">
      {t("settings.workflow.edit.takesFromTyping", {
        keys: formatKeyCombination(keys, os, t),
      })}
    </p>
  );
};
