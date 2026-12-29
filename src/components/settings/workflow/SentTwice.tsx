import React from "react";
import { useTranslation } from "react-i18next";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";

/** DanyWhere: below a key's actions, the keys that arrive twice there, since
 * one action presses them and another the key that ended the recording
 * (`sentTwice`); allowed, so it is only said. */
export const SentTwice: React.FC<{ keys: readonly string[]; os: OSType }> = ({
  keys,
  os,
}) => {
  const { t, i18n } = useTranslation();
  return (
    <>
      {keys.map((key) => (
        <p key={key} className="mt-1 text-ink-2" data-testid="sent-twice">
          {t("settings.workflow.box.sentTwice", {
            keys: combinationNamer(os, t, i18n.language)(key),
          })}
        </p>
      ))}
    </>
  );
};
