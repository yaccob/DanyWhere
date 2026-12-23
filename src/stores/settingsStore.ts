import { create } from "zustand";
import { subscribeWithSelector } from "zustand/middleware";
import i18n from "i18next";
import type {
  AppSettings as Settings,
  AudioDevice,
  PostProcessApiFormat,
  PostProcessMode,
  ChineseScript,
  TranscribeAcceleratorSetting,
  StartKey,
  EndKey,
  LanguageDetectionMode,
  RecordingStorageLimit,
  DictationServiceWhenIdle,
  DictationContextSettings,
  PromptOrderEntry,
  ServerKind,
  ShowInDock,
  StartPage,
  UpdateChecks,
} from "@/bindings";
import { commands, events } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { saving } from "@/lib/fieldSaves";
import { shortcutRefusalText } from "@/lib/shortcutRefusal";
import {
  storeKeyRefLabel,
  storeLayerName,
} from "@/components/settings/end-keys/keyRefLabel";
import { withoutModelOptions } from "@/components/settings/PostProcessingSettingsApi/modelAutoFetch";

interface SettingsStore {
  settings: Settings | null;
  defaultSettings: Settings | null;
  isLoading: boolean;
  /** DanyWhere: every component that finds the settings still loading asks
   * for `initialize`; the first one's counts. */
  initialized: boolean;
  isUpdating: Record<string, boolean>;
  audioDevices: AudioDevice[];
  outputDevices: AudioDevice[];
  customSounds: { start: boolean; stop: boolean };
  postProcessModelOptions: Record<string, string[]>;
  // null until loadUpdateChecksLocked() resolves
  updateChecksLocked: boolean | null;
  /** DanyWhere: the values `updateSetting` sent and the backend hasn't
   * answered yet, per key, so a refresh in between keeps showing them. */
  pendingWrites: PendingWrites;
  /** DanyWhere: the read of the settings under way, `null` while none is.
   * There is one at a time, so an older answer never comes after a newer
   * one; a refresh asked for meanwhile reads once more after it. */
  reading: Promise<void> | null;
  readAgain: boolean;
  /** The keys whose write was answered since that read began: its answer
   * may be older than the write. */
  answeredSince: Partial<Record<keyof Settings, true>>;
  /** DanyWhere: the same for the values of the defaults and the profiles
   * (`profileWriter.ts`), by where each is stored. */
  shownValues: Record<string, ShownValue>;

  // Actions
  initialize: () => Promise<void>;
  loadDefaultSettings: () => Promise<void>;
  loadUpdateChecksLocked: () => Promise<void>;
  updateSetting: <K extends keyof Settings>(
    key: K,
    value: Settings[K],
  ) => Promise<void>;
  resetSetting: (key: keyof Settings) => Promise<void>;
  refreshSettings: () => Promise<void>;
  refreshAudioDevices: () => Promise<void>;
  refreshOutputDevices: () => Promise<void>;
  updateBinding: (id: string, binding: string) => Promise<void>;
  resetBinding: (id: string) => Promise<void>;
  getSetting: <K extends keyof Settings>(key: K) => Settings[K] | undefined;
  isUpdatingKey: (key: string) => boolean;
  playTestSound: (
    soundType: "start" | "instruction" | "stop" | "clipboard" | "done",
  ) => Promise<void>;
  checkCustomSounds: () => Promise<void>;
  /** True once the backend stored it. */
  setPostProcessProvider: (providerId: string) => Promise<boolean>;
  /** True once the backend stored it. */
  updatePostProcessSetting: (
    settingType: "base_url" | "api_key" | "model",
    providerId: string,
    value: string,
  ) => Promise<boolean>;
  updatePostProcessBaseUrl: (
    providerId: string,
    baseUrl: string,
  ) => Promise<void>;
  updatePostProcessApiFormat: (
    providerId: string,
    apiFormat: PostProcessApiFormat,
  ) => Promise<void>;
  updatePostProcessApiKey: (
    providerId: string,
    apiKey: string,
  ) => Promise<void>;
  /** True once the backend stored it. */
  updatePostProcessModel: (
    providerId: string,
    model: string,
  ) => Promise<boolean>;
  fetchPostProcessModels: (providerId: string) => Promise<string[]>;
  setPostProcessModelOptions: (providerId: string, models: string[]) => void;

  /** DanyWhere: shows a value of the defaults or a profile at once, and
   * over every read of the settings until one that began after the
   * backend's answer (`valueAnswered`). Returns the write's number. */
  showValue: (place: string, show: ShownValue["show"]) => number;
  /** The backend stored the value of this write, or refused it. */
  valueAnswered: (place: string, write: number, stored: boolean) => void;

