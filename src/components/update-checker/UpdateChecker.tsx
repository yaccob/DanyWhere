import React, { useState, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { check } from "@tauri-apps/plugin-updater";
import { openUrl } from "@tauri-apps/plugin-opener";
import { arch, platform } from "@tauri-apps/plugin-os";
import { ProgressBar } from "../shared";
import { useSettings } from "../../hooks/useSettings";
import { commands, events, type UpdateLoad } from "../../bindings";
import { useNoticeStore } from "@/stores/noticeStore";
import {
  resolvePortableInstallerUrl,
  PORTABLE_RELEASES_URL,
} from "./portableInstaller";
import { ASK_EVERY_MS, type CheckHistory, isCheckDue } from "./schedule";
import {
  describeUpdateFailure,
  failureReasonKey,
  installFailure,
  type UpdateFailure,
} from "./updateFailure";

// DanyWhere: a failed install stays in the footer under this key until the
// next try (`notify`).
const INSTALL_FAILED_KEY = "update-install-failed";

interface UpdateCheckerProps {
  className?: string;
}

const UpdateChecker: React.FC<UpdateCheckerProps> = ({ className = "" }) => {
  const { t } = useTranslation();
  // Update checking state
  const [isChecking, setIsChecking] = useState(false);
  const [updateAvailable, setUpdateAvailable] = useState(false);
  // DanyWhere: how far the backend is with loading and installing
  // (`danywhere_core::updates::install`); asked when the window opens,
  // told at each change, so a window opened again finds the loading.
  const [load, setLoad] = useState<UpdateLoad>({ state: "idle" });
  const [showUpToDate, setShowUpToDate] = useState(false);
  const [showPortableUpdateDialog, setShowPortableUpdateDialog] =
    useState(false);
  const [portableInstallerUrl, setPortableInstallerUrl] = useState<string>(
    PORTABLE_RELEASES_URL,
  );
  // DanyWhere: whether latest.json named an address that isn't ours; the log
  // hears of it only where the button would have opened it, in the portable
  // version's dialog.
  const installerNotOursRef = useRef(false);
  // DanyWhere: the last look's failure, shown quietly in the footer.
  const [checkFailure, setCheckFailure] = useState<UpdateFailure | null>(null);
  const notify = useNoticeStore((s) => s.notify);
  const clearLocal = useNoticeStore((s) => s.clearLocal);

  const { settings, isLoading, updateChecksLocked } = useSettings();
  // Wait for the lock state too (null = not loaded yet), otherwise the first
  // render could fire an update check before DANYWHERE_DISABLE_UPDATER is known.
  const settingsLoaded =
    !isLoading && settings !== null && updateChecksLocked !== null;
  // Forced-off by system configuration (DANYWHERE_DISABLE_UPDATER) overrides the
  // stored preference without persisting it, mirroring the backend's effective
  // updater state.
  const updateChecksEnabled =
    (settings?.update_checks ?? "never") !== "never" &&
    updateChecksLocked === false;
  // DanyWhere: looking by hand always works, also with the setting `never`
  // (A232); only a copy whose updates are locked never looks.
  const canLookByHand = settingsLoaded && updateChecksLocked === false;
  const checksSetting = settings?.update_checks ?? "never";
  // A look by hand while the setting is `never`: the footer says what it
  // found until the setting changes.
  const [lookedByHand, setLookedByHand] = useState(false);
  const footerActive = updateChecksEnabled || lookedByHand;

  const upToDateTimeoutRef = useRef<ReturnType<typeof setTimeout>>();
  // DanyWhere: when the last looks got an answer or failed (`schedule.ts`),
  // whether one runs, and the version the tray was last told about.
  const historyRef = useRef<CheckHistory>({
    lastSuccessAt: null,
    lastFailureAt: null,
  });
  const checkingRef = useRef(false);
  const reportedVersionRef = useRef<string | null>(null);

  // The sentence that names a failure's reason.
  const reasonSentence = (failure: UpdateFailure) =>
    t(failureReasonKey(failure.reason), { error: failure.raw });

  // DanyWhere: tells the backend which version waits, so the tray shows it
  // while the window is closed (`notices::report_update`); once per change.
  const reportVersion = (version: string | null) => {
    if (reportedVersionRef.current === version) return;
    reportedVersionRef.current = version;
    commands.reportUpdateAvailable(version).catch((error) => {
      console.error("Failed to report the update to the tray:", error);
    });
  };

  // Update checking functions. `manual`: the user asked (the footer button or
  // the tray's Check for Updates), so a failure pops up; a look of its own
  // only shows in the footer.
  const checkForUpdates = async (manual: boolean) => {
    const allowed = manual ? canLookByHand : updateChecksEnabled;
    if (!allowed || checkingRef.current) return;
    checkingRef.current = true;
    if (manual && !updateChecksEnabled) setLookedByHand(true);

    try {
      setIsChecking(true);
      const update = await check();
      historyRef.current = {
        ...historyRef.current,
        lastSuccessAt: Date.now(),
      };
      setCheckFailure(null);

      if (update) {
        setUpdateAvailable(true);
        setShowUpToDate(false);
        // Portable installs can't self-update in place — the manual dialog links
        // straight at the matching installer from this manifest instead.
        // DanyWhere: only an address of DanyWhere's own releases; the log
        // hears of another one, without it (`isOwnReleaseUrl`), once the
        // portable version's dialog opens.
        const installer = resolvePortableInstallerUrl(
          update.rawJson,
          platform(),
          arch(),
        );
        setPortableInstallerUrl(installer.url);
        installerNotOursRef.current = installer.notOurs;
        reportVersion(update.version);
      } else {
        setUpdateAvailable(false);
        reportVersion(null);

        if (manual) {
          setShowUpToDate(true);
          if (upToDateTimeoutRef.current) {
            clearTimeout(upToDateTimeoutRef.current);
          }
          upToDateTimeoutRef.current = setTimeout(() => {
            setShowUpToDate(false);
          }, 3000);
        }
      }
    } catch (error) {
      historyRef.current = {
        ...historyRef.current,
        lastFailureAt: Date.now(),
      };
      const failure = describeUpdateFailure(error);
      console.error("Failed to check for updates:", failure.raw);
      setCheckFailure(failure);
      if (manual) {
        notify({
          title: t("footer.updateCheckFailed"),
          detail: reasonSentence(failure),
        });
      }
    } finally {
      setIsChecking(false);
      checkingRef.current = false;
    }
  };

  // The timer, the window's events and the tray's event call the newest
  // render's function, which knows the current settings and language.
  const checkRef = useRef(checkForUpdates);
  checkRef.current = checkForUpdates;

  useEffect(() => {
    // Wait for settings to load before doing anything
    if (!settingsLoaded) return;

    setLookedByHand(false);
    if (!updateChecksEnabled) {
      if (upToDateTimeoutRef.current) {
        clearTimeout(upToDateTimeoutRef.current);
      }
      setIsChecking(false);
      setUpdateAvailable(false);
      setShowUpToDate(false);
      setCheckFailure(null);
      reportVersion(null);
      return;
    }

    checkRef.current(false);

    // DanyWhere: DanyWhere runs for weeks in the tray, so it looks again
    // once a look is due (`schedule.ts`): asked every few minutes, and when
    // the network comes back, e.g. after the Mac wakes.
    const lookIfDue = () => {
      if (isCheckDue(Date.now(), historyRef.current, checksSetting)) {
        checkRef.current(false);
      }
    };
    const timer = setInterval(lookIfDue, ASK_EVERY_MS);
    window.addEventListener("online", lookIfDue);

    return () => {
      if (upToDateTimeoutRef.current) {
        clearTimeout(upToDateTimeoutRef.current);
      }
      clearInterval(timer);
      window.removeEventListener("online", lookIfDue);
    };
  }, [settingsLoaded, updateChecksEnabled, checksSetting]);

  // Listen for update check events. DanyWhere: also with the setting
  // `never`, since looking by hand always works.
  useEffect(() => {
    if (!canLookByHand) return;
    const updateUnlisten = events.checkForUpdates.listen(() => {
      checkRef.current(true);
    });
    return () => {
      updateUnlisten.then((fn) => fn());
    };
  }, [canLookByHand]);

  const handleManualUpdateCheck = () => {
    if (!canLookByHand) return;
    checkRef.current(true);
  };

  useEffect(() => {
    let alive = true;
    commands
      .getUpdateLoad()
      .then((now) => {
        // An app without the installer answers nothing.
        if (alive && now) setLoad(now);
      })
      .catch((error) =>
        console.error("Failed to ask how far the update is:", error),
      );
    const unlisten = events.updateLoadChanged.listen((event) => {
      if (event.payload) setLoad(event.payload);
    });
    return () => {
      alive = false;
      unlisten.then((fn) => fn());
    };
  }, []);

  // DanyWhere: a failed load or install stays in the footer with its
  // reason until the next try; the installed version runs on.
  useEffect(() => {
    if (load.state !== "failed") return;
    const failure = installFailure(load.reason, load.detail);
    console.error("Failed to install update:", failure.raw);
    notify({
      title: t("footer.updateInstallFailed"),
      detail: reasonSentence(failure),
      key: INSTALL_FAILED_KEY,
    });
  }, [load]);

  // DanyWhere: a version that waits for the Quit after a try that didn't
  // install it (at the last Quit or this start) says why, as a failure
  // does, and the next Quit tries again.
  const failedBefore = load.state === "loaded" ? load.failed_before : null;
  useEffect(() => {
    if (!failedBefore) return;
    notify({
      title: t("footer.updateInstallFailed"),
      detail: reasonSentence(installFailure(failedBefore, "")),
      key: INSTALL_FAILED_KEY,
    });
  }, [failedBefore]);

  const isInstalling =
    load.state === "looking" ||
    load.state === "loading" ||
    load.state === "waiting_for_dictation" ||
    load.state === "installing" ||
    load.state === "restarting";
  const downloadProgress =
    load.state === "loading" && load.percent !== null ? load.percent : null;
  const installsAtQuit = load.state === "loaded" && load.when === "at_quit";

  const installUpdate = async () => {
    if (!footerActive) return;

    const portable = await commands.isPortable();
    if (portable) {
      if (installerNotOursRef.current) {
        void commands.reportUpdateAddressNotOurs();
      }
      setShowPortableUpdateDialog(true);
      return;
    }

    clearLocal(INSTALL_FAILED_KEY);
    // DanyWhere: the backend loads while dictations go on and installs
    // once none is at work; one at a time, whoever asks.
    const result = await commands.loadUpdate("after_dictation", null);
    if (result.status === "error") {
      const failure = describeUpdateFailure(result.error);
      console.error("Failed to install update:", failure.raw);
      notify({
        title: t("footer.updateInstallFailed"),
        detail: reasonSentence(failure),
        key: INSTALL_FAILED_KEY,
      });
    }
  };

  // Update status functions
  const getUpdateStatusText = () => {
    if (!footerActive) {
      return t("footer.updateCheckingDisabled");
    }
    switch (load.state) {
      case "looking":
        return t("footer.preparing");
      case "loading":
        return downloadProgress !== null
          ? t("footer.downloading", {
              progress: downloadProgress.toString().padStart(3),
            })
          : t("footer.preparing");
      case "waiting_for_dictation":
        return load.installed
          ? t("footer.restarting")
          : t("footer.updateWaitsForDictation");
      case "installing":
        return t("footer.installing");
      case "restarting":
        return t("footer.restarting");
    }
    if (installsAtQuit) return t("footer.updateInstallsAtQuit");
    if (isChecking) return t("footer.checkingUpdates");
    if (showUpToDate) return t("footer.upToDate");
    if (updateAvailable) return t("footer.updateAvailableShort");
    if (checkFailure) return t("footer.updateCheckFailed");
    return t("footer.checkForUpdates");
  };

  const getUpdateStatusAction = () => {
    if (!footerActive) return undefined;
    if ((updateAvailable || installsAtQuit) && !isInstalling)
      return installUpdate;
    if (!isChecking && !isInstalling && !updateAvailable)
      return handleManualUpdateCheck;
    return undefined;
  };

  // DanyWhere: a failed look names its reason on hover, without a pop-up.
  const statusTitle =
    checkFailure && !updateAvailable && !isChecking && !isInstalling
      ? reasonSentence(checkFailure)
      : undefined;

  const isUpdateDisabled = !footerActive || isChecking || isInstalling;
  const isUpdateClickable =
    !isUpdateDisabled &&
    (updateAvailable || installsAtQuit || (!isChecking && !showUpToDate));

  // When no installer could be resolved for this target the button falls back to
  // the releases index, so the dialog has to say "browse" rather than "download".
  const hasDirectInstaller = portableInstallerUrl !== PORTABLE_RELEASES_URL;

  return (
    <>
      {showPortableUpdateDialog && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-backdrop">
          <div className="bg-background border border-line rounded-lg p-6 max-w-md w-full mx-4 space-y-4">
            <h2 className="text-base font-semibold">
              {t("footer.portableUpdateTitle")}
            </h2>
            <p className="text-sm text-ink-2">
              {hasDirectInstaller
                ? t("footer.portableUpdateMessage")
                : t("footer.portableUpdateBrowseMessage")}
            </p>
            <div className="flex gap-2 justify-end">
              <button
                className="px-3 py-1.5 text-sm rounded border border-line hover:bg-wash transition-colors"
                onClick={() => setShowPortableUpdateDialog(false)}
              >
                {t("common.close")}
              </button>
              <button
                className="px-3 py-1.5 text-sm rounded bg-logo-primary text-on-accent hover:bg-logo-primary/80 transition-colors"
                onClick={() => {
                  openUrl(portableInstallerUrl);
                  setShowPortableUpdateDialog(false);
                }}
              >
                {hasDirectInstaller
                  ? t("footer.portableUpdateButton")
                  : t("footer.portableUpdateBrowseButton")}
              </button>
            </div>
          </div>
        </div>
      )}
      <div className={`flex items-center gap-3 ${className}`}>
        {isUpdateClickable ? (
          <button
            onClick={getUpdateStatusAction()}
            disabled={isUpdateDisabled}
            title={statusTitle}
            className={`transition-colors disabled:opacity-50 tabular-nums ${
              updateAvailable
                ? "text-logo-primary hover:text-logo-primary font-medium"
                : "text-ink-2 hover:text-text"
            }`}
          >
            {getUpdateStatusText()}
          </button>
        ) : (
          <span className="text-ink-2 tabular-nums" title={statusTitle}>
            {getUpdateStatusText()}
          </span>
        )}

        {downloadProgress !== null && downloadProgress < 100 && (
          <ProgressBar
            progress={[
              {
                id: "update",
                percentage: downloadProgress,
              },
            ]}
            size="large"
          />
        )}
      </div>
    </>
  );
};

export default UpdateChecker;
