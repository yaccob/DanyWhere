import React from "react";
import { useTranslation } from "react-i18next";
import { type } from "@tauri-apps/plugin-os";
import { ChannelSelector, useChannelCount } from "../ChannelSelector";
import { useSettings } from "../../../hooks/useSettings";
import { ShortcutInput } from "../ShortcutInput";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { PreferredLanguages } from "../PreferredLanguages";
import { LanguageDetector } from "../LanguageDetector";
// DanyWhere (strand E2): each profile value with its chain and the
// profiles that deviate from it.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";

export const GeneralSettings: React.FC = () => {
  const { t } = useTranslation();
  const isLinux = type() === "linux";
  const { getSetting } = useSettings();
  // The channel's group only where the microphone has more than one.
  const channels = useChannelCount(
    getSetting("selected_microphone") || "default",
  );
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      {/* DanyWhere: the keys of a dictation, what follows them and the
          values a dictation runs with are the page Workflow's (its picture,
          its defaults and a box's steps). Here stays what lies outside the
          workflow: Cancel, which ends every recording, and what the field
          of the defaults changes on this page (the languages, the channel),
          and the language detector's download while it is missing.
          The shortcuts of the whole app are in Application settings ›
          General. */}
      {
        // Cancel shortcut remains hidden on Linux because of dynamic shortcut instability.
        !isLinux && (
          <SettingsGroup title={t("settings.general.shortcut.title")}>
            <ScopedSetting field="bindings" entry="cancel">
              <ShortcutInput shortcutId="cancel" grouped={true} />
            </ScopedSetting>
          </SettingsGroup>
        )
      }
      <SettingsGroup title={t("settings.languages.title")}>
        <ScopedSetting field="spoken_languages">
          <PreferredLanguages descriptionMode="tooltip" grouped={true} />
        </ScopedSetting>
        <LanguageDetector descriptionMode="tooltip" grouped={true} />
      </SettingsGroup>
      {channels > 1 && (
        <SettingsGroup title={t("settings.sound.title")}>
          <ScopedSetting field="selected_channel">
            <ChannelSelector descriptionMode="tooltip" grouped={true} />
          </ScopedSetting>
        </SettingsGroup>
      )}
    </div>
  );
};