  // Internal state setters
  setSettings: (settings: Settings | null) => void;
  setDefaultSettings: (defaultSettings: Settings | null) => void;
  setLoading: (loading: boolean) => void;
  setUpdating: (key: string, updating: boolean) => void;
  setAudioDevices: (devices: AudioDevice[]) => void;
  setOutputDevices: (devices: AudioDevice[]) => void;
  setCustomSounds: (sounds: { start: boolean; stop: boolean }) => void;
}

// Note: Default settings are now fetched from Rust via commands.getDefaultSettings()
// This ensures platform-specific defaults (like overlay_position, shortcuts, paste_method) work correctly

const DEFAULT_AUDIO_DEVICE: AudioDevice = {
  index: "default",
  name: "Default",
  is_default: true,
};

/** A value `updateSetting` sent, and which of its writes sent it. */
interface PendingWrite {
  value: unknown;
  write: number;
}

type PendingWrites = Partial<Record<keyof Settings, PendingWrite>>;

/** A value of the defaults or a profile that the window shows although the
 * settings it read may not have it yet: `show` puts it into them. */
interface ShownValue {
  show: (settings: Settings) => Settings;
  write: number;
  /** The backend stored it; a read that begins now has it. */
  answered: boolean;
}

/** Counts the writes, so a write knows whether a newer one of the same
 * value followed it. */
let writeCount = 0;

/** `settings` as the page should show them: the backend's, and on top the
 * values still on their way to it. */
const withPendingWrites = (
  settings: Settings,
  pending: PendingWrites,
): Settings => {
  const values = Object.fromEntries(
    Object.entries(pending).map(([key, write]) => [key, write?.value]),
  );
  return { ...settings, ...values } as Settings;
};

/** `read` with the window's value for each key whose write was answered
 * since the read began. */
const withAnswered = (
  read: Settings,
  {
    settings,
    answeredSince,
  }: Pick<SettingsStore, "settings" | "answeredSince">,
): Settings => {
  if (!settings) return read;
  const kept = (Object.keys(answeredSince) as (keyof Settings)[]).map((key) => [
    key,
    settings[key],
  ]);
  return { ...read, ...Object.fromEntries(kept) } as Settings;
};

/** `settings` with the values of the defaults and the profiles that they
 * may not have yet. */
const withShownValues = (
  settings: Settings,
  values: Record<string, ShownValue>,
): Settings =>
  Object.values(values).reduce((next, { show }) => show(next), settings);

/** The backend's reason when a command's answer is a refusal
 * (`{ status: "error" }`), else `null`. */
const refusalOf = (answer: unknown): string | null =>
  typeof answer === "object" &&
  answer !== null &&
  (answer as { status?: unknown }).status === "error"
    ? String((answer as { error?: unknown }).error)
    : null;

