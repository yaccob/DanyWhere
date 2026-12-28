import { forHere, modelOf } from "@/lib/modelChoice";
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type ChineseScript,
  type PreviewUnavailable,
} from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useSpeechHere } from "@/hooks/useSpeechHere";
import { useRightPackage } from "@/hooks/useRightPackage";
import {
  clearOnboardingProgress,
  stepsOf,
  useOnboardingStore,
  type OnboardingStep,
} from "./onboardingStore";
import { usePermissions } from "./usePermissions";
import { namesDue, namesOver } from "./firstTerms";
import type { ChineseScriptChoice } from "@/lib/utils/languageSuggestions";
import { isChinese } from "@/lib/utils/languageSuggestions";
import { Welcome } from "./screens/Welcome";
import { Permissions } from "./screens/Permissions";
import { InsertDirectly } from "./screens/InsertDirectly";
import { Model } from "./screens/Model";
import { useInputMethod } from "@/hooks/useInputMethod";
import { offersInputMethod } from "@/lib/inputMethod";
import { Demo } from "./screens/Demo";
import { TryIt } from "./screens/TryIt";
import { PostProcessSetupScreen } from "./screens/PostProcessSetupScreen";
import { useOsType } from "@/hooks/useOsType";
import { DownloadStatus } from "./DownloadStatus";
import { useOnboardingModels } from "./useOnboardingModels";
import { useModelStore } from "@/stores/modelStore";
import { notify } from "@/stores/noticeStore";
import { moveScreens } from "./screenTransitions";
import { downloadPick } from "./downloadPick";
import { downloadPreviewModelAlong } from "./previewModelAlong";
import { Where } from "./screens/Where";
import { SignIn } from "./screens/SignIn";
import { ServerStatus } from "./ServerStatus";
import { SERVER_RECHECK_MS, useServerAccess } from "./useServerAccess";
import {
  chosenWayOf,
  localModelRunsHere,
  noSpeechReasonKey,
  preselectedWay,
  speechModelsRunHere,
  serverModelFor,
  UNDECIDED_AT_MOST_MS,
  type Way,
} from "./serverWay";
import { useStrongComputer } from "./useStrongComputer";
import { openLocation } from "@/stores/navigationRequestStore";
import { languageList } from "@/lib/constants/languages";
import { useModelSize } from "@/hooks/useModelSize";
import "./screenTransitions.css";

interface OnboardingFlowProps {
  /** Debug preview: inert (no prompts, downloads or setting writes). */
  preview?: boolean;
  /** The screen a preview opens on. */
  previewStep?: OnboardingStep;
  /** Called after the last screen, to show Settings. */
  onComplete: () => void;
  /** How often the screens of the server's way ask the backend again
   * about the sign-in and the link (tests make it short). */
  serverRecheckMs?: number;
  /** How long the choice where speech becomes text waits at most for the
   * answer whether this computer is strong enough (tests make it short). */
  undecidedAtMostMs?: number;
}

// The backend's chinese_script values for the script picked on Welcome.
const SCRIPT_SETTING: Record<ChineseScriptChoice, ChineseScript> = {
  "zh-Hans": "simplified",
  "zh-Hant": "traditional_tw",
  "zh-HK": "traditional_hk",
};

/** Why the live preview shows no words on this computer, whatever model is
 * downloaded: these reasons stay after a download (`previewModelAlong.ts`
 * downloads the model where none of them holds). */
const NO_LIVE_HERE: ReadonlyArray<PreviewUnavailable> = [
  "not_this_computer",
  "no_helper",
  "other_language",
];

/** The steps of the server's way that show the server's state. */
const SERVER_STEPS: ReadonlyArray<OnboardingStep> = [
  "signIn",
  "demo",
  "try",
  "done",
  // Whether the server lets him in decides what "Improve your texts" says
  // (253 a).
  "postProcessSetup",
];

