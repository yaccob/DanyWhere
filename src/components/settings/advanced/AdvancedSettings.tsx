import React from "react";
import { useTranslation } from "react-i18next";
import { CustomWords, ProfileWords } from "../CustomWords";
import { WordLists } from "../WordLists";
import { WordListLlmCheck, WordListModelHint } from "../WordListModelHint";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { useSettings } from "../../../hooks/useSettings";
import { AlwaysOnMicrophone } from "../AlwaysOnMicrophone";
// DanyWhere (strand E2): each profile value with its chain and the
// profiles that deviate from it.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";

export const AdvancedSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const debugMode = getSetting("debug_mode") ?? false;

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      {/* DanyWhere: the overlay, the way a text goes in, the voice activity
          detection, the long recordings, the filler words' switch, the
          language detection, the sound theme and the microphones of a
          dictation are the workflow's defaults: the page Workflow sets them.
          What stays here is changed here, also from that page's field: the
          word lists, the words, and "Always-On Microphone", which holds
          between the dictations. */}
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
        {/* DanyWhere: only for a speech model without vocabulary; it
            says whom the check asks, which the field of the workflow's
            defaults doesn't. */}
        <ScopedSetting field="word_list_llm_check">
          <WordListLlmCheck descriptionMode="inline" grouped />
        </ScopedSetting>
        <ScopedSetting field="custom_words">
          <CustomWords descriptionMode="tooltip" grouped />
        </ScopedSetting>
        <ScopedSetting field="profile_words" profileOnly>
          <ProfileWords descriptionMode="tooltip" grouped />
        </ScopedSetting>
        <ScopedSetting field="word_lists">
          <WordLists descriptionMode="tooltip" grouped />
        </ScopedSetting>
      </SettingsGroup>

      {/* DanyWhere: experimental settings, formerly on the Debug page and,
          like it, shown in debug mode only. */}
      {debugMode && (
        <SettingsGroup title={t("settings.advanced.groups.experimental")}>
          <ScopedSetting field="always_on_microphone">
            <AlwaysOnMicrophone descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
        </SettingsGroup>
      )}
    </div>
  );
};
