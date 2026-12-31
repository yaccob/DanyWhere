import type { TFunction } from "i18next";
import { platform } from "@tauri-apps/plugin-os";
import type { NoticeCode } from "@/bindings";
import {
  dictationFailureExplanation,
  isPostProcessFailureDetail,
  postProcessFailureAction,
  postProcessFailureTitle,
  withPostProcessFailureReason,
} from "./postProcessFailure";
import { providerPages } from "./postProcessSetup/guides";
import {
  serverDidNotTranscribeExplanation,
  serverNeededAction,
  serverNeededExplanation,
  serverNeededTitle,
} from "./serverNeeded";
import {
  isSpeechFailure,
  speechFailureExplanation,
  speechFailureTitle,
} from "./speechFailure";
import {
  RIGHT_PACKAGE_DOWNLOAD,
  rightPackageOf,
  wrongPackageSentenceKey,
} from "./rightPackage";
import type { NoticeAction } from "./noticeActions";
import { instructionGaveNoText } from "./instructionGaveNoText";

interface NoticeDisplay {
  title: string;
  // DanyWhere: a title of its own for some details (see `noticeTitle`).
  titleFor?: (detail?: string | null) => string | null;
  // Without one, or for a detail it has nothing to say of (`null`), the
  // notice's detail shows instead.
  explanation?: (t: TFunction, detail?: string | null) => string | null;
  // The explanation already names the detail, so it isn't shown again.
  // DanyWhere: or, as a function, for the details it says so of.
  detailInExplanation?: boolean | ((detail?: string | null) => boolean);
  // DanyWhere: the next step the notice offers for its detail, as a button
  // (lib/noticeActions.ts).
  action?: (detail?: string | null) => NoticeAction | null;
}

// DanyWhere: a failed post-processing's next step (qa 2026-11-26_2250, 4.5).
const postProcessAction = (detail?: string | null) =>
  postProcessFailureAction(detail, providerPages);