/** First-run onboarding. Progress persists, so a relaunch or quit resumes. */
export const OnboardingFlow: React.FC<OnboardingFlowProps> = ({
  preview = false,
  previewStep,
  onComplete,
  serverRecheckMs = SERVER_RECHECK_MS,
  undecidedAtMostMs = UNDECIDED_AT_MOST_MS,
}) => {
  const { t, i18n } = useTranslation();
  const modelSize = useModelSize();
  const store = useOnboardingStore();
  const { settings, updateSetting } = useSettings();
  const permissions = usePermissions(preview);
  const osType = useOsType();
  const models = useOnboardingModels(store.languages);
  const currentModel = useModelStore((s) => s.currentModel);
  const selectModel = useModelStore((s) => s.selectModel);
  // DanyWhere: whether this build carries the input method (macOS); the
  // step itself follows the source's state.
  const asksInputMethod = osType === "macos" && !preview;
  const inputMethod = useInputMethod({
    enabled: asksInputMethod,
    poll: false,
  });

  // DanyWhere: the server's way (sidecar qa 2026-12-11_1340). The choice
  // reads what the server offers once that is known, and the server's
  // screens follow the sign-in and the link until he is let in.
  const onServerWay = store.way === "server";
  const access = useServerAccess(
    store.step === "where" ||
      (onServerWay && SERVER_STEPS.includes(store.step)),
    serverRecheckMs,
  );
  const kind = settings?.server_kind ?? "danywhere";
  // Let in: the link to DanyWhere's (Sharplight) server is open, so what it
  // offers is known. Before the sign-in nothing is: its models answer 401.
  const letIn = kind === "sharplight" && access.state?.status === "connected";
  const serverPick = letIn
    ? serverModelFor(
        store.languages,
        access.state?.text_models ?? [],
        access.state?.speech_models,
      )
    : null;
  const serverLacks =
    serverPick && !serverPick.model
      ? languageList(serverPick.missing, i18n.language)
      : null;
  // DanyWhere (172 a): an Intel Mac, or a processor without AVX2, runs no
  // speech models; there the server's way is the only one.
  const speechHere = useSpeechHere();
  const speechRunsHere = speechModelsRunHere(speechHere);
  const noSpeechReason = noSpeechReasonKey(speechHere);
  // DanyWhere: the package for another processor (`package_fit`), said
  // before the choice where speech becomes text; where it is why no speech
  // model runs here, this computer's card points to it.
  const rightPackage = useRightPackage();
  // DanyWhere (his words of 2026-12-18): this computer is strong enough
  // where Gemma 4 12B and Whisper fit its graphics together. Asked from
  // the start, so the answer is there by the choice; the choice waits for
  // it and for whether speech models run here, at most
  // `undecidedAtMostMs` on the choice, and then starts on the server for
  // good: a late answer changes nothing, so nothing jumps under the finger.
  const strong = useStrongComputer(
    !preview && (store.step === "welcome" || store.step === "where"),
  );
  const answered = strong !== null && speechHere !== null;
  const [tooLate, setTooLate] = useState(false);
  useEffect(() => {
    if (store.step !== "where" || answered || tooLate) return;
    const timer = setTimeout(() => setTooLate(true), undecidedAtMostMs);
    return () => clearTimeout(timer);
  }, [store.step, answered, tooLate, undecidedAtMostMs]);
  /** The way the choice starts on (230 b); none while it waits. */
  const recommendedWay = preselectedWay({
    strong: tooLate ? false : answered ? strong : null,
    serverMissing: serverPick?.model ? [] : (serverPick?.missing ?? []),
    speechHere: speechRunsHere,
  });
  /** A card clicked on the choice, until it is continued. */
  const [picked, setPicked] = useState<Way | null>(null);
  const wanted = picked ?? store.way ?? recommendedWay;
  const chosenWay: Way | null =
    wanted === null
      ? null
      : chosenWayOf({
          wanted,
          serverLacks,
          speechHere: speechRunsHere,
        });

  // DanyWhere: whether the live preview can show words on this computer,
  // for the choice's card of this computer. Asked on the choice.
  const [previewReason, setPreviewReason] = useState<
    PreviewUnavailable | null | undefined
  >(undefined);
  const languagesKey = store.languages.join();
  useEffect(() => {
    if (store.step !== "where") return;
    let current = true;
    Promise.resolve()
      .then(() => commands.getLivePreviewUnavailable("auto", store.languages))
      .then((reason) => {
        if (current) setPreviewReason(reason ?? null);
      })
      .catch(() => {
        if (current) setPreviewReason(undefined);
      });
    return () => {
      current = false;
    };
  }, [store.step, languagesKey]);

  // DanyWhere (232): once he is let in, the backend chooses the server's
  // model for his languages (`server_model_choice`), as it does by itself
  // whenever the link changes, also after the onboarding and a restart
  // (sidecar qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md,
  // findings 1 and 2). Asked here at once, so Try it has it, once per model
  // the map names for his languages; a choice that fails is said.
  const serverModelId = serverPick?.model?.id ?? null;
  const askedServerModel = useRef<string | null>(null);
  useEffect(() => {
    if (preview || !onServerWay || !serverModelId) return;
    if (askedServerModel.current === serverModelId) return;
    askedServerModel.current = serverModelId;
    void commands
      .chooseServerModel()
      .then((result) => {
        if (result.status === "error") {
          notify({
            cause: "person",
            title: t("onboarding.server.modelNotChosen"),
            detail: result.error,
          });
        } else if (result.data) {
          useModelStore.getState().setCurrentModel(result.data);
        }
      })
      .catch((error: unknown) =>
        notify({
          cause: "person",
          title: t("onboarding.server.modelNotChosen"),
          detail: String(error),
        }),
      );
  }, [preview, onServerWay, serverModelId]);

  // Once models load: start from an on-disk model if there is one, or pick
  // up a download interrupted by a quit. Reads the store since reset() runs
  // first.
  useEffect(() => {
    if (preview || !models.offered.length) return;
    // DanyWhere: the server's way downloads nothing.
    if (useOnboardingStore.getState().way === "server") return;
    const { downloadId } = useOnboardingStore.getState();
    if (downloadId) {
      const model = models.offered.find((m) => m.id === downloadId);
      // DanyWhere: the download starts before the permissions, whose page
      // offers a relaunch; it goes on where it stopped instead of failing.
      if (model && models.downloadState(model).state === "none")
        models.startDownload(model);
      return;
    }
    const onDisk = models.offered.filter(
      (m) => models.infoFor(m)?.is_downloaded,
    );
    if (!onDisk.length) return;
    const selected = models.catalogFor(modelOf(settings?.selected_model ?? ""));
    const chosen =
      onDisk.find((m) => m.id === selected?.id) ??
      onDisk.find((m) => models.picks.some((p) => p.model.id === m.id)) ??
      onDisk[0];
    store.set({ downloadId: chosen.id });
    // Decided once the model list is in.
  }, [models.offered.length]);

  // Select the picked model as soon as it's on disk, so Try it can use it.
  // DanyWhere: not on the server's way, where the server's model is chosen.
  const downloaded = models.offered.find((m) => m.id === store.downloadId);
  const downloadedInfo = downloaded && models.infoFor(downloaded);
  useEffect(() => {
    if (preview || onServerWay || !downloadedInfo?.is_downloaded) return;
    // This computer's way: for this computer, also where the server in use
    // offers the very model and the app had put its line in use.
    const here = forHere(downloadedInfo);
    if (currentModel !== here) selectModel(here);
  }, [
    preview,
    onServerWay,
    downloadedInfo?.id,
    downloadedInfo?.is_custom,
    downloadedInfo?.is_downloaded,
    currentModel,
    selectModel,
  ]);

  // DanyWhere: once the chosen model is on disk, the live preview's model
  // comes along where the preview can run here (previewModelAlong.ts), unless
  // the chosen model streams by itself or the switch is off. Asked once.
  const askedPreviewAlong = useRef(false);
  useEffect(() => {
    if (preview || askedPreviewAlong.current || !settings) return;
    if (!downloadedInfo?.is_downloaded || downloadedInfo.supports_streaming)
      return;
    if (settings.live_preview_beside_model === false) return;
    askedPreviewAlong.current = true;
    void downloadPreviewModelAlong(store.languages);
  }, [
    preview,
    settings,
    downloadedInfo?.id,
    downloadedInfo?.is_downloaded,
    downloadedInfo?.supports_streaming,
    store.languages,
  ]);

  // DanyWhere: Demo and Try it teach holding with the first hold shortcut
  // and tapping with the first start shortcut, which out of the box are the
  // same keys (qa 2026-11-26_1810); there is no behavior to set any more.

  // Before first paint so a preview never shows the saved step.
  useLayoutEffect(() => {
    store.reset(preview);
    if (preview && previewStep) store.set({ step: previewStep });
    return () => {
      if (preview) store.reset(false);
    };
    // Once per mount.
  }, []);

  // Restore the UI language a preview may have changed on Welcome.
  useEffect(() => {
    if (!preview) return;
    const before = i18n.language;
    return () => {
      if (i18n.language !== before) i18n.changeLanguage(before);
    };
  }, [preview]);

  // DanyWhere: Insert Directly needs the input method's status first, so a
  // relaunch that resumes on it doesn't flash another screen.
  if (!permissions.checked || (asksInputMethod && !inputMethod.status))
    return null;

  // DanyWhere: once the user continues without Accessibility on a Mac whose
  // build carries the input method, adding its input source comes next.
  const insertsDirectly =
    osType === "macos" &&
    (preview ||
      (permissions.accessibilitySkipped &&
        offersInputMethod(osType, inputMethod.status)));
  const steps = stepsOf(store.way).filter(
    (s) =>
      (s !== "permissions" || permissions.needed || store.welcomeBack) &&
      (s !== "insertDirectly" || insertsDirectly),
  );
  const step = steps.includes(store.step) ? store.step : steps[0];
  const progress = { index: steps.indexOf(step), count: steps.length };
  // Reaching returnTo ends the detour.
  const go = (to: OnboardingStep) =>
    store.set(
      to === store.returnTo ? { step: to, returnTo: null } : { step: to },
    );
  /** Next screen, or back to All set after a detour from its panel. */
  const onward = () => (store.returnTo ? go(store.returnTo) : next());
  const next = () => {
    const i = steps.indexOf(step);
    if (i < steps.length - 1) go(steps[i + 1]);
    else finish();
  };

  /** DanyWhere: leaving the setup of post-processing. Where nothing
   * helped a term at Try it and the provider set up here does, the names
   * exercise comes now, once (`firstTerms.ts`), and All set after it. */
  const leavePostProcessSetup = async () => {
    const { names, lessons, returnTo } = useOnboardingStore.getState();
    if (!returnTo && !namesOver(names) && lessons.hold && lessons.tap) {
      const way = await commands.getFirstTermsWay().catch(() => null);
      if (namesDue(way, true, names)) {
        store.set({ step: "try", returnTo: "done" });
        return;
      }
    }
    onward();
  };

  const back = () => {
    const i = steps.indexOf(step);
    if (i > 0) go(steps[i - 1]);
  };

  const finish = async () => {
    // Saved only now: each login item change posts a macOS notification.
    if (!preview) {
      await updateSetting("autostart_enabled", store.atLogin);
      // DanyWhere: the word list check as the way chosen last asks for the
      // setup's terms (`first_terms::settle`).
      if (store.termsOurs.length > 0)
        await commands.settleFirstTerms(store.termsOurs).catch(() => {});
      await commands.completeOnboarding();
    }
    onComplete();
    // After Settings replaces the flow, so Welcome doesn't flash.
    if (!preview) clearOnboardingProgress();
  };

  /** Continue on the choice: the server's way makes DanyWhere's server the
   * one in use (233 a: the factory's kind stays `danywhere`, the onboarding
   * sets it); this computer's way puts back a kind the onboarding set. */
  const chooseWay = async (way: Way) => {
    let kindSet = way === "server" && store.kindSet;
    if (!preview) {
      if (way === "server") {
        if (kind !== "sharplight") {
          await updateSetting("server_kind", "sharplight");
          kindSet = true;
        }
        await updateSetting("server_enabled", true);
      } else if (store.kindSet && kind === "sharplight") {
        await updateSetting("server_kind", "danywhere");
      }
    }
    setPicked(null);
    store.set({ way, kindSet, step: way === "server" ? "signIn" : "model" });
  };

  /** "Use this computer instead" (231 b): this computer's way from its
   * speech model step; the sign-in stays, for switching back later. */
  const useComputer = async (returnTo: OnboardingStep | null) => {
    if (!preview && store.kindSet && kind === "sharplight")
      await updateSetting("server_kind", "danywhere");
    store.set({ way: "local", kindSet: false, step: "model", returnTo });
  };

  // This computer's model the choice names: the recommendation.
  const localPick = models.picks.find((p) => p.role === "pick")?.model;
  const localSize = localPick && models.infoFor(localPick)?.size_mb;
  const localDownload =
    localPick && localSize
      ? { name: localPick.name, size: modelSize(localSize) }
      : null;

  const chooseModel = (id: string) => {
    startModel(id);
    onward();
  };

  const startModel = (id: string) => {
    if (!preview) downloadPick(models, id, store.downloadId);
    store.set({
      modelId: id,
      downloadId: id,
    });
  };
  const downloadNow = preview
    ? ({ state: "ready" } as const)
    : models.downloadState(downloaded);
  const modelReady = downloadNow.state === "ready";

  const saveLanguages = () => {
    if (preview) return;
    const { languages, script } = useOnboardingStore.getState();
    // The model's own Language stays as is; effective_language uses these.
    updateSetting("spoken_languages", languages);
    if (languages.some(isChinese))
      updateSetting("chinese_script", SCRIPT_SETTING[script]);
  };

  // DanyWhere: on the server's way the footer shows the server's state
  // instead of a download, and Try it waits for him to be let in.
  const serverStatus = <ServerStatus letIn={letIn} />;

  switch (step) {
    case "where":
      return (
        <Where
          progress={progress}
          chosen={chosenWay}
          recommended={recommendedWay}
          serverLacks={serverLacks}
          download={localDownload}
          liveHere={
            previewReason === undefined
              ? null
              : !(previewReason && NO_LIVE_HERE.includes(previewReason))
          }
          ownModelHere={localModelRunsHere(settings?.post_process_providers)}
          computerLacks={
            noSpeechReason
              ? t(rightPackage ? "wrongPackage.computerCard" : noSpeechReason)
              : null
          }
          wrongPackage={rightPackage}
          onChoose={setPicked}
          onBack={back}
          onContinue={() => {
            if (chosenWay !== null) void chooseWay(chosenWay);
          }}
        />
      );
    case "signIn":
      return (
        <SignIn
          progress={progress}
          access={access}
          letIn={letIn}
          lacks={serverLacks}
          preview={preview}
          onBack={back}
          onContinue={onward}
          onUseComputer={
            speechRunsHere ? () => void useComputer(null) : undefined
          }
        />
      );
    case "welcome":
      return (
        <Welcome
          progress={progress}
          onContinue={() => {
            saveLanguages();
            onward();
          }}
        />
      );
    case "permissions":
      return (
        <Permissions
          permissions={permissions}
          progress={progress}
          onBack={back}
          onContinue={next}
        />
      );
    case "insertDirectly":
      return (
        <InsertDirectly
          progress={progress}
          preview={preview}
          onBack={back}
          onLeave={next}
        />
      );
    case "model":
      return (
        <Model
          progress={progress}
          models={models}
          onBack={store.returnTo ? () => go(store.returnTo!) : back}
          onChoose={chooseModel}
        />
      );
    case "demo":
      return (
        <Demo
          progress={progress}
          os={osType}
          // DanyWhere: on the server's way Try it opens while he waits too;
          // it says so there.
          ready={onServerWay || modelReady}
          downloadFailed={!onServerWay && downloadNow.state === "failed"}
          download={
            onServerWay ? (
              serverStatus
            ) : (
              <DownloadStatus models={models} model={downloaded} />
            )
          }
          onRetry={() => downloaded && startModel(downloaded.id)}
          onBack={back}
          onContinue={() => moveScreens("in", next)}
        />
      );
    // Same element for both steps, so Try it stays mounted into All set.
    case "try":
    case "done":
      return (
        <TryIt
          key="try"
          progress={progress}
          os={osType}
          finished={step === "done"}
          // Falls back to the selected model in a preview.
          model={
            (onServerWay ? serverPick?.model : downloaded) ??
            models.catalogFor(modelOf(settings?.selected_model ?? ""))
          }
          ready={onServerWay ? letIn : modelReady}
          download={
            onServerWay ? (
              serverStatus
            ) : (
              <DownloadStatus models={models} model={downloaded} />
            )
          }
          waiting={
            onServerWay && !letIn
              ? {
                  onUseComputer: speechRunsHere
                    ? () => void useComputer("try")
                    : undefined,
                }
              : undefined
          }
          // DanyWhere: the server's way has no model step; its choice does.
          onChangeModel={() => go(onServerWay ? "where" : "model")}
          onEdit={(to) =>
            store.set({
              step: to === "model" && onServerWay ? "where" : to,
              returnTo: "done",
            })
          }
          // DanyWhere: All set's line with the names and terms opens the
          // page with the word list once the setup is finished.
          onOpenTerms={() => {
            openLocation({ kind: "defaults", page: "advanced" });
            void finish();
          }}
          onBack={() => moveScreens("out", back)}
          onArrive={() => go("done")}
          // DanyWhere: All set's Back goes to the screen before it, which
          // is setting up post-processing.
          onUnfinish={back}
          onDone={finish}
          // DanyWhere: the glove lands in the tray, then the setup of
          // post-processing comes before All set.
          // After the names exercise that came after that step, All set.
          onLanded={
            step === "try"
              ? () => go(store.returnTo ?? "postProcessSetup")
              : undefined
          }
        />
      );
    // DanyWhere: setting up post-processing, with "Later".
    case "postProcessSetup":
      return (
        <PostProcessSetupScreen
          progress={progress}
          preview={preview}
          // DanyWhere (253 a): on the server's way the server post-processes
          // once it lets him in (`server_post_process_choice`).
          server={onServerWay ? { letIn } : undefined}
          onBack={back}
          onLeave={() => void leavePostProcessSetup()}
        />
      );
  }
};
