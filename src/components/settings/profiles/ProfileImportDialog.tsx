import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  FileKey,
  ImportConsent,
  ImportPreview,
  StepConsent,
} from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { modelOf, placedName, staysHere } from "@/lib/modelChoice";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { PRESSED_KEY } from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";

interface ProfileImportDialogProps {
  open: boolean;
  /** What the file brings along (`inspect_profile_import`). */
  preview: ImportPreview | null;
  /** The shown names of the applications the profile would be used for. */
  appNames: string[];
  /** Which of the file's applications stay with other profiles here; empty
   * for none. */
  droppedApps: string;
  /** The shown provider and model its dictations would be post-processed
   * by; `null` while it never post-processes. */
  postProcessTarget: string | null;
  /** The shown name of the provider the file's key belongs to. */
  keyProviderName: string;
  /** The shown provider and model a step of its workflow sends text to. */
  targetOf: (providerId: string, model: string) => string;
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
 * profile runs to insert text, another address for the custom provider, what
 * the steps of its workflow do beyond that, and the password of the file's
 * API key. It names the workflow the file brings and its keys.
 */
export const ProfileImportDialog: React.FC<ProfileImportDialogProps> = ({
  open,
  preview,
  appNames,
  droppedApps,
  postProcessTarget,
  keyProviderName,
  targetOf,
  error,
  busy = false,
  onImport,
  onCancel,
}) => {
  const { t } = useTranslation();
  const [password, setPassword] = useState("");
  const [allowScript, setAllowScript] = useState(false);
  const [allowAddress, setAllowAddress] = useState(false);
  const [allowedSteps, setAllowedSteps] = useState<StepConsent[]>([]);
  const osType = useOsType();
  const [problem, setProblem] = useState<string | null>(null);
  const formId = useId();

  // A new dialog starts empty: nothing typed or ticked stays around.
  useEffect(() => {
    if (!open) {
      setPassword("");
      setAllowScript(false);
      setAllowAddress(false);
      setAllowedSteps([]);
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
    steps: allowedSteps,
  });

  const formatKeys = (keys: string) => formatKeyCombination(keys, osType, t);
  const shortcutName = (binding: string) =>
    t(`settings.general.shortcut.bindings.${binding}.name`, {
      defaultValue: binding,
    });
  const keys = preview?.keys ?? [];
  const usedHere = keys.filter(
    (key) => key.taken_by !== null || key.used_by.length > 0,
  );
  const usersOf = (key: FileKey) =>
    [
      ...(key.taken_by ? [shortcutName(key.taken_by)] : []),
      ...key.used_by,
    ].join(", ");
  const notHere = keys.filter((key) => !key.works_here);
  const notTaken = preview?.workflow_not_taken ?? null;

  const workflowSentence = () => {
    if (preview?.own_workflow) {
      return t("settings.profileTransfer.importOwnWorkflow");
    }
    if (!notTaken) return null;
    const why =
      notTaken.kind === "key_taken"
        ? t("settings.profileTransfer.importWorkflowKeyTaken", {
            keys: formatKeys(notTaken.keys),
            app: shortcutName(notTaken.binding),
          })
        : notTaken.kind === "unreadable"
          ? t("settings.profileTransfer.importWorkflowUnreadable")
          : t("settings.profileTransfer.importWorkflowDoesNotRun");
    const instead = t("settings.profileTransfer.importWorkflowFromShortcuts");
    return `${why} ${instead}`;
  };
  const aboutWorkflow = workflowSentence();

  /** What a step asks for, a line break and a tab in its text as signs. */
  const stepLabel = (step: StepConsent): string => {
    const own = (name: string, value: string) =>
      t("settings.workflow.steps.ownValue", { name, value });
    switch (step.kind) {
      case "program":
        return t("settings.profileTransfer.importAllowScript", {
          path: step.path,
        });
      case "speech_model":
        return t("settings.workflow.previous.parts.speech_model", {
          name: placedName(
            t,
            modelOf(step.model),
            staysHere(step.model) ? "here" : null,
          ),
        });
      case "sends_to":
        return t("settings.profileTransfer.importPostProcess", {
          target: targetOf(step.provider_id, step.model),
        });
      case "earlier_dictations":
        return t("settings.workflow.steps.withEarlier");
      case "type_text":
        return own(
          t("settings.workflow.box.actions.type_text"),
          step.text.replace(/\n/g, "⏎").replace(/\t/g, "⇥"),
        );
      case "send_key":
        if (step.key === PRESSED_KEY)
          return t("settings.workflow.box.actions.pressed_key");
        return own(
          t("settings.workflow.box.actions.send_key"),
          formatKeys(step.key),
        );
      case "remove_text":
        return t("settings.workflow.steps.textAfter.removed");
      case "remove_context":
        return t("settings.workflow.steps.contextAfter.removed");
    }
  };
  const steps = preview?.needs_consent.steps ?? [];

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
        {droppedApps && <p className="text-sm break-words">{droppedApps}</p>}
        {postProcessTarget && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importPostProcess", {
              target: postProcessTarget,
            })}
          </p>
        )}
        {preview?.speech_model && (
          <p className="text-sm break-words">
            {t("settings.workflow.steps.ownValue", {
              name: t("settings.workflow.box.actions.recognize"),
              value: preview.speech_model,
            })}
          </p>
        )}
        {(preview?.prompts ?? []).length > 0 && (
          <p className="text-sm break-words">
            {t("settings.workflow.steps.ownValue", {
              name: t("settings.postProcessing.prompts.library.title"),
              value: preview?.prompts.join(", "),
            })}
          </p>
        )}
        {aboutWorkflow && (
          <p className="text-sm break-words">{aboutWorkflow}</p>
        )}
        {keys.length > 0 && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importKeys", {
              keys: keys.map((key) => formatKeys(key.keys)).join(", "),
            })}
          </p>
        )}
        {usedHere.length > 0 && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importKeysTaken", {
              keys: usedHere
                .map((key) => `${formatKeys(key.keys)} (${usersOf(key)})`)
                .join(", "),
            })}
          </p>
        )}
        {notHere.length > 0 && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importKeysNotHere", {
              keys: notHere.map((key) => formatKeys(key.keys)).join(", "),
            })}
          </p>
        )}
        {steps.length > 0 && (
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 text-sm">
              {t("settings.profileTransfer.importSteps")}
            </legend>
            {steps.map((step) => (
              <label
                key={JSON.stringify(step)}
                className="flex items-start gap-2 text-sm cursor-pointer"
              >
                <input
                  type="checkbox"
                  checked={allowedSteps.includes(step)}
                  disabled={busy}
                  onChange={(event) =>
                    setAllowedSteps((allowed) =>
                      event.target.checked
                        ? [...allowed, step]
                        : allowed.filter((other) => other !== step),
                    )
                  }
                  className="mt-0.5 accent-logo-primary"
                />
                <span className="break-all">{stepLabel(step)}</span>
              </label>
            ))}
          </fieldset>
        )}
        {(preview?.hidden_steps ?? 0) > 0 && (
          <p className="text-sm break-words">
            {t("settings.profileTransfer.importHiddenSteps")}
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
