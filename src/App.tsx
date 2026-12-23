import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useState,
  useRef,
  type ReactNode,
} from "react";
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
import { Sidebar } from "./components/Sidebar";
// DanyWhere: the settings in three areas, the page the navigation shows.
import { SettingsPage } from "./components/SettingsPage";
import {
  AFTER_SETUP_LOCATION,
  START_LOCATION,
  edgeToEdge,
  fillsWindow,
  locationKey,
  navContext,
  placeStillThere,
  resolveLocation,
  sameLocation,
  startLocation,
  type NavLocation,
} from "@/lib/navigation";
import { leaveField } from "@/lib/fieldSaves";
import { keepPageOfThisWindow, pageOfThisWindow } from "@/lib/shownPage";
import { WhatsNewGate } from "./components/whats-new";
import { UpdateBarSlot } from "./components/update-checker/UpdateBar";
import { useSettings } from "./hooks/useSettings";
import { useOwnSelectionNote } from "./hooks/useOwnSelectionNote";
import { useWindowKeys } from "./hooks/useWindowKeys";
import { useWindowUseNote } from "./hooks/useWindowUseNote";
import { useUnsavedInputNote } from "./hooks/useUnsavedInputNote";
import { OpenManualProvider } from "./hooks/useOpenManual";
import { useSettingsStore } from "./stores/settingsStore";
import {
  openLocation,
  useNavigationRequest,
} from "./stores/navigationRequestStore";
import { commands, type ServerOffer } from "@/bindings";
import { permissionsSatisfied } from "@/components/onboarding/permissionGate";
import { deleteRetiredModel } from "@/lib/models/retired";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { WorkflowGuard } from "./components/shared/WorkflowGuard";
import { getLanguageDirection, initializeRTL } from "@/lib/utils/rtl";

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

