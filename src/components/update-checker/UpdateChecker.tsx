import React, { useState, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { check } from "@tauri-apps/plugin-updater";
import { ProgressBar } from "../shared";
import { useSettings } from "../../hooks/useSettings";
import { commands, events } from "../../bindings";
import { titleWhenCut } from "@/lib/cutText";
import { useNoticeStore } from "@/stores/noticeStore";
import { useUpdateStore } from "@/stores/updateStore";
import { ASK_EVERY_MS, type CheckHistory, isCheckDue } from "./schedule";
import { WhatsNewBeforeUpdate } from "./WhatsNewBeforeUpdate";
import {
  describeUpdateFailure,
  failureReasonKey,
  type UpdateFailure,
} from "./updateFailure";

/** The update's text in the footer's row: at its end, and the first to be
 * cut where the row has no room, down to 4 rem. */
const GIVES_WAY = "ms-auto min-w-16 shrink-[9999] truncate text-end";

const UpdateChecker: React.FC = () => {
  const { t } = useTranslation();
  // Update checking state
  const [isChecking, setIsChecking] = useState(false);
  const [updateAvailable, setUpdateAvailable] = useState(false);
  const [showUpToDate, setShowUpToDate] = useState(false);
  // DanyWhere: the version found, what the rules say of it and the install
  // the view of what is new runs (`updateStore`).
  const found = useUpdateStore((s) => s.found);
  const offer = useUpdateStore((s) => s.offer);
  const install = useUpdateStore((s) => s.install);
  const setFound = useUpdateStore((s) => s.setFound);
  const refreshOffer = useUpdateStore((s) => s.refreshOffer);
  const openView = useUpdateStore((s) => s.openView);
  const follow = useUpdateStore((s) => s.follow);
  // DanyWhere: how far the backend is with loading and installing, also
  // where the view is closed (`install.ts`).
  const isInstalling =
    install.kind === "loading" ||
    install.kind === "waiting_for_dictation" ||
    install.kind === "installing";
  const downloadProgress = install.kind === "loading" ? install.percent : null;
  const installsAtQuit = install.kind === "at_quit";
  // DanyWhere: the last look's failure, shown quietly in the footer.
  const [checkFailure, setCheckFailure] = useState<UpdateFailure | null>(null);
  const notify = useNoticeStore((s) => s.notify);

  const { settings, isLoading, updateChecksLocked } = useSettings();
  // Wait for the lock state too (null = not loaded yet), otherwise the first
  // render could fire an update check before DANYWHERE_DISABLE_UPDATER=all is known.
  const settingsLoaded =
    !isLoading && settings !== null && updateChecksLocked !== null;
  // Looking switched off by system configuration (DANYWHERE_DISABLE_UPDATER=all)
  // overrides the stored preference without persisting it. A copy that can't
  // install itself (=1, a distribution's package) still looks as set.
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
  // DanyWhere: a look by hand that found a version the person skipped
  // says so in a word, until the next look.
  const [skippedFound, setSkippedFound] = useState<string | null>(null);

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
    setSkippedFound(null);

    try {
      setIsChecking(true);
      const update = await check({ timeout: LOOK_WITHIN_MS });
      historyRef.current = {
        ...historyRef.current,
        lastSuccessAt: Date.now(),
      };
      setCheckFailure(null);

      if (update) {
        setUpdateAvailable(true);
        setShowUpToDate(false);
        // DanyWhere: the rules say what it is to the person; the bar
        // announces it once, the view shows what is new.
        await setFound({ version: update.version, rawJson: update.rawJson });
        const offerNow = useUpdateStore.getState().offer;
        if (
          manual &&
          offerNow?.version === update.version &&
          offerNow.skipped
        ) {
          setSkippedFound(update.version);
        }
      } else {
        setUpdateAvailable(false);
        await setFound(null);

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
          cause: "person",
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
      void setFound(null);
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

  // DanyWhere: the backend's loading and installing, its announcements
  // and the asks for the news (`updateStore.follow`).
  useEffect(() => follow(), [follow]);

  const handleManualUpdateCheck = () => {
    if (!canLookByHand) return;
    checkRef.current(true);
  };

  // DanyWhere: the footer's word shows the version while the rules let it
  // show; a skipped one goes from the footer. The tray hears of every
  // version found, skipped or not, and decides itself.
  const shownVersion =
    found && offer?.version === found.version && offer.shows
      ? found.version
      : null;
  useEffect(() => {
    if (!settingsLoaded) return;
    reportVersion(found?.version ?? null);
  }, [settingsLoaded, found]);

  // DanyWhere: a choice stored elsewhere (the settings page took a skip
  // back, the view put it off) is asked about at once.
  const storedNotice = settings?.update_notice;
  useEffect(() => {
    void refreshOffer();
  }, [storedNotice, refreshOffer]);

  // Update status functions
  const getUpdateStatusText = () => {
    if (install.kind === "loading") {
      return install.percent !== null && install.percent < 100
        ? t("footer.downloading", {
            progress: install.percent.toString().padStart(3),
          })
        : t("footer.preparing");
    }
    if (install.kind === "waiting_for_dictation")
      return t("footer.updateWaitsForDictation");
    if (install.kind === "installing") return t("footer.restarting");
    if (installsAtQuit) return t("footer.updateInstallsAtQuit");
    if (!footerActive) {
      return t("footer.updateCheckingDisabled");
    }
    if (isChecking) return t("footer.checkingUpdates");
    if (showUpToDate) return t("footer.upToDate");
    if (updateAvailable && shownVersion)
      return t("footer.updateAvailableShort");
    if (skippedFound) {
      return t("updates.settings.skipped", { version: skippedFound });
    }
    if (checkFailure) return t("footer.updateCheckFailed");
    return t("footer.checkForUpdates");
  };

  const getUpdateStatusAction = () => {
    // The view says how far it is and installs a version loaded for the
    // Quit now.
    if (installsAtQuit) return openView;
    if (!footerActive) return undefined;
    if (shownVersion && !isInstalling) return openView;
    if (skippedFound && !isInstalling) return openView;
    if (!isChecking && !isInstalling && !shownVersion)
      return handleManualUpdateCheck;
    return undefined;
  };

  // DanyWhere: a failed look names its reason on hover, without a pop-up;
  // a skipped version how to see it again.
  const statusTitle = skippedFound
    ? t("footer.skippedHint")
    : checkFailure && !shownVersion && !isChecking && !isInstalling
      ? reasonSentence(checkFailure)
      : undefined;

  const isUpdateDisabled =
    isInstalling || (!installsAtQuit && (!footerActive || isChecking));
  const isUpdateClickable =
    !isUpdateDisabled &&
    (installsAtQuit ||
      shownVersion !== null ||
      skippedFound !== null ||
      (!isChecking && !showUpToDate));

  return (
    <>
      <WhatsNewBeforeUpdate />
      {/* Its parts stand in the footer's row themselves, so that the text
          gives way there (`Footer`). */}
      <div className="contents">
        {isUpdateClickable ? (
          <button
            onClick={getUpdateStatusAction()}
            disabled={isUpdateDisabled}
            title={statusTitle}
            data-may-cut=""
            onMouseEnter={(event) => titleWhenCut(event, statusTitle)}
            className={`${GIVES_WAY} transition-colors disabled:opacity-50 tabular-nums ${
              shownVersion
                ? "text-logo-primary hover:text-logo-primary font-medium"
                : "text-ink-2 hover:text-text"
            }`}
          >
            {getUpdateStatusText()}
          </button>
        ) : (
          <span
            title={statusTitle}
            data-may-cut=""
            onMouseEnter={(event) => titleWhenCut(event, statusTitle)}
            className={`${GIVES_WAY} text-ink-2 tabular-nums`}
          >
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

/** A look at the update file (a few kB) that hasn't ended within a minute
 * fails, so it never keeps the next look from beginning: a server that
 * holds the connection open and sends nothing ends nothing by itself. */
const LOOK_WITHIN_MS = 60_000;

export default UpdateChecker;
