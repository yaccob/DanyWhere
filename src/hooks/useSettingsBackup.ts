import { useCallback, useEffect, useState } from "react";
import type { TFunction } from "i18next";
import { commands } from "@/bindings";

/**
 * DanyWhere: the backup "Reset All Settings" made, while there is one
 * (`get_settings_backup`): when it was made, or null.
 */
export const useSettingsBackup = () => {
  const [madeAt, setMadeAt] = useState<number | null>(null);
  const refresh = useCallback(async () => {
    const backup = await commands.getSettingsBackup();
    setMadeAt(backup ? backup.made_at_ms : null);
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh]);
  return { madeAt, refresh };
};

/** When a backup was made, in the app's language. */
export const backupDate = (madeAt: number, language: string) =>
  new Intl.DateTimeFormat(language, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(new Date(madeAt));

/** The sentence key of a failure's code (`ResetFailure::code`). */
export const failureKey = (code: string) => {
  switch (code) {
    case "busy":
      return "settings.storage.reset.failed.busy";
    case "backup-not-written":
      return "settings.storage.reset.failed.backupNotWritten";
    case "no-backup":
      return "settings.storage.reset.failed.noBackup";
    default:
      return "settings.storage.reset.failed.notDeleted";
  }
};

/** The names of the limits that stay through a reset and its restore, as
 * the page Storage and the page History show them (without a colon at
 * their end), for `staysList` and `staysNowList`. */
export const limitNames = (t: TFunction) => ({
  storage: t("settings.debug.recordingStorage.title"),
  keep: t("settings.history.keep.legend").replace(/\s*[:：]\s*$/, ""),
});
