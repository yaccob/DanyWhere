import React from "react";
import { useTranslation } from "react-i18next";
import { OverlayPositionSetting, OverlayStyleSetting } from "../ShowOverlay";
import { CustomWords, ProfileWords } from "../CustomWords";
import { ActiveWordList, WordLists } from "../WordLists";
import { WordListLlmCheck, WordListModelHint } from "../WordListModelHint";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { PasteMethodSetting } from "../PasteMethod";
import { TypingToolSetting } from "../TypingTool";
import { ClipboardHandlingSetting } from "../ClipboardHandling";
import { ClipboardNoticeSetting } from "../ClipboardNotice";
import { VoiceActivityDetection } from "../VoiceActivityDetection";
import { LongFormChunking } from "../LongFormChunking";
import { LivePreviewBesideModel } from "../LivePreviewBesideModel";
import { FillerWordRemoval } from "../FillerWordRemoval";
// DanyWhere: settings of a dictation that were on Debug (experimental).
import { useSettings } from "../../../hooks/useSettings";
import { LanguageDetection } from "../LanguageDetection";
import { LanguageDetectionWindow } from "../debug/LanguageDetectionWindow";
import { SoundPicker } from "../SoundPicker";
import { AlwaysOnMicrophone } from "../AlwaysOnMicrophone";
import { ClamshellMicrophoneSelector } from "../ClamshellMicrophoneSelector";
import { AirPodsMode } from "../AirPodsMode";
// DanyWhere (strand E2): each profile value with its chain and the
// profiles that deviate from it.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";

export const AdvancedSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const debugMode = getSetting("debug_mode") ?? false;

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      {/* DanyWhere: the group "App" went to the application settings
          (start, tray, model unloading); the overlay concerns a dictation
          and stays, with the output. */}
      <SettingsGroup title={t("settings.advanced.groups.output")}>
        {/* DanyWhere: the overlay's two rows, each with its own wrapper. */}
        <ScopedSetting field="overlay_style">
          <OverlayStyleSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field="overlay_position">
          <OverlayPositionSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        {/* DanyWhere: the preview's model beside any speech model. */}
        <ScopedSetting field="live_preview_beside_model">
          <LivePreviewBesideModel descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field={["paste_method", "external_script_path"]}>
          <PasteMethodSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field="typing_tool">
          <TypingToolSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field="clipboard_handling">
          <ClipboardHandlingSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field="clipboard_notice_ms">
          <ClipboardNoticeSetting descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        {/* DanyWhere: "Append" ("Auto Submit" and "Append Trailing Space"
            before it) belongs to each end shortcut now (end_keys.rs), on the
            shortcut settings. */}
      </SettingsGroup>

      <SettingsGroup title={t("settings.advanced.groups.transcription")}>
        <ScopedSetting field="vad_enabled">
          <VoiceActivityDetection descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting field="long_form_chunking">
          <LongFormChunking descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <ScopedSetting
          field={["filler_word_removal_enabled", "custom_filler_words"]}
        >
          <FillerWordRemoval descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        {/* DanyWhere: the post-processing mode and its time limit moved
            to the top and the end of the Post Process page (sidecar qa
            2026-12-02_2350, V4). */}
      </SettingsGroup>

      {/* DanyWhere: the word lists in their three tiers: for all profiles,
          the profile's own, and the profile's additional lists. */}
      <SettingsGroup
        title={t("settings.advanced.wordLists.groupTitle")}
        description={t("settings.advanced.wordLists.groupDescription")}
        note={<WordListModelHint />}
        // DanyWhere: the manual's part on word lists.
        titleAction={
          <ManualHelpButton
            page={MANUAL_PAGES.wordLists}
            chapter={t("manual.chapters.wordLists")}
          />
        }
      >
        {/* DanyWhere: only for a speech model without vocabulary. */}
        <ScopedSetting field="word_list_llm_check">
          <WordListLlmCheck descriptionMode="inline" grouped />
        </ScopedSetting>
        <ScopedSetting field="custom_words">
          <CustomWords descriptionMode="tooltip" grouped />
        </ScopedSetting>
        <ScopedSetting field="profile_words" profileOnly>
          <ProfileWords descriptionMode="tooltip" grouped />
        </ScopedSetting>
        <ScopedSetting field="active_word_list_id">
          <ActiveWordList descriptionMode="tooltip" grouped />
        </ScopedSetting>
        <ScopedSetting field="word_lists">
          <WordLists descriptionMode="tooltip" grouped />
        </ScopedSetting>
      </SettingsGroup>

      {/* DanyWhere: experimental settings of a dictation, formerly on the
          Debug page and, like it, shown in debug mode only. The detection
          window belongs to the language detection. */}
      {debugMode && (
        <SettingsGroup title={t("settings.advanced.groups.experimental")}>
          <ScopedSetting field="language_detection">
            <LanguageDetection descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
          <ScopedSetting field="language_detection_window_secs">
            <LanguageDetectionWindow descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
          <ScopedSetting field="sound_theme">
            <SoundPicker
              label={t("settings.debug.soundTheme.label")}
              description={t("settings.debug.soundTheme.description")}
            />
          </ScopedSetting>
          <ScopedSetting field="always_on_microphone">
            <AlwaysOnMicrophone descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
          <ScopedSetting field="clamshell_microphone">
            <ClamshellMicrophoneSelector
              descriptionMode="tooltip"
              grouped={true}
            />
          </ScopedSetting>
          <ScopedSetting field="airpods_mode">
            <AirPodsMode descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
        </SettingsGroup>
      )}
    </div>
  );
};
