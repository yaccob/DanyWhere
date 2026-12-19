import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ImportConsent, ImportPreview } from "@/bindings";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";

interface ProfileImportDialogProps {
  open: boolean;
  /** What the file brings along (`inspect_profile_import`). */
  preview: ImportPreview | null;
  /** The shown names of the applications the profile would be used for. */
  appNames: string[];
  /** The shown provider and model its dictations would be post-processed
   * by; `null` while it never post-processes. */
  postProcessTarget: string | null;
  /** The shown name of the provider the file's key belongs to. */
  keyProviderName: string;
  /** A message under the password field, e.g. a wrong password. */
  error?: string | null;
  /** While the key is decrypted (about a second) and the profile stored. */
  busy?: boolean;
  /** Import with the file's key (`password`) or without it (`null`), taking
   * from the file what `consent` names. */
  onImport: (password: string | null, consent: ImportConsent) => void;
  onCancel: () => void;
}

/**
 * Shows what a profile file brings along before anything is imported, and
 * asks for what an import takes only with the user's consent: a program the
 * profile runs to insert text, another address for the custom provider, and
 * the password of the file's API key.
 */
export const ProfileImportDialog: React.FC<ProfileImportDialogProps> = ({
  open,
  preview,
  appNames,
  postProcessTarget,
  keyProviderName,
  error,
  busy = false,
  onImport,
  onCancel,
}) => {
  const { t } = useTranslation();
  const [password, setPassword] = useState("");
  const [allowScript, setAllowScript] = useState(false);
  const [allowAddress, setAllowAddress] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const formId = useId();

  // A new dialog starts empty: nothing typed or ticked stays around.
  useEffect(() => {
    if (!open) {
      setPassword("");
      setAllowScript(false);
      setAllowAddress(false);
      setProblem(null);
    }
  }, [open]);

  const scriptPath = preview?.needs_consent.external_script_path ?? null;
  const address = preview?.needs_consent.custom_base_url ?? null;
  const hasKey = preview?.has_api_key ?? false;
  const name = preview?.name ?? "";

  // A consent holds for exactly the value shown here.
  const consent = (): ImportConsent => ({
    external_script_path: allowScript ? scriptPath : null,
    custom_base_url: allowAddress ? address : null,
  });

  const submit = (event?: React.FormEvent) => {
    event?.preventDefault();
    if (busy) return;
    if (hasKey && password === "") {
      setProblem(t("settings.profileTransfer.errors.empty_password"));
      return;
    }
    setProblem(null);
    onImport(hasKey ? password : null, consent());
  };

  const shownError = problem ?? error ?? null;

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !busy) onCancel();
      }}
      dismissible={!busy}
      closeLabel={t("common.close")}
      title={t("settings.profileTransfer.importTitle", { name })}
      description={t("settings.profileTransfer.importIntro")}
      footer={
        <>
          {hasKey && (
            <Button
              variant="secondary"
              size="sm"
              disabled={busy}
              onClick={() => onImport(null, consent())}
            >
              {t("settings.profileTransfer.withoutKey")}
            </Button>
          )}
          <Button
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={onCancel}
          >
            {t("settings.profileTransfer.cancel")}
          </Button>
          <Button
            variant="primary"
            size="sm"
            type="submit"
            form={formId}
            disabled={busy}
          >
            {busy
              ? t("settings.profileTransfer.working")
              : t("settings.profileTransfer.import")}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={submit} className="flex flex-col gap-3">
        {appNames.length > 0 && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importApps", {
              apps: appNames.join(", "),
            })}
          </p>
        )}
        {postProcessTarget && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importPostProcess", {
              target: postProcessTarget,
            })}
          </p>
        )}
        {scriptPath && (
          <div className="flex flex-col gap-1">
            <label className="flex items-start gap-2 text-sm cursor-pointer">
              <input
                type="checkbox"
                checked={allowScript}
                disabled={busy}
                onChange={(event) => setAllowScript(event.target.checked)}
                className="mt-0.5 accent-logo-primary"
              />
              <span className="break-all">
                {t("settings.profileTransfer.importAllowScript", {
                  path: scriptPath,
                })}
              </span>
            </label>
            <p className="ps-6 text-xs text-ink-2">
              {t("settings.profileTransfer.importAllowScriptHint")}
            </p>
          </div>
        )}
        {address && (
          <div className="flex flex-col gap-1">
            <label className="flex items-start gap-2 text-sm cursor-pointer">
              <input
                type="checkbox"
                checked={allowAddress}
                disabled={busy}
                onChange={(event) => setAllowAddress(event.target.checked)}
                className="mt-0.5 accent-logo-primary"
              />
              <span className="break-all">
                {t("settings.profileTransfer.importAllowAddress", {
                  url: address,
                })}
              </span>
            </label>
            <p className="ps-6 text-xs text-ink-2">
              {t("settings.profileTransfer.importAllowAddressHint")}
            </p>
          </div>
        )}
        {hasKey && (
          <>
            <p className="text-sm">
              {t("settings.profileTransfer.importDescription", {
                name,
                provider: keyProviderName,
              })}
            </p>
            <label className="flex flex-col gap-1 text-sm">
              <span>{t("settings.profileTransfer.password")}</span>
              <Input
                data-not-a-draft
                type="password"
                autoComplete="new-password"
                value={password}
                disabled={busy}
                onChange={(event) => setPassword(event.target.value)}
              />
            </label>
          </>
        )}
        {shownError && (
          <p role="alert" className="text-sm text-error">
            {shownError}
          </p>
        )}
      </form>
    </Dialog>
  );
};
