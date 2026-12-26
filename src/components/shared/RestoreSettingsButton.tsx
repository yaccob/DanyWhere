import React, { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { promptOrdersReplaced } from "@/stores/promptOrderCoupling";
import { forgetTakenValues } from "@/stores/valueUndoStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { backupDate, failureKey, limitNames } from "@/hooks/useSettingsBackup";

interface RestoreSettingsButtonProps {
  /** When the backup was made. */
  madeAt: number;
  variant?: "outline" | "secondary";
}

/**
 * DanyWhere: "Restore Settings": brings back the settings of before "Reset
 * All Settings" and starts DanyWhere again (`restore_settings`), after a
 * question that says what comes back and what stays as it is now (the
 * first focus on Cancel). On the page Storage and on the first setup's
 * first screen, while the backup is there.
 */
export const RestoreSettingsButton: React.FC<RestoreSettingsButtonProps> = ({
  madeAt,
  variant = "secondary",
}) => {
  const { t, i18n } = useTranslation();
  const [asking, setAsking] = useState(false);
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const restore = async () => {
    setWorking(true);
    setFailed(null);
    const result = await commands.restoreSettings();
    if (result.status === "error") {
      setWorking(false);
      setFailed(result.error);
      setAsking(false);
      return;
    }
    // DanyWhere starts again.
    promptOrdersReplaced();
    forgetTakenValues();
  };
  const close = () => {
    if (!working) setAsking(false);
  };
  const date = backupDate(madeAt, i18n.language);
  return (
    <span className="inline-flex flex-col items-start gap-1">
      <Button
        type="button"
        variant={variant}
        size="md"
        disabled={working}
        aria-description={t("settings.storage.reset.backup", { date })}
        onClick={() => {
          setFailed(null);
          setAsking(true);
        }}
      >
        {t("settings.storage.reset.restore")}
      </Button>
      {failed && (
        <span role="alert" className="text-sm text-error">
          {t(failureKey(failed))}
        </span>
      )}
      <Dialog
        open={asking}
        onOpenChange={(open) => !open && close()}
        title={t("settings.storage.reset.restoreQuestion.title")}
        description={t("settings.storage.reset.restoreQuestion.text", {
          date,
        })}
        closeLabel={t("common.close")}
        dismissible={!working}
        initialFocusRef={cancelRef as React.RefObject<HTMLElement>}
        footer={
          <>
            <Button
              ref={cancelRef}
              type="button"
              variant="secondary"
              size="md"
              disabled={working}
              onClick={close}
            >
              {t("settings.storage.reset.question.cancel")}
            </Button>
            <Button
              type="button"
              variant="primary"
              size="md"
              disabled={working}
              onClick={() => void restore()}
            >
              {working
                ? t("settings.storage.reset.restoring")
                : t("settings.storage.reset.restore")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3 text-sm text-text">
          <div>
            <h3 className="font-semibold">
              {t("settings.storage.reset.restoreQuestion.comesBack")}
            </h3>
            <p className="text-ink-2">
              {t("settings.storage.reset.question.goesList")}
            </p>
          </div>
          <div>
            <h3 className="font-semibold">
              {t("settings.storage.reset.restoreQuestion.staysNow")}
            </h3>
            <p className="text-ink-2">
              {t(
                "settings.storage.reset.restoreQuestion.staysNowList",
                limitNames(t),
              )}
            </p>
          </div>
        </div>
      </Dialog>
    </span>
  );
};