function App() {
  const { t, i18n } = useTranslation();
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
  // DanyWhere: where the navigation is (lib/navigation.ts); nowhere yet
  // until the app's start is known to show the window's pages, or a page was
  // asked for.
  const [asked, setLocation] = useState<NavLocation | null>(null);
  const location = asked ?? START_LOCATION;
  const { settings, updateSetting } = useSettings();
  // A page or profile that went away (a profile switch hid Post Process,
  // debug mode ended, the profile was deleted) gives way to its area's first
  // page or the overview; the state follows, so it doesn't come back later.
  const shown = settings
    ? resolveLocation(location, navContext(settings))
    : location;
  const moved = !sameLocation(shown, location);
  useEffect(() => {
    if (moved) setLocation(shown);
  }, [moved, shown]);
  const shownKey = locationKey(shown);
  // DanyWhere: the page shown is kept for this window, should its page be
  // loaded anew, and, where the person wants the start of the app to show
  // it, for the next start (`start_page`).
  const showsPages = onboardingStep === "done" && asked !== null;
  // DanyWhere: the one way to another page. A field that saves as it is left
  // is left first (`lib/fieldSaves.ts`): nothing tells it once its page is
  // gone, and a page that turns to another profile keeps its fields
  // (`hooks/useDraft.ts`). The same page again leaves the cursor where it
  // is.
  const goTo = useCallback(
    (to: NavLocation) => {
      const next = settings ? resolveLocation(to, navContext(settings)) : to;
      if (showsPages && locationKey(next) !== shownKey) leaveField();
      setLocation(to);
    },
    [settings, showsPages, shownKey],
  );
  const showHistory = useCallback(() => goTo({ kind: "history" }), [goTo]);
  // DanyWhere: files may be dropped while a dialog is open, which stays.
  const showDropped = useCallback(
    () => void openLocation({ kind: "history" }),
    [],
  );
  // DanyWhere: the Secure Input bar's "How to fix" shows its chapter on the
  // manual's page, as the "?" of a settings page does.
  const showManual = useCallback(
    (page?: string) => goTo({ kind: "manual", page }),
    [goTo],
  );
  const keepsLastPage = settings?.start_page === "last_shown";
  useEffect(() => {
    if (showsPages) keepPageOfThisWindow(shownKey);
  }, [showsPages, shownKey]);
  useEffect(() => {
    if (!showsPages || !keepsLastPage) return;
    commands
      .noteShownPage(shownKey)
      .catch((e) => console.warn("Failed to keep the page shown:", e));
  }, [showsPages, keepsLastPage, shownKey]);
  // DanyWhere: Ctrl+, Ctrl+1, Ctrl+F and Ctrl+Q (`lib/windowKeys.ts`).
  useWindowKeys(onboardingStep === "done" && onboardingPreview === null);
  // DanyWhere: a place asked for from outside the settings page, e.g. a
  // notice's "Set up" (stores/navigationRequestStore.ts).
  const requested = useNavigationRequest((s) => s.requested);
  useEffect(() => {
    if (!requested) return;
    // A place asked for again is asked for anew: the search field takes the
    // cursor once more.
    useNavigationRequest.getState().done();
    goTo({ ...requested });
  }, [requested, goTo]);
  const direction = getLanguageDirection(i18n.language);
  const refreshAudioDevices = useSettingsStore(
    (state) => state.refreshAudioDevices,
  );
  const refreshOutputDevices = useSettingsStore(
    (state) => state.refreshOutputDevices,
  );
  const hasCompletedPostOnboardingInit = useRef(false);
  const settingsScrollRef = useRef<HTMLDivElement>(null);
  // Reset the scroll position whenever the active section changes.
  useLayoutEffect(() => {
    settingsScrollRef.current?.scrollTo({ top: 0 });
  }, [shownKey]);

  useEffect(() => {
    checkOnboardingStatus();
  }, []);

  // Initialize RTL direction when language changes
  useEffect(() => {
    initializeRTL(i18n.language);
  }, [i18n.language]);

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

  // Handle keyboard shortcuts for debug mode toggle
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      // Check for Ctrl+Shift+D (Windows/Linux) or Cmd+Shift+D (macOS)
      const isDebugShortcut =
        event.shiftKey &&
        event.key.toLowerCase() === "d" &&
        (event.ctrlKey || event.metaKey);

      if (isDebugShortcut) {
        event.preventDefault();
        const currentDebugMode = settings?.debug_mode ?? false;
        updateSetting("debug_mode", !currentDebugMode);
      }
    };

    // Add event listener when component mounts
    document.addEventListener("keydown", handleKeyDown);

    // Cleanup event listener when component unmounts
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [settings?.debug_mode, updateSetting]);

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
        // DanyWhere: the page this window showed before it was loaded anew,
        // else what the start of the app shows; a page asked for meanwhile
        // (the tray's line that opens it) goes before both.
        const before = pageOfThisWindow();
        const first = before
          ? placeStillThere(before, settingsResult.data)
          : startLocation(settingsResult.data);
        setLocation((current) => current ?? first);
        // Returning user - check if they need to grant permissions first
        const retiredModelId = await getMigrationModelId(
          settingsResult.data.selected_model ?? "",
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
    const selected = settings?.selected_model;
    setMigrationModelId(
      retired.find((m) => m.id === selected)?.id ?? retired[0].id,
    );
    setOnboardingStep("migration");
  };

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
          // A page asked for on the way, or the one the setup was started
          // from (Debug), stays.
          setLocation((current) => current ?? AFTER_SETUP_LOCATION);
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
        {/* Main content area that takes remaining space */}
        <div className="flex-1 flex overflow-hidden">
          <Sidebar location={shown} onNavigate={goTo} />
          {/* Scrollable content area */}
          <div className="flex-1 flex flex-col overflow-hidden">
            {/* DanyWhere: a new version, announced once; above the page so
                that it neither scrolls away nor squeezes a page that fills
                the window. */}
            <ErrorBoundary context="Update">
              <UpdateBarSlot />
            </ErrorBoundary>
            {/* `relative`: a text for screen readers only (`sr-only`) is
                placed, and one below the fold would else lengthen the
                window, which then scrolls as a whole. */}
            <div
              ref={settingsScrollRef}
              data-scrolls-page=""
              className="relative flex-1 overflow-y-auto"
            >
              {/* Models and History fill the window: the table and the list
                  scroll, not the page. The manual fills it edge to edge:
                  its frame scrolls. */}
              <div
                className={`flex flex-col items-center ${edgeToEdge(shown) ? "" : "p-4 gap-4"} ${fillsWindow(shown) ? "h-full" : ""}`}
              >
                <OpenManualProvider value={showManual}>
                  <SecureInputWarning />
                </OpenManualProvider>
                <SettingsPage
                  location={shown}
                  onNavigate={goTo}
                  onPreviewOnboarding={setOnboardingPreview}
                  onRunOnboarding={runOnboarding}
                  onRunModelMigration={runModelMigration}
                />
              </div>
            </div>
          </div>
        </div>
        {/* Fixed footer at bottom */}
        <Footer onShowHistory={showHistory} />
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