// DanyWhere: each updater returns its command's answer; `updateSetting`
// checks it, so a refusal (`{ status: "error" }`, which the commands answer
// instead of throwing) never leaves the refused value on screen.
const settingUpdaters: {
  [K in keyof Settings]?: (value: Settings[K]) => Promise<unknown>;
} = {
  always_on_microphone: (value) =>
    commands.updateMicrophoneMode(value as boolean),
  audio_feedback: (value) =>
    commands.changeAudioFeedbackSetting(value as boolean),
  audio_feedback_volume: (value) =>
    commands.changeAudioFeedbackVolumeSetting(value as number),
  sound_theme: (value) => commands.changeSoundThemeSetting(value as string),
  start_hidden: (value) => commands.changeStartHiddenSetting(value as boolean),
  // DanyWhere: what the window shows after DanyWhere starts.
  start_page: (value) => commands.changeStartPageSetting(value as StartPage),
  // DanyWhere: whether the Dock shows DanyWhere without a window (macOS).
  show_in_dock: (value) =>
    commands.changeShowInDockSetting(value as ShowInDock),
  autostart_enabled: (value) =>
    commands.changeAutostartSetting(value as boolean),
  spoken_languages: (value) =>
    commands.changeSpokenLanguagesSetting(value as string[]),
  update_checks: (value) =>
    commands.changeUpdateChecksSetting(value as UpdateChecks),
  news_after_update: (value) =>
    commands.changeNewsAfterUpdateSetting(value as boolean),
  whats_new_last_seen_version: (value) =>
    commands.changeWhatsNewLastSeenVersionSetting(value as string),
  // DanyWhere: the start and hold shortcuts of the values in use, each
  // list as a whole (qa 2026-11-26_1810).
  start_keys: (value) =>
    commands.changeStartKeysSetting((value as StartKey[] | undefined) ?? []),
  hold_keys: (value) =>
    commands.changeHoldKeysSetting((value as EndKey[] | undefined) ?? []),
  hold_threshold_ms: (value) =>
    commands.changeHoldThresholdMsSetting(value as number),
  selected_microphone: (value) =>
    commands.setSelectedMicrophone(
      (value as string) === "Default" || value === null
        ? "default"
        : (value as string),
    ),
  selected_channel: (value) =>
    commands.setSelectedChannel((value as number | null | undefined) ?? null),
  clamshell_microphone: (value) =>
    commands.setClamshellMicrophone(
      (value as string) === "Default" ? "default" : (value as string),
    ),
  selected_output_device: (value) =>
    commands.setSelectedOutputDevice(
      (value as string) === "Default" || value === null
        ? "default"
        : (value as string),
    ),
  recording_retention_period: (value) =>
    commands.updateRecordingRetentionPeriod(value as string),
  recording_storage_limit: (value) =>
    commands.updateRecordingStorageLimit(value as RecordingStorageLimit),
  translate_to_english: (value) =>
    commands.changeTranslateToEnglishSetting(value as boolean),
  selected_language: (value) =>
    commands.changeSelectedLanguageSetting(value as string),
  overlay_position: (value) =>
    commands.changeOverlayPositionSetting(value as string),
  debug_mode: (value) => commands.changeDebugModeSetting(value as boolean),
  custom_words: (value) => commands.updateCustomWords(value as string[]),
  // DanyWhere: the active profile's own word list.
  profile_words: (value) => commands.updateProfileWords(value as string[]),
  active_word_list_id: (value) =>
    commands.setActiveWordList((value as string | null | undefined) ?? null),
  // DanyWhere: context from earlier dictations in the same window.
  dictation_context: (value) =>
    commands.setDictationContextSettings(value as DictationContextSettings),
  paste_delay_ms: (value) =>
    commands.changePasteDelayMsSetting(value as number),
  clipboard_notice_ms: (value) =>
    commands.changeClipboardNoticeMsSetting(value as number),
  // DanyWhere: the sound once a dictation is completely done.
  done_sound: (value) => commands.changeDoneSoundSetting(value as boolean),
  // DanyWhere: Handy's fixed post-processing time limits as settings.
  post_process_timeout_secs: (value) =>
    commands.changePostProcessTimeoutSetting(value as number),
  model_list_timeout_secs: (value) =>
    commands.changeModelListTimeoutSetting(value as number),
  paste_delay_after_ms: (value) =>
    commands.changePasteDelayAfterMsSetting(value as number),
  reliable_paste: (value) =>
    commands.changeReliablePasteSetting(value as boolean),
  forward_typed_keys: (value) =>
    commands.changeForwardTypedKeysSetting(value as boolean),
  paste_method: (value) => commands.changePasteMethodSetting(value as string),
  typing_tool: (value) => commands.changeTypingToolSetting(value as string),
  external_script_path: (value) =>
    commands.changeExternalScriptPathSetting(value as string | null),
  clipboard_handling: (value) =>
    commands.changeClipboardHandlingSetting(value as string),
  auto_submit: (value) => commands.changeAutoSubmitSetting(value as boolean),
  auto_submit_key: (value) =>
    commands.changeAutoSubmitKeySetting(value as string),
  history_limit: (value) => commands.updateHistoryLimit(value as number),
  // DanyWhere: how tall History's text boxes grow, per kind of entry.
  history_box_height_newest: (value) =>
    commands.changeHistoryBoxHeightSetting("newest", value ?? null),
  history_box_height_other: (value) =>
    commands.changeHistoryBoxHeightSetting("other", value ?? null),
  // DanyWhere: when a dictation is post-processed (never, with an
  // instruction shortcut, always), in place of Handy's switch.
  post_process_mode: (value) =>
    commands.changePostProcessModeSetting(value as PostProcessMode),
  post_process_selected_prompt_id: (value) =>
    commands.setPostProcessSelectedPrompt(value as string),
  // DanyWhere: which prompts of the library the active profile runs, and
  // their order (src-tauri/src/prompt_library.rs).
  post_process_prompt_order: (value) =>
    commands.changePostProcessPromptOrderSetting(value as PromptOrderEntry[]),
  mute_while_recording: (value) =>
    commands.changeMuteWhileRecordingSetting(value as boolean),
  raise_microphone_level: (value) =>
    commands.changeRaiseMicrophoneLevelSetting(value as boolean),
  append_trailing_space: (value) =>
    commands.changeAppendTrailingSpaceSetting(value as boolean),
  dictation_key_inserts: (value) =>
    commands.changeDictationKeyInsertsSetting(value as boolean),
  input_method_guide_seen: (value) =>
    commands.setInputMethodGuideSeen(value as boolean),
  dictation_service_when_idle: (value) =>
    commands.changeDictationServiceWhenIdleSetting(
      value as DictationServiceWhenIdle,
    ),
  log_level: (value) => commands.setLogLevel(value as any),
  app_language: (value) => commands.changeAppLanguageSetting(value as string),
  theme: (value) => commands.changeThemeSetting(value as string),
  lazy_stream_close: (value) =>
    commands.changeLazyStreamCloseSetting(value as boolean),
  // A refusal (e.g. mid-recording) rolls the toggle back, and the notice
  // of `updateSetting` tells the user why.
  airpods_mode: (value) => commands.changeAirpodsModeSetting(value as boolean),
  overlay_style: (value) => commands.changeOverlayStyleSetting(value as string),
  vad_enabled: (value) => commands.changeVadEnabledSetting(value as boolean),
  long_form_chunking: (value) =>
    commands.changeLongFormChunkingSetting(value as boolean),
  // As with AirPods mode: a refused switch rolls the dropdown back.
  filler_word_removal_enabled: (value) =>
    commands.changeFillerWordRemovalEnabledSetting(value as boolean),
  // DanyWhere: the LLM check of the word lists for models without
  // vocabulary (src-tauri/src/word_list_check.rs).
  word_list_llm_check: (value) =>
    commands.changeWordListLlmCheckSetting(value as boolean),
  chinese_script: (value) =>
    commands.changeChineseScriptSetting(value as ChineseScript),
  show_tray_icon: (value) =>
    commands.changeShowTrayIconSetting(value as boolean),
  transcribe_accelerator: (value) =>
    commands.changeTranscribeAcceleratorSetting(
      value as TranscribeAcceleratorSetting,
    ),
  // DanyWhere: whether the app uses the DanyWhere server set below (the
  // switch "Use Server" of the page Server); off keeps both stored.
  server_enabled: (value) =>
    commands.changeServerEnabledSetting(value as boolean),
  // DanyWhere: the DanyWhere server that transcribes instead of this
  // computer, and the app's access key for it; empty: no server (the page
  // Server of the application settings).
  server_address: (value) =>
    commands.changeServerAddressSetting((value as string | undefined) ?? ""),
  server_access_key: (value) =>
    commands.changeServerAccessKeySetting((value as string | undefined) ?? ""),
  // DanyWhere: which kind of server, and a Sharplight server's own address
  // (`danywhere_core::sharplight_server`, the page Server). Its key is no
  // setting: it lies in the sign-ins' file, written with
  // `commands.setSharplightAccessKey` (`ServerSignIn.tsx`).
  server_kind: (value) =>
    commands.changeServerKindSetting((value as ServerKind) ?? "danywhere"),
  sharplight_address: (value) =>
    commands.changeSharplightAddressSetting(
      (value as string | undefined) ?? "",
    ),
  // DanyWhere: who post-processes while that server is set, and what
  // follows when the server was to and didn't (the row "Post-Processing on
  // the Server").
  server_post_processing: (value) =>
    commands.changeServerPostProcessingSetting(value ?? { kind: "off" }),
  server_post_processing_fallback: (value) =>
    commands.changeServerPostProcessingFallbackSetting(value ?? "keep_text"),
  extra_recording_buffer_ms: (value) =>
    commands.changeExtraRecordingBufferSetting(value as number),
  language_detection: (value) =>
    commands.changeLanguageDetectionSetting(value as LanguageDetectionMode),
  language_detection_window_secs: (value) =>
    commands.changeLanguageDetectionWindowSetting(value as number),
};

