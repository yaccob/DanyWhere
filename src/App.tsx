import { useEffect, useState, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { platform } from "@tauri-apps/plugin-os";
import { checkMicrophonePermission } from "tauri-plugin-macos-permissions-api";
import {
  choseToGoWithout,
  macosGrantsAccessibility,
} from "./lib/accessibility";
import "./App.css";
import SecureInputWarning from "./components/SecureInputWarning";
import Footer from "./components/footer";
import { OnboardingFlow } from "./components/onboarding/OnboardingFlow";
import ModelMigration from "./components/onboarding/ModelMigration";
import {
  ReplaceModel,
  ReturningInputMethodGuide,
  ReturningPermissions,
  ReturningServerOffer,
} from "./components/onboarding/StandaloneScreens";
import { inputMethodGuideDue, readInputMethodStatus } from "./lib/inputMethod";
import {
  clearOnboardingProgress,
  type OnboardingStep as OnboardingPreviewStep,
} from "./components/onboarding/onboardingStore";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { FileDropOverlay } from "./components/FileDropOverlay";
// DanyWhere: History, this window's page; the settings have a window of
// their own (`SettingsWindow.tsx`).
import { HistorySettings } from "./components/settings";
import {
  FIRST_SETTINGS_PAGE,
  HISTORY_LOCATION,
  type HistoryLocation,
} from "@/lib/navigation";
import { WhatsNewGate } from "./components/whats-new";
import { UpdateBarSlot } from "./components/update-checker/UpdateBar";
import { useSettings } from "./hooks/useSettings";
import { useDebugShortcut } from "./hooks/useDebugShortcut";
import { useLanguageDirection } from "./hooks/useLanguageDirection";
import { useOwnSelectionNote } from "./hooks/useOwnSelectionNote";
import { useWindowKeys } from "./hooks/useWindowKeys";
import { useCircleNumbers } from "./lib/circleNumbers";
import { useWindowUseNote } from "./hooks/useWindowUseNote";
import { useUnsavedInputNote } from "./hooks/useUnsavedInputNote";
import { OpenManualProvider } from "./hooks/useOpenManual";
import { useSettingsStore } from "./stores/settingsStore";
import {
  openLocation,
  placeOf,
  showManual,
  useNavigationRequest,
} from "./stores/navigationRequestStore";
import { useSetupScreens } from "./stores/setupScreensStore";
import { commands, type ServerOffer } from "@/bindings";
import { permissionsSatisfied } from "@/components/onboarding/permissionGate";
import { modelOf } from "@/lib/modelChoice";
import { deleteRetiredModel } from "@/lib/models/retired";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { WorkflowGuard } from "./components/shared/WorkflowGuard";

// flow is first-run onboarding; the rest are single screens for returning users.
type OnboardingStep =
  | "flow"
  | "permissions"
  | "migration"
  | "replaceModel"
  // DanyWhere: once, for an installation without Accessibility.
  | "inputMethodGuide"
  // DanyWhere: once, for an installation that dictates on this computer
  // (the user's 298 b, point 2).
  | "serverOffer"
  | "done";

/** Files dropped on the window show in History, unless a dialog is open. */
const showDropped = () => void openLocation(HISTORY_LOCATION);

/** The main window: History, the first setup and the screens that come
 * once. */
function App() {
  const { t } = useTranslation();
  // DanyWhere: a selection here is DanyWhere's own for "Add to Text" on
  // Linux's Wayland, which names no selection's owner.
  useOwnSelectionNote();
  useWindowUseNote();
  // DanyWhere: text typed and not saved holds a restart into a replaced
  // package up, wherever the window is.
  useUnsavedInputNote();
  const [onboardingStep, setOnboardingStep] = useState<OnboardingStep | null>(
    null,
  );
  const [onboardingPreview, setOnboardingPreview] =
    useState<OnboardingPreviewStep | null>(null);
  // Set when a returning user's selected model is a retired (ONNX) model that
  // is still on disk: they must update it before the app can transcribe.
  const [migrationModelId, setMigrationModelId] = useState<string | null>(null);
  // DanyWhere: the one-time guide to the input method is due at this start
  // (lib/inputMethod.ts); shown after the permissions, if they need a screen.
  const [inputMethodGuide, setInputMethodGuide] = useState(false);
  // DanyWhere: the one-time offer to dictate on DanyWhere's server, where
  // it is due at this start (`get_server_offer`); after the other screens.
  const [serverOffer, setServerOffer] = useState<ServerOffer | null>(null);
  // DanyWhere: the last ask for History, anew at each asking: with
  // `search` its search field takes the cursor.
  const [location, setLocation] = useState<HistoryLocation>(HISTORY_LOCATION);
  const { settings } = useSettings();
  // DanyWhere: the numbers of the workflow's circles, for the overlay and
  // the tray (`lib/circleNumbers.ts`).
  useCircleNumbers(settings);
  useDebugShortcut();
  // DanyWhere: Ctrl+, Ctrl+1, Ctrl+F and Ctrl+Q (`lib/windowKeys.ts`).
  useWindowKeys(onboardingStep === "done" && onboardingPreview === null);
  // DanyWhere: History asked for from outside its page, with the cursor in
  // its search field or without (stores/navigationRequestStore.ts).
  const requested = useNavigationRequest((s) => s.requested);
  useEffect(() => {
    if (requested?.kind !== "history") return;
    useNavigationRequest.getState().done();
    setLocation({ ...requested });
  }, [requested]);
  // DanyWhere: while the first setup or a screen that comes once shows,
  // whatever is asked for brings this window forward only (the backend is
  // told), and a page of the settings asked for in it waits until then.
  const setupShows =
    onboardingStep === null
      ? null
      : onboardingStep !== "done" || onboardingPreview !== null;
  useEffect(() => {
    if (setupShows === null) return;
    useSetupScreens.setState({ show: setupShows });
    void commands.noteSetupScreens(setupShows).then(() => {
      const { waiting } = useSetupScreens.getState();
      if (setupShows || waiting === null) return;
      useSetupScreens.setState({ waiting: null });
      void commands.showPlace(waiting);
    });
  }, [setupShows]);
  const direction = useLanguageDirection();
  const refreshAudioDevices = useSettingsStore(
    (state) => state.refreshAudioDevices,
  );
  const refreshOutputDevices = useSettingsStore(
    (state) => state.refreshOutputDevices,
  );
  const hasCompletedPostOnboardingInit = useRef(false);
  useEffect(() => {
    checkOnboardingStatus();
  }, []);

  // Initialize Enigo, shortcuts, and refresh audio devices when main app loads
  useEffect(() => {
    if (onboardingStep === "done" && !hasCompletedPostOnboardingInit.current) {
      hasCompletedPostOnboardingInit.current = true;
      Promise.all([
        commands.initializeEnigo(),
        commands.initializeShortcuts(),
      ]).catch((e) => {
        console.warn("Failed to initialize:", e);
      });
      refreshAudioDevices();
      refreshOutputDevices();
    }
  }, [onboardingStep, refreshAudioDevices, refreshOutputDevices]);

  const revealMainWindowForPermissions = async () => {
    try {
      await commands.showMainWindowCommand();
    } catch (e) {
      console.warn("Failed to show main window for permission onboarding:", e);
    }
  };

  const getMigrationModelId = async (
    selectedModel: string,
  ): Promise<string | null> => {
    const retired = await commands.getRetiredModels();
    return retired.some((m) => m.id === selectedModel) ? selectedModel : null;
  };

  // Returning users land in the app unless their model needs updating, or
  // (DanyWhere) the input method's guide or the offer to dictate on
  // DanyWhere's server is due. The window may start hidden, so bring it
  // forward for any of these screens. One of them per start, in this
  // order; the others wait for the next start.
  const finishReturningUser = async (
    retiredModelId: string | null,
    guideDue: boolean,
    offer: ServerOffer | null,
  ) => {
    if (retiredModelId) {
      await revealMainWindowForPermissions();
      setOnboardingStep("migration");
    } else if (guideDue) {
      await revealMainWindowForPermissions();
      setOnboardingStep("inputMethodGuide");
    } else if (offer) {
      await revealMainWindowForPermissions();
      setOnboardingStep("serverOffer");
    } else {
      setOnboardingStep("done");
    }
  };

  const checkOnboardingStatus = async () => {
    try {
      const settingsResult = await commands.getAppSettings();
      const hasCompletedOnboarding =
        settingsResult.status === "ok" &&
        settingsResult.data.onboarding_completed === true;
      const accessibilitySkipped = choseToGoWithout(
        settingsResult.status === "ok" ? settingsResult.data : null,
      );
      const currentPlatform = platform();

      if (hasCompletedOnboarding) {
        // Returning user - check if they need to grant permissions first
        const retiredModelId = await getMigrationModelId(
          modelOf(settingsResult.data.selected_model ?? ""),
        );
        setMigrationModelId(retiredModelId);
        const guideDue =
          currentPlatform === "macos" &&
          inputMethodGuideDue(
            currentPlatform,
            settingsResult.data,
            await readInputMethodStatus(),
          );
        setInputMethodGuide(guideDue);
        const offer = await commands.getServerOffer().catch((e: unknown) => {
          console.warn("Failed to ask for the server offer:", e);
          return null;
        });
        setServerOffer(offer);

        if (currentPlatform === "macos") {
          try {
            const [hasAccessibility, hasMicrophone] = await Promise.all([
              macosGrantsAccessibility(),
              checkMicrophonePermission(),
            ]);
            const satisfied = permissionsSatisfied(
              "macos",
              { accessibility: hasAccessibility, microphone: hasMicrophone },
              accessibilitySkipped,
            );
            if (!satisfied) {
              await revealMainWindowForPermissions();
              setOnboardingStep("permissions");
              return;
            }
          } catch (e) {
            console.warn("Failed to check macOS permissions:", e);
            // If we can't check, proceed to main app and let them fix it there
          }
        }

        if (currentPlatform === "windows") {
          try {
            const microphoneStatus =
              await commands.getWindowsMicrophonePermissionStatus();
            if (
              microphoneStatus.supported &&
              microphoneStatus.overall_access === "denied"
            ) {
              await revealMainWindowForPermissions();
              setOnboardingStep("permissions");
              return;
            }
          } catch (e) {
            console.warn("Failed to check Windows microphone permissions:", e);
            // If we can't check, proceed to main app and let them fix it there
          }
        }

        await finishReturningUser(retiredModelId, guideDue, offer);
      } else {
        // New user - start full onboarding
        setOnboardingStep("flow");
      }
    } catch (error) {
      console.error("Failed to check onboarding status:", error);
      setOnboardingStep("flow");
    }
  };

  // Debug: the real onboarding from Welcome, for testing it end to end.
  const runOnboarding = () => {
    clearOnboardingProgress();
    setOnboardingStep("flow");
  };

  // Debug: the real model migration screen. It leads with the selected model
  // if that's retired, otherwise with the first retired model on disk.
  const runModelMigration = async () => {
    const retired = await commands.getRetiredModels();
    if (retired.length === 0) {
      console.info("Model migration: no old-format models on disk");
      return;
    }
    const selected = modelOf(settings?.selected_model ?? "");
    setMigrationModelId(
      retired.find((m) => m.id === selected)?.id ?? retired[0].id,
    );
    setOnboardingStep("migration");
  };

  // DanyWhere: the screens the page Debug asks for, which is in the settings
  // window.
  const askedScreen = useSetupScreens((s) => s.asked);
  useEffect(() => {
    // Not before the window knows what it shows by itself.
    if (askedScreen === null || onboardingStep === null) return;
    useSetupScreens.setState({ asked: null });
    if (askedScreen.kind === "setup_preview")
      setOnboardingPreview(askedScreen.value as OnboardingPreviewStep);
    else if (askedScreen.kind === "run_setup") runOnboarding();
    else void runModelMigration();
  });

  const handleModelSelected = async () => {
    // Reached when the user picks a different model instead of updating.
    for (const model of await commands.getRetiredModels()) {
      await deleteRetiredModel(model.id);
    }
    setOnboardingStep("done");
  };

  // Still checking onboarding status
  if (onboardingStep === null) {
    return null;
  }

  // Select the content for the current step. NoticePanel is rendered once,
  // beside this node, so errors surface on every step, including onboarding.
  let content: ReactNode;
  if (onboardingPreview) {
    // Previews render in the same top-level slot as real onboarding, inert:
    // no prompts, downloads or setting writes.
    content = (
      <>
        <OnboardingFlow
          preview
          previewStep={onboardingPreview}
          onComplete={() => setOnboardingPreview(null)}
        />
        <button
          type="button"
          onClick={() => setOnboardingPreview(null)}
          className="fixed top-4 end-4 z-50 rounded-lg border border-line bg-background px-4 py-2 text-sm font-medium text-text shadow-lg hover:bg-logo-primary/20 cursor-pointer"
        >
          {t("settings.debug.onboardingPreview.exitButton")}
        </button>
      </>
    );
  } else if (onboardingStep === "flow") {
    content = (
      <OnboardingFlow
        onComplete={() => {
          // The settings open beside a History that holds nothing yet but
          // what was tried, at the page asked for on the way, if any.
          const { waiting, wait } = useSetupScreens.getState();
          if (waiting === null) wait(placeOf(FIRST_SETTINGS_PAGE, null));
          setOnboardingStep("done");
        }}
      />
    );
  } else if (onboardingStep === "permissions") {
    content = (
      <ReturningPermissions
        onComplete={() =>
          finishReturningUser(migrationModelId, inputMethodGuide, serverOffer)
        }
      />
    );
  } else if (onboardingStep === "inputMethodGuide") {
    content = (
      <ReturningInputMethodGuide onComplete={() => setOnboardingStep("done")} />
    );
  } else if (onboardingStep === "serverOffer" && serverOffer) {
    content = (
      <ReturningServerOffer
        offer={serverOffer}
        onComplete={() => setOnboardingStep("done")}
      />
    );
  } else if (onboardingStep === "migration" && migrationModelId) {
    content = (
      <ModelMigration
        inUseModelId={migrationModelId}
        onComplete={() => setOnboardingStep("done")}
        onChooseAnother={() => setOnboardingStep("replaceModel")}
      />
    );
  } else if (onboardingStep === "replaceModel") {
    content = (
      <ReplaceModel
        onBack={() => setOnboardingStep("migration")}
        onComplete={handleModelSelected}
      />
    );
  } else {
    content = (
      <div
        dir={direction}
        className="h-screen flex flex-col select-none cursor-default"
      >
        <ErrorBoundary context="What's New">
          <WhatsNewGate />
        </ErrorBoundary>
        {/* DanyWhere: a new version, announced once; above the page so that
            it doesn't squeeze it. */}
        <ErrorBoundary context="Update">
          <UpdateBarSlot />
        </ErrorBoundary>
        {/* `relative`: a text for screen readers only (`sr-only`) is placed,
            and one below the fold would else lengthen the window, which then
            scrolls as a whole. History fills the window: its list scrolls,
            not the page, but in one that larger text left too small, where
            what the keyboard leads to stops below the notices that stay at
            the top (`HistoryNotices.tsx`). */}
        <div
          data-scrolls-page=""
          className="relative flex-1 min-h-0 overflow-y-auto narrow:low:scroll-pt-15"
        >
          <div className="flex h-full flex-col items-center gap-4 p-4 narrow:px-2 narrow:low:h-auto">
            <OpenManualProvider value={showManual}>
              <SecureInputWarning />
              <HistorySettings asked={location} />
            </OpenManualProvider>
          </div>
        </div>
        {/* Fixed footer at bottom */}
        <Footer onShowHistory={showDropped} />
        <FileDropOverlay onDropped={showDropped} />
      </div>
    );
  }

  return (
    <>
      {content}
      <NoticePanel />
      <WorkflowGuard />
    </>
  );
}

export default App;
