import React, { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { promptOrdersReplaced } from "@/stores/promptOrderCoupling";
import { forgetTakenValues } from "@/stores/valueUndoStore";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { RestoreSettingsButton } from "../../shared/RestoreSettingsButton";
import {
  backupDate,
  failureKey,
  limitNames,
  useSettingsBackup,
} from "@/hooks/useSettingsBackup";

/**
 * DanyWhere: Application settings › Storage › Reset: "Reset All Settings"
 * after a question that says what goes and what stays, the backup it keeps
 * with "Restore Settings" and "Delete Backup" (`danywhere_core::settings::reset`).
 * The first focus of each question is on Cancel.
 */
export const ResetAllSettings: React.FC = () => {
  const { t, i18n } = useTranslation();
  const { madeAt, refresh } = useSettingsBackup();
  const [asking, setAsking] = useState<"reset" | "delete" | null>(null);
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const date = madeAt === null ? null : backupDate(madeAt, i18n.language);

  const close = () => {
    if (working) return;
    setAsking(null);
    setFailed(null);
  };
  const reset = async () => {
    setWorking(true);
    setFailed(null);
    const result = await commands.resetAllSettings();
    if (result.status === "error") {
      setWorking(false);
      setFailed(result.error);
      return;
    }
    // DanyWhere starts again, into its first setup.
    promptOrdersReplaced();
    forgetTakenValues();
  };
  const deleteBackup = async () => {
    setFailed(null);
    const result = await commands.deleteSettingsBackup();
    if (result.status === "error") {
      setFailed(result.error);
      return;
    }
    setAsking(null);
    await refresh();
  };

  return (
    <SettingsGroup title={t("settings.storage.reset.title")}>
      <div className="flex flex-col gap-3 px-4 py-3">
        <p className="text-sm text-ink-2">
          {t("settings.storage.reset.description")}
        </p>
        <div>
          <Button
            type="button"
            variant="secondary"
            size="md"
            onClick={() => setAsking("reset")}
          >
            {t("settings.storage.reset.button")}
          </Button>
        </div>
        {date !== null && madeAt !== null && (
          <div className="flex flex-col gap-2 border-t border-line pt-3">
            <p className="text-sm text-ink-2">
              {t("settings.storage.reset.backup", { date })}
            </p>
            <div className="flex flex-wrap items-start gap-2">
              <RestoreSettingsButton madeAt={madeAt} />
              <Button
                type="button"
                variant="danger-ghost"
                size="md"
                onClick={() => setAsking("delete")}
              >
                {t("settings.storage.reset.deleteBackup")}
              </Button>
            </div>
          </div>
        )}
      </div>
      <Dialog
        open={asking === "reset"}
        onOpenChange={(open) => !open && close()}
        title={t("settings.storage.reset.question.title")}
        description={t("settings.storage.reset.question.text")}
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
              variant="danger"
              size="md"
              disabled={working}
              onClick={() => void reset()}
            >
              {working
                ? t("settings.storage.reset.question.working")
                : t("settings.storage.reset.question.confirm")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3 text-sm text-text">
          <div>
            <h3 className="font-semibold">
              {t("settings.storage.reset.question.goes")}
            </h3>
            <p className="text-ink-2">
              {t("settings.storage.reset.question.goesList")}
            </p>
          </div>
          <div>
            <h3 className="font-semibold">
              {t("settings.storage.reset.question.stays")}
            </h3>
            <p className="text-ink-2">
              {t("settings.storage.reset.question.staysList", limitNames(t))}
            </p>
          </div>
          {date !== null && (
            <p className="text-ink-2">
              {t("settings.storage.reset.question.earlierKept", { date })}
            </p>
          )}
          {failed && (
            <p role="alert" className="text-error">
              {t(failureKey(failed))}
            </p>
          )}
        </div>
      </Dialog>
      <Dialog
        open={asking === "delete"}
        onOpenChange={(open) => !open && close()}
        title={t("settings.storage.reset.deleteQuestion.title")}
        description={
          date === null
            ? undefined
            : t("settings.storage.reset.deleteQuestion.text", { date })
        }
        closeLabel={t("common.close")}
        initialFocusRef={cancelRef as React.RefObject<HTMLElement>}
        footer={
          <>
            <Button
              ref={cancelRef}
              type="button"
              variant="secondary"
              size="md"
              onClick={close}
            >
              {t("settings.storage.reset.question.cancel")}
            </Button>
            <Button
              type="button"
              variant="danger"
              size="md"
              onClick={() => void deleteBackup()}
            >
              {t("settings.storage.reset.deleteBackup")}
            </Button>
          </>
        }
      >
        {failed ? (
          <p role="alert" className="text-sm text-error">
            {t(failureKey(failed))}
          </p>
        ) : null}
      </Dialog>
    </SettingsGroup>
  );
};