// See "Error notices" in AGENTS.md for how to add a code.
const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  // DanyWhere: of a speech failure the detail is its id, said in words
  // (lib/speechFailure.ts); another detail is the raw error.
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
    titleFor: speechFailureTitle,
    explanation: (t, detail) =>
      isSpeechFailure(detail)
        ? speechFailureExplanation(t, detail, t("errors.speechFailureKept"))
        : null,
    detailInExplanation: isSpeechFailure,
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed"),
  },
  PasteBlockedElevated: {
    title: "errors.pasteBlockedElevatedTitle",
    explanation: (t) => t("errors.pasteBlockedElevated"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) =>
      t(`errors.micPermissionDenied.${platform()}`, {
        defaultValue: t("errors.micPermissionDenied.generic"),
      }),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    titleFor: speechFailureTitle,
    explanation: (t, detail) =>
      isSpeechFailure(detail) && detail !== "speech_failed"
        ? speechFailureExplanation(t, detail)
        : t("errors.modelLoadFailed"),
    detailInExplanation: isSpeechFailure,
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  // DanyWhere: the three post-processing failures name their reason, which
  // comes as the detail (src/lib/postProcessFailure.ts); another detail,
  // such as a History job's raw error, shows as before.
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    titleFor: postProcessFailureTitle,
    explanation: dictationFailureExplanation,
    detailInExplanation: isPostProcessFailureDetail,
    action: postProcessAction,
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
    titleFor: speechFailureTitle,
    explanation: (t, detail) =>
      isSpeechFailure(detail) ? speechFailureExplanation(t, detail) : null,
    detailInExplanation: isSpeechFailure,
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    titleFor: postProcessFailureTitle,
    explanation: (t, detail) =>
      withPostProcessFailureReason(
        t,
        t("errors.filePostProcessFailed"),
        detail,
      ),
    detailInExplanation: isPostProcessFailureDetail,
    action: postProcessAction,
  },
  HistoryPostProcessFailed: {
    title: "errors.historyPostProcessFailedTitle",
    titleFor: postProcessFailureTitle,
    explanation: (t, detail) =>
      withPostProcessFailureReason(
        t,
        t("errors.historyPostProcessFailed"),
        detail,
      ),
    detailInExplanation: isPostProcessFailureDetail,
    action: postProcessAction,
  },
  // DanyWhere: a dictation's History entry or its recording couldn't be
  // saved; the detail is the raw error
  // (crates/danywhere-core/src/dictation_flow/mod.rs).
  HistoryNotSaved: {
    title: "errors.historyNotSavedTitle",
    explanation: (t, detail) =>
      t("errors.historyNotSaved", { reason: detail ?? "" }),
    detailInExplanation: true,
  },
  RecordingNotSaved: {
    title: "errors.recordingNotSavedTitle",
    explanation: (t, detail) =>
      t("errors.recordingNotSaved", { reason: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the DanyWhere server set in the settings didn't answer or
  // couldn't run the recording, and this computer transcribed instead
  // (src-tauri/crates/danywhere-core/src/speech_server.rs). Its button
  // opens the page Server, where the reason and the settings are.
  // The detail is the id of the reason, as for the notice below; its
  // explanation names it in the same sentence, then that this computer
  // transcribed, and signed out its button says "Sign In".
  ServerDidNotTranscribe: {
    title: "errors.serverDidNotTranscribeTitle",
    explanation: (t, detail) => serverDidNotTranscribeExplanation(t, detail),
    detailInExplanation: true,
    action: serverNeededAction,
  },
  // DanyWhere: this computer has no files of the dictation's speech model
  // and the server set in the settings can't take the dictation, so it
  // can't be transcribed; the recording goes to History all the same
  // (src-tauri/crates/danywhere-core/src/speech_server.rs). The detail is
  // the id of the reason, which the explanation names in words
  // (lib/serverNeeded.ts). Its button opens the page Server, as the one
  // above does.
  // Signed out, the sign-in ended, not unlocked yet, the server not
  // reached: a title of its own, since the overlay shows the title alone,
  // and signed out the button says "Sign In" (lib/serverNeeded.ts).
  ServerNeededForDictation: {
    title: "errors.serverNeededForDictationTitle",
    titleFor: serverNeededTitle,
    explanation: (t, detail) => serverNeededExplanation(t, detail),
    detailInExplanation: true,
    action: serverNeededAction,
  },
  // DanyWhere: a chosen speech model DanyWhere no longer runs (the
  // user's 173 a); the detail is the models' names.
  ModelNoLongerSupported: {
    title: "errors.modelNoLongerSupportedTitle",
    explanation: (t, detail) =>
      t("errors.modelNoLongerSupported", { models: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the text went in, but the key DanyWhere was to press after
  // it (an end shortcut's "Then a key press") didn't reach the application
  // (src-tauri/crates/danywhere-core/src/own_keys.rs); the log says why.
  KeyNotSent: {
    title: "errors.keyNotSentTitle",
    explanation: (t) => t("errors.keyNotSent"),
  },
  // DanyWhere: as KeyNotSent, where no text went in before the key: one before
  // the text, during the recording, or at an end that inserts none.
  KeyNotSentWithoutText: {
    title: "errors.keyNotSentWithoutTextTitle",
    explanation: (t) => t("errors.keyNotSentWithoutText"),
  },
  // DanyWhere: that server was to post-process the dictation and didn't,
  // and the profile's provider did from this computer, as the setting
  // `server_post_processing_fallback` allows
  // (src-tauri/crates/danywhere-core/src/post_process_place.rs).
  ServerDidNotPostProcess: {
    title: "errors.serverDidNotPostProcessTitle",
    explanation: (t) => t("errors.serverDidNotPostProcess"),
  },
  // DanyWhere: the word lists' name check was asked and failed; the text went
  // in as heard. The detail is the kind of failure: provider, timeout,
  // unreadable or server (src-tauri/crates/danywhere-core/src/word_check_failure.rs).
  WordListCheckFailed: {
    title: "errors.wordListCheckFailedTitle",
    explanation: (t, detail) => {
      switch (detail) {
        case "timeout":
          return t("errors.wordListCheckFailed.timeout");
        case "unreadable":
          return t("errors.wordListCheckFailed.unreadable");
        case "server":
          return t("errors.wordListCheckFailed.server");
        default:
          return t("errors.wordListCheckFailed.provider");
      }
    },
    detailInExplanation: true,
  },
  // DanyWhere: the detail is the app that missed the dictation shortcut.
  AppMissedShortcut: {
    title: "errors.appMissedShortcutTitle",
    explanation: (t, detail) =>
      t("errors.appMissedShortcut", { app: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the detail is the app that ignores DanyWhere's input source
  // until it restarts; the dictation waits for Paste Last Transcript
  // (src-tauri/src/input_method/app_caches.rs).
  // DanyWhere: a recording that broke off before the user ended it
  // (`RecordingFault` in src-tauri/crates/danywhere-core/src/dictation_flow/ports.rs).
  RecordingInterrupted: {
    title: "errors.recordingInterruptedTitle",
    explanation: (t) => t("errors.recordingInterrupted"),
  },
  RecordingCutShort: {
    title: "errors.recordingCutShortTitle",
    explanation: (t) => t("errors.recordingCutShort"),
  },
  RestartAppForInputMethod: {
    title: "errors.restartAppForInputMethodTitle",
    explanation: (t, detail) =>
      t("errors.restartAppForInputMethod", { app: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the detail names the prompts (src-tauri/src/prompt_frame.rs).
  OutdatedPrompts: {
    title: "errors.outdatedPromptsTitle",
    // DanyWhere: and that such a prompt runs alone while it is active
    // (src-tauri/src/prompt_library.rs).
    explanation: (t, detail) =>
      `${t("errors.outdatedPrompts", { prompts: detail ?? "" })} ${t("errors.outdatedPromptsAlone")}`,
    detailInExplanation: true,
  },
  // DanyWhere: the detail is the post-processing model that refused the
  // profile's effort (src-tauri/src/post_process_effort.rs).
  PostProcessEffortRefused: {
    title: "errors.postProcessEffortRefusedTitle",
    explanation: (t, detail) =>
      t("errors.postProcessEffortRefused", { model: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the detail is a speech failure's id or the raw error; the
  // text before the instruction waits for Paste Last Transcript
  // (src-tauri/crates/danywhere-core/src/dictation_flow/mod.rs).
  InstructionTranscriptionFailed: {
    title: "errors.instructionTranscriptionFailedTitle",
    explanation: (t, detail) =>
      speechFailureExplanation(
        t,
        detail,
        t("errors.instructionTranscriptionFailed"),
      ),
    detailInExplanation: isSpeechFailure,
  },
  // DanyWhere: History's database couldn't be read and was moved aside; the
  // detail is where it is now (danywhere-storage/src/history_open.rs).
  HistorySetAside: {
    title: "errors.historySetAsideTitle",
    explanation: (t, detail) =>
      t("errors.historySetAside", { file: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: History can't be opened now; the detail is its file.
  HistoryUnavailable: {
    title: "errors.historyUnavailableTitle",
    explanation: (t, detail) =>
      t("errors.historyUnavailable", { file: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: a panic on the coordinator's thread dropped the dictation
  // (crates/danywhere-core/src/transcription_coordinator.rs).
  DictationInterrupted: {
    title: "errors.dictationInterruptedTitle",
    explanation: (t) => t("errors.dictationInterrupted"),
  },
  // DanyWhere: a start refused while an update is installed and
  // DanyWhere starts again (crates/danywhere-core/src/updates/install.rs).
  RestartingForUpdate: {
    title: "errors.restartingForUpdateTitle",
    explanation: (t) => t("errors.restartingForUpdate"),
  },
  // DanyWhere: a spoken instruction alone, nothing dictated, came to
  // nothing; the detail says whether pieces went along and, if none did,
  // the key "Add to Text" has (lib/instructionGaveNoText.ts).
  InstructionGaveNoText: {
    title: "errors.instructionGaveNoTextTitle",
    explanation: (t, detail) => instructionGaveNoText(t, detail, platform()),
    detailInExplanation: true,
  },
  // DanyWhere: the settings file was unreadable; the detail is where it
  // lies now (src-tauri/crates/danywhere-storage/src/settings_disk.rs).
  SettingsRestored: {
    title: "errors.settingsRestoredTitle",
    explanation: (t, detail) =>
      t("errors.settingsRestored", { file: detail ?? "" }),
    detailInExplanation: true,
  },
  SettingsReset: {
    title: "errors.settingsResetTitle",
    explanation: (t, detail) =>
      t("errors.settingsReset", { file: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the detail is the raw error of writing the settings file.
  SettingsNotSaved: {
    title: "errors.settingsNotSavedTitle",
    explanation: (t, detail) =>
      t("errors.settingsNotSaved", { reason: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: the detail is the version waiting to be installed; the
  // window's footer button installs it
  // (src/components/update-checker/UpdateChecker.tsx).
  UpdateAvailable: {
    title: "errors.updateAvailableTitle",
    explanation: (t, detail) =>
      t("errors.updateAvailable", {
        version: detail ?? "",
        button: t("footer.updateAvailableShort"),
      }),
    detailInExplanation: true,
  },
  // DanyWhere: the app runs in the package for another processor
  // (`package_fit`); the detail is the right package's id, whose download
  // the button opens (lib/rightPackage.ts).
  // DanyWhere: another version was put in DanyWhere's place while it ran
  // (Homebrew, apt, dnf); it starts again by itself once nothing runs.
  PackageReplaced: {
    title: "errors.packageReplacedTitle",
    explanation: (t, detail) =>
      t("errors.packageReplaced", { version: detail ?? "" }),
    detailInExplanation: true,
  },
  // DanyWhere: its restarts into the version put in its place were given
  // up too often; the person quits and opens it again.
  PackageReplacedNoRestart: {
    title: "errors.packageReplacedNoRestartTitle",
    explanation: (t, detail) =>
      t("errors.packageReplacedNoRestart", { version: detail ?? "" }),
    detailInExplanation: true,
  },
  WrongPackage: {
    title: "errors.wrongPackageTitle",
    explanation: (t, detail) => {
      const right = rightPackageOf(detail);
      return right
        ? `${t(wrongPackageSentenceKey(right))} ${t("wrongPackage.stays")}`
        : null;
    },
    detailInExplanation: (detail) => rightPackageOf(detail) !== null,
    action: (detail) => {
      const right = rightPackageOf(detail);
      return right
        ? {
            kind: "open_url",
            label: "wrongPackage.download",
            url: RIGHT_PACKAGE_DOWNLOAD[right],
          }
        : null;
    },
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];

/** The translation key of a notice's title: its code's, or one of its own
 * for the detail (DanyWhere: a post-processing that was never set up). The
 * tray keeps the code's title, which Rust has. */
export const noticeTitle = (code: NoticeCode, detail?: string | null) => {
  const display = NOTICE_DISPLAY[code];
  return display.titleFor?.(detail) ?? display.title;
};

/** The detail a notice shows under its explanation: none when the
 * explanation already names it. */
export const separateDetail = (
  code: NoticeCode,
  detail?: string | null,
): string | null => {
  const { detailInExplanation } = NOTICE_DISPLAY[code];
  const named =
    typeof detailInExplanation === "function"
      ? detailInExplanation(detail)
      : detailInExplanation === true;
  return named ? null : (detail ?? null);
};