export const useSettingsStore = create<SettingsStore>()(
  subscribeWithSelector((set, get) => ({
    settings: null,
    defaultSettings: null,
    isLoading: true,
    initialized: false,
    isUpdating: {},
    audioDevices: [],
    outputDevices: [],
    customSounds: { start: false, stop: false },
    postProcessModelOptions: {},
    updateChecksLocked: null,
    pendingWrites: {},
    reading: null,
    readAgain: false,
    answeredSince: {},
    shownValues: {},

    // Internal setters
    setSettings: (settings) => set({ settings }),
    setDefaultSettings: (defaultSettings) => set({ defaultSettings }),
    setLoading: (isLoading) => set({ isLoading }),
    setUpdating: (key, updating) =>
      set((state) => ({
        isUpdating: { ...state.isUpdating, [key]: updating },
      })),
    setAudioDevices: (audioDevices) => set({ audioDevices }),
    setOutputDevices: (outputDevices) => set({ outputDevices }),
    setCustomSounds: (customSounds) => set({ customSounds }),

    // Getters
    getSetting: (key) => get().settings?.[key],
    isUpdatingKey: (key) => get().isUpdating[key] || false,

    showValue: (place, show) => {
      writeCount += 1;
      const write = writeCount;
      set((state) => ({
        settings: state.settings ? show(state.settings) : null,
        shownValues: {
          ...state.shownValues,
          [place]: { show, write, answered: false },
        },
      }));
      return write;
    },
    valueAnswered: (place, write, stored) =>
      set((state) => {
        const value = state.shownValues[place];
        // A newer value of the same place, still on its way, stays.
        if (value?.write !== write) return {};
        const shownValues = { ...state.shownValues };
        if (stored) shownValues[place] = { ...value, answered: true };
        else delete shownValues[place];
        return { shownValues };
      }),

    // Load settings from store
    refreshSettings: () => {
      const { reading } = get();
      if (reading) {
        set({ readAgain: true });
        return reading;
      }
      const read = async () => {
        do {
          set((state) => ({
            readAgain: false,
            answeredSince: {},
            shownValues: Object.fromEntries(
              Object.entries(state.shownValues).filter(
                ([, value]) => !value.answered,
              ),
            ),
          }));
          try {
            const result = await commands.getAppSettings();
            if (result.status === "ok") {
              const settings = result.data;
              const normalizedSettings: Settings = {
                ...settings,
                always_on_microphone: settings.always_on_microphone ?? false,
                selected_microphone: settings.selected_microphone ?? "Default",
                clamshell_microphone:
                  settings.clamshell_microphone ?? "Default",
                selected_output_device:
                  settings.selected_output_device ?? "Default",
              };
              // DanyWhere: a value still on its way to the backend stays on
              // screen until the backend answers it, and so does one it
              // answered since this read began, which then reads once more
              // (`updateSetting`).
              const before = get().settings?.selected_microphone;
              set((state) => ({
                settings: withShownValues(
                  withPendingWrites(
                    withAnswered(normalizedSettings, state),
                    state.pendingWrites,
                  ),
                  state.shownValues,
                ),
                isLoading: false,
              }));
              // DanyWhere: the backend forgets a microphone that is gone
              // (`forget_microphone`), so the list is read again; never
              // before the window asked for one, for which macOS would ask
              // for the permission.
              const now = get().settings?.selected_microphone;
              if (
                get().audioDevices.length > 0 &&
                before !== undefined &&
                before !== now &&
                now === "Default"
              ) {
                void get().refreshAudioDevices();
              }
            } else {
              console.error("Failed to load settings:", result.error);
              set({ isLoading: false });
            }
          } catch (error) {
            console.error("Failed to load settings:", error);
            set({ isLoading: false });
          }
        } while (get().readAgain);
        set({ reading: null });
      };
      const started = read();
      set({ reading: started });
      return started;
    },

    // Load audio devices
    refreshAudioDevices: async () => {
      try {
        const result = await commands.getAvailableMicrophones();
        if (result.status === "ok") {
          const devicesWithDefault = [
            DEFAULT_AUDIO_DEVICE,
            ...result.data.filter(
              (d) => d.name !== "Default" && d.name !== "default",
            ),
          ];
          set({ audioDevices: devicesWithDefault });
        } else {
          set({ audioDevices: [DEFAULT_AUDIO_DEVICE] });
        }
      } catch (error) {
        console.error("Failed to load audio devices:", error);
        set({ audioDevices: [DEFAULT_AUDIO_DEVICE] });
      }
    },

    // Load output devices
    refreshOutputDevices: async () => {
      try {
        const result = await commands.getAvailableOutputDevices();
        if (result.status === "ok") {
          const devicesWithDefault = [
            DEFAULT_AUDIO_DEVICE,
            ...result.data.filter(
              (d) => d.name !== "Default" && d.name !== "default",
            ),
          ];
          set({ outputDevices: devicesWithDefault });
        } else {
          set({ outputDevices: [DEFAULT_AUDIO_DEVICE] });
        }
      } catch (error) {
        console.error("Failed to load output devices:", error);
        set({ outputDevices: [DEFAULT_AUDIO_DEVICE] });
      }
    },

    // Play a test sound
    playTestSound: async (
      soundType: "start" | "instruction" | "stop" | "clipboard" | "done",
    ) => {
      try {
        await commands.playTestSound(soundType);
      } catch (error) {
        console.error(`Failed to play test sound (${soundType}):`, error);
      }
    },

    checkCustomSounds: async () => {
      try {
        const sounds = await commands.checkCustomSounds();
        get().setCustomSounds(sounds);
      } catch (error) {
        console.error("Failed to check custom sounds:", error);
      }
    },

    // Update a specific setting. DanyWhere: the page shows the value at
    // once; when the backend refuses it (or the command throws), only this
    // key goes back and a notice says saving didn't work. Either way the
    // settings are read again, as the scoped pages do (`profileWriter.ts`).
    // Values of other writes still on their way stay on screen meanwhile.
    updateSetting: async <K extends keyof Settings>(
      key: K,
      value: Settings[K],
    ) => {
      const { setUpdating } = get();
      const updateKey = String(key);
      const originalValue = get().settings?.[key];
      writeCount += 1;
      const write = writeCount;

      setUpdating(updateKey, true);
      set((state) => ({
        settings: state.settings ? { ...state.settings, [key]: value } : null,
        pendingWrites: { ...state.pendingWrites, [key]: { value, write } },
      }));

      let refusal: string | null = null;
      try {
        const updater = settingUpdaters[key];
        if (updater) {
          refusal = refusalOf(await saving(updater(value)));
        } else if (key !== "bindings" && key !== "selected_model") {
          console.warn(`No handler for setting: ${String(key)}`);
        }
      } catch (error) {
        refusal = error instanceof Error ? error.message : String(error);
      }

      // This write is answered. A newer write of the same key, still on
      // its way, keeps its value and its spinner.
      const newest = get().pendingWrites[key]?.write === write;
      if (newest) {
        set((state) => {
          const pendingWrites = { ...state.pendingWrites };
          delete pendingWrites[key];
          const answeredSince = { ...state.answeredSince, [key]: true };
          return { pendingWrites, answeredSince };
        });
        setUpdating(updateKey, false);
      }
      // DanyWhere: the backend may have stored more than this value, or
      // this value otherwise: a server's address brings that server's own
      // choice of who post-processes, and a value of the profile in use
      // changes its layer too (`default_values`, `profiles`).
      if (refusal === null) {
        await get().refreshSettings();
        return;
      }

      console.error(`The backend refused setting ${updateKey}:`, refusal);
      if (newest) {
        set((state) => ({
          settings: state.settings
            ? { ...state.settings, [key]: originalValue }
            : null,
        }));
      }
      // The scoped pages' text for the same case (`profileWriter.ts`).
      notify({
        cause: { app: "SettingsNotChanged" },
        title: i18n.t("settings.profileView.errors.save"),
        detail: refusal,
        level: "warning",
      });
      await get().refreshSettings();
    },

    // Reset a setting to its default value
    resetSetting: async (key) => {
      const { defaultSettings } = get();
      if (defaultSettings) {
        const defaultValue = defaultSettings[key];
        if (defaultValue !== undefined) {
          await get().updateSetting(key, defaultValue as any);
        }
      }
    },

    // Update a specific binding
    updateBinding: async (id, binding) => {
      const { settings, setUpdating } = get();
      const updateKey = `binding_${id}`;
      const originalBinding = settings?.bindings?.[id]?.current_binding;

      setUpdating(updateKey, true);

      try {
        // Optimistic update
        set((state) => ({
          settings: state.settings
            ? {
                ...state.settings,
                bindings: {
                  ...state.settings.bindings,
                  [id]: {
                    ...state.settings.bindings?.[id]!,
                    current_binding: binding,
                  },
                },
              }
            : null,
        }));

        const result = await commands.changeBinding(id, binding);

        // Check if the command executed successfully
        if (result.status === "error") {
          throw new Error(result.error);
        }

        // Check if the binding change was successful
        if (!result.data.success) {
          throw new Error(result.data.error || "Failed to update binding");
        }
      } catch (error) {
        console.error(`Failed to update binding ${id}:`, error);

        // Rollback on error, also to no combination ("").
        if (originalBinding !== undefined && get().settings) {
          set((state) => ({
            settings: state.settings
              ? {
                  ...state.settings,
                  bindings: {
                    ...state.settings.bindings,
                    [id]: {
                      ...state.settings.bindings?.[id]!,
                      current_binding: originalBinding,
                    },
                  },
                }
              : null,
          }));
        }

        // Re-throw to let the caller know it failed
        throw error;
      } finally {
        setUpdating(updateKey, false);
      }
    },

    // Reset a specific binding
    resetBinding: async (id) => {
      const { setUpdating, refreshSettings } = get();
      const updateKey = `binding_${id}`;

      setUpdating(updateKey, true);

      try {
        const result = await commands.resetBinding(id);
        const refused =
          result.status === "error"
            ? result.error
            : result.data.success
              ? null
              : (result.data.error ?? "");
        if (refused !== null) {
          // DanyWhere: why the factory's keys can't be had, as a refused
          // key says it (`describeShortcutRefusal`).
          console.error(`Reset of binding ${id} refused: ${refused}`);
          const t = (key: string, options?: Record<string, unknown>) =>
            i18n.t(key, options);
          notify({
            cause: "person",
            title:
              shortcutRefusalText(
                refused,
                t,
                storeKeyRefLabel(t),
                "",
                storeLayerName(t),
              ) ??
              i18n.t("settings.general.shortcut.errors.set", {
                error: refused,
              }),
          });
        }
        await refreshSettings();
      } catch (error) {
        console.error(`Failed to reset binding ${id}:`, error);
      } finally {
        setUpdating(updateKey, false);
      }
    },

    setPostProcessProvider: async (providerId) => {
      const { settings, setUpdating, refreshSettings } = get();
      const updateKey = "post_process_provider_id";
      const previousId = settings?.post_process_provider_id ?? null;

      setUpdating(updateKey, true);

      if (settings) {
        set((state) => ({
          settings: state.settings
            ? { ...state.settings, post_process_provider_id: providerId }
            : null,
        }));
      }

      // Clear cached model options for the new provider so the dropdown
      // doesn't show stale models from a previous fetch or base_url.
      // DanyWhere: as "not loaded", so the page loads the list by itself.
      set((state) => ({
        postProcessModelOptions: withoutModelOptions(
          state.postProcessModelOptions,
          providerId,
        ),
      }));

      try {
        const result = await commands.setPostProcessProvider(providerId);
        await refreshSettings();
        return result.status !== "error";
      } catch (error) {
        console.error("Failed to set post-process provider:", error);
        if (previousId !== null) {
          set((state) => ({
            settings: state.settings
              ? { ...state.settings, post_process_provider_id: previousId }
              : null,
          }));
        }
        return false;
      } finally {
        setUpdating(updateKey, false);
      }
    },

    // Generic updater for post-processing provider settings
    updatePostProcessSetting: async (
      settingType: "base_url" | "api_key" | "model",
      providerId: string,
      value: string,
    ) => {
      const { setUpdating, refreshSettings } = get();
      const updateKey = `post_process_${settingType}:${providerId}`;

      setUpdating(updateKey, true);

      try {
        const result =
          settingType === "base_url"
            ? await saving(
                commands.changePostProcessBaseUrlSetting(providerId, value),
              )
            : settingType === "api_key"
              ? await saving(
                  commands.changePostProcessApiKeySetting(providerId, value),
                )
              : await saving(
                  commands.changePostProcessModelSetting(providerId, value),
                );
        await refreshSettings();
        return result.status !== "error";
      } catch (error) {
        console.error(
          `Failed to update post-process ${settingType.replace("_", " ")}:`,
          error,
        );
        return false;
      } finally {
        setUpdating(updateKey, false);
      }
    },

    updatePostProcessBaseUrl: async (providerId, baseUrl) => {
      const { setUpdating, refreshSettings } = get();
      const updateKey = `post_process_base_url:${providerId}`;

      setUpdating(updateKey, true);

      try {
        // Persist the new base URL first.
        const urlResult = await saving(
          commands.changePostProcessBaseUrlSetting(providerId, baseUrl),
        );
        if (urlResult.status === "error") {
          console.error("Failed to persist base URL:", urlResult.error);
          return;
        }

        // Reset the stored model since the previous value is almost certainly
        // invalid for the new endpoint (e.g. switching Custom from Groq to
        // Cerebras). Only proceed if the reset succeeds.
        const modelResult = await saving(
          commands.changePostProcessModelSetting(providerId, ""),
        );
        if (modelResult.status === "error") {
          console.error("Failed to reset model setting:", modelResult.error);
          return;
        }

        // Clear cached model options only after both backend writes succeed.
        set((state) => ({
          postProcessModelOptions: {
            ...state.postProcessModelOptions,
            [providerId]: [],
          },
        }));

        // Single refresh after both backend writes.
        await refreshSettings();
      } catch (error) {
        console.error("Failed to update post-process base URL:", error);
      } finally {
        setUpdating(updateKey, false);
      }
    },

    updatePostProcessApiFormat: async (providerId, apiFormat) => {
      const { setUpdating, refreshSettings } = get();
      const updateKey = `post_process_api_format:${providerId}`;

      // The format decides the auth headers, so models listed under the old
      // format may not reflect this one - user should click refresh after
      set((state) => ({
        postProcessModelOptions: {
          ...state.postProcessModelOptions,
          [providerId]: [],
        },
      }));
      setUpdating(updateKey, true);

      try {
        const result = await commands.changePostProcessApiFormatSetting(
          providerId,
          apiFormat,
        );
        if (result.status === "error") {
          console.error("Failed to update API format:", result.error);
          return;
        }
        await refreshSettings();
      } catch (error) {
        console.error("Failed to update post-process API format:", error);
      } finally {
        setUpdating(updateKey, false);
      }
    },

    updatePostProcessApiKey: async (providerId, apiKey) => {
      // Clear cached models when the API key changes. DanyWhere: as "not
      // loaded", so the page loads the list with the new key by itself.
      set((state) => ({
        postProcessModelOptions: withoutModelOptions(
          state.postProcessModelOptions,
          providerId,
        ),
      }));
      await get().updatePostProcessSetting("api_key", providerId, apiKey);
    },

    updatePostProcessModel: async (providerId, model) => {
      return get().updatePostProcessSetting("model", providerId, model);
    },

    fetchPostProcessModels: async (providerId) => {
      const updateKey = `post_process_models_fetch:${providerId}`;
      const { setUpdating, setPostProcessModelOptions } = get();

      setUpdating(updateKey, true);

      try {
        // Call Tauri backend command instead of fetch
        const result = await commands.fetchPostProcessModels(providerId);
        if (result.status === "ok") {
          setPostProcessModelOptions(providerId, result.data);
          return result.data;
        } else {
          console.error("Failed to fetch models:", result.error);
          return [];
        }
      } catch (error) {
        console.error("Failed to fetch models:", error);
        // Don't cache empty array on error - let user retry
        return [];
      } finally {
        setUpdating(updateKey, false);
      }
    },

    setPostProcessModelOptions: (providerId, models) =>
      set((state) => ({
        postProcessModelOptions: {
          ...state.postProcessModelOptions,
          [providerId]: models,
        },
      })),

    // Load default settings from Rust
    loadDefaultSettings: async () => {
      try {
        const result = await commands.getDefaultSettings();
        if (result.status === "ok") {
          set({ defaultSettings: result.data });
        } else {
          console.error("Failed to load default settings:", result.error);
        }
      } catch (error) {
        console.error("Failed to load default settings:", error);
      }
    },

    // Check whether update checks are locked by system configuration
    // (e.g. DANYWHERE_DISABLE_UPDATER, set by the Nix package)
    loadUpdateChecksLocked: async () => {
      try {
        const locked = await commands.isUpdateChecksLocked();
        set({ updateChecksLocked: locked });
      } catch (error) {
        console.error("Failed to check update checks lock state:", error);
        // Fail open: an unknown lock state means "not locked", otherwise the
        // update checker waits for it forever and checks never start.
        set({ updateChecksLocked: false });
      }
    },

    // Initialize everything
    initialize: async () => {
      if (get().initialized) return;
      set({ initialized: true });
      const {
        refreshSettings,
        checkCustomSounds,
        loadDefaultSettings,
        loadUpdateChecksLocked,
      } = get();

      // Note: Audio devices are NOT refreshed here. The frontend (App.tsx)
      // is responsible for calling refreshAudioDevices/refreshOutputDevices
      // after onboarding completes. This avoids triggering permission dialogs
      // on macOS before the user is ready.
      //
      // DanyWhere: the backend is the source of truth and tells every
      // window of each stored change, whoever made it, this window too;
      // heard from before the first read on, so none falls between.
      await events.settingsChanged.listen(() => {
        void get().refreshSettings();
      });
      await Promise.all([
        loadDefaultSettings(),
        refreshSettings(),
        checkCustomSounds(),
        loadUpdateChecksLocked(),
      ]);
    },
  })),
);
