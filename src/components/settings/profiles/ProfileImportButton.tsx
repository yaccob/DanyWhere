import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { Upload } from "lucide-react";
import {
  commands,
  type ApplicationInfo,
  type ImportConsent,
  type ImportPreview,
  type ImportResult,
  type LeftOutKey,
  type TransferError,
} from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { useSettings } from "@/hooks/useSettings";
import { providerName as shownProviderName } from "@/lib/displayNames";
import { Button } from "../../ui/Button";
import { ProfileImportDialog } from "./ProfileImportDialog";
import { transferErrorKey } from "@/lib/profileTransfer";
import { appLabel, droppedByOwner } from "@/lib/utils/profileApps";
import { profileDisplayName } from "@/lib/utils/profiles";
import { notify } from "@/stores/noticeStore";
import { promptOrderImported } from "@/stores/promptOrderCoupling";
import { useTransientStatus } from "./useTransientStatus";

interface PendingImport {
  path: string;
  preview: ImportPreview;
  /** The installed applications, for the names of the file's. */
  applications: ApplicationInfo[];
}

/**
 * Imports a profile from a YAML file as a new profile, without switching to
 * it. A dialog first shows what the file brings along and asks for what an
 * import takes only with the user's consent. A file with an API key asks for
 * its password; the profile can always be imported without the key.
 */
export const ProfileImportButton: React.FC = () => {
  const { t } = useTranslation();
  const osType = useOsType();
  const { settings } = useSettings();
  const [pending, setPending] = useState<PendingImport | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useTransientStatus();

  const providerName = (id: string | null | undefined) => {
    const known = settings?.post_process_providers?.find((p) => p.id === id);
    return known ? shownProviderName(known, t) : (id ?? "");
  };

  const fail = (error: TransferError | unknown) => {
    const code =
      typeof error === "object" && error !== null && "code" in error
        ? (error as TransferError).code
        : "internal";
    notify({
      cause: "person",
      title: t("settings.profileTransfer.importFailed"),
      detail: t(transferErrorKey(code)),
    });
  };

  // DanyWhere: the file's applications another profile here already has
  // stay with that profile (`app_profiles`); say which, per profile.
  const droppedSentence = (
    dropped: string[],
    applications: ApplicationInfo[],
  ) =>
    droppedByOwner(dropped, settings?.profiles ?? [])
      .map(({ profile, apps }) =>
        t("settings.profileTransfer.droppedApps", {
          name: profileDisplayName(profile, t("tray.defaultSettings")),
          apps: apps.map((app) => appLabel(app, applications)).join(", "),
        }),
      )
      .join(" ");
  const reportDroppedApps = async (dropped: string[]) => {
    if (dropped.length === 0) return;
    const applications = await commands.listApplications().catch(() => []);
    const detail = droppedSentence(dropped, applications);
    if (detail === "") return;
    notify({
      cause: "person",
      title: t("settings.profileTransfer.droppedAppsTitle"),
      detail,
    });
  };

  // DanyWhere: the profile's shortcuts on the keys of one of the whole
  // app's shortcuts here were left out (`app_keys`); say which.
  const reportLeftOutKeys = (leftOut: LeftOutKey[]) => {
    if (leftOut.length === 0) return;
    notify({
      cause: "person",
      title: t("settings.profileTransfer.leftOutKeysTitle"),
      detail: leftOut
        .map((key) => {
          const keys = formatKeyCombination(key.shortcut, osType, t);
          // Every entry says its keys: the profile no longer has them. A
          // start shortcut and one without a name are named by them.
          const name =
            key.list === "start"
              ? t("settings.startKeys.refName", { shortcut: keys })
              : key.list === "cancel"
                ? `${t("settings.general.shortcut.bindings.cancel.name")} (${keys})`
                : t(`settings.${key.list}Keys.refName`, {
                    name: key.name.trim()
                      ? `${key.name.trim()} (${keys})`
                      : keys,
                  });
          return t("settings.profileTransfer.leftOutKey", {
            name,
            app: t(
              `settings.general.shortcut.bindings.${key.app_binding}.name`,
              {
                defaultValue: key.app_binding,
              },
            ),
          });
        })
        .join(" "),
    });
  };

  const finish = (result: ImportResult) => {
    setPending(null);
    setPasswordError(null);
    if (!result.profile) return;
    void reportDroppedApps(result.dropped_apps);
    reportLeftOutKeys(result.left_out_keys);
    const name = result.profile.name;
    setStatus(
      result.key === "added" || result.key === "replaced"
        ? t("settings.profileTransfer.importDoneWithKey", {
            name,
            provider: providerName(
              result.profile.values.post_process_provider_id,
            ),
          })
        : t("settings.profileTransfer.importDone", { name }),
    );
  };

  const run = async (
    path: string,
    password: string | null,
    consent: ImportConsent,
  ) => {
    setBusy(true);
    try {
      const result = await commands.importProfile(
        path,
        password,
        "ask",
        consent,
      );
      if (result.status === "error") {
        if (result.error.code === "wrong_password") {
          setPasswordError(t("settings.profileTransfer.errors.wrong_password"));
        } else {
          setPending(null);
          fail(result.error);
        }
        return;
      }
      // DanyWhere: no question about replacing a stored API key any more:
      // the keys are profile values, so an import never replaces one
      // (strand A2); only the new profile gets the file's key.
      if (result.data.profile) promptOrderImported(result.data.profile.id);
      finish(result.data);
    } catch (error) {
      setPending(null);
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  const start = async () => {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [
        {
          name: t("settings.profileTransfer.fileFilter"),
          extensions: ["yaml", "yml"],
        },
      ],
    });
    if (typeof path !== "string") return;
    const preview = await commands.inspectProfileImport(path);
    if (preview.status === "error") {
      fail(preview.error);
      return;
    }
    const applications =
      preview.data.apps.length + preview.data.dropped_apps.length > 0
        ? await commands.listApplications().catch(() => [])
        : [];
    setPasswordError(null);
    setPending({ path, preview: preview.data, applications });
  };

  // The provider and model the profile's dictations would go to.
  const postProcess = pending?.preview.post_process ?? null;
  const targetOf = (providerId: string, model: string) =>
    [providerName(providerId), model].filter((part) => part !== "").join(", ");
  const postProcessTarget = postProcess
    ? targetOf(postProcess.provider_id, postProcess.model)
    : null;

  return (
    <span className="inline-flex items-center gap-2">
      <Button variant="secondary" size="sm" disabled={busy} onClick={start}>
        <span className="inline-flex items-center gap-1">
          <Upload className="h-3.5 w-3.5" aria-hidden="true" />
          {t("settings.profileTransfer.importButton")}
        </span>
      </Button>
      <ProfileImportDialog
        open={pending !== null}
        preview={pending?.preview ?? null}
        appNames={(pending?.preview.apps ?? []).map((app) =>
          appLabel(app, pending?.applications ?? []),
        )}
        droppedApps={droppedSentence(
          pending?.preview.dropped_apps ?? [],
          pending?.applications ?? [],
        )}
        postProcessTarget={postProcessTarget}
        keyProviderName={providerName(pending?.preview.provider_id)}
        targetOf={targetOf}
        error={passwordError}
        busy={busy}
        onImport={(password, consent) =>
          pending && run(pending.path, password, consent)
        }
        onCancel={() => {
          setPending(null);
          setPasswordError(null);
        }}
      />
      {status && (
        <span role="status" className="text-xs text-ink-3">
          {status}
        </span>
      )}
    </span>
  );
};
