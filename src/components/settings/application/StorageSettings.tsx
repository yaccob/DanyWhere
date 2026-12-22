import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { RecordingStorageLimitSetting } from "../RecordingStorageLimit";
import { ModelUnloadTimeoutSetting } from "../ModelUnloadTimeout";
import { AppDataDirectory } from "../AppDataDirectory";
import { LogDirectory } from "../debug";
import { LocalModelStorage } from "./LocalModelStorage";
import { openLocation } from "@/stores/navigationRequestStore";
import { SpeechModelStorage } from "./SpeechModelStorage";
import { ResetAllSettings } from "./ResetAllSettings";

/** DanyWhere: Application settings › Storage (P11): what the app keeps on
 * disk and in memory. The recordings' limit was in Advanced › History, the
 * model unloading in Advanced › App, the folders on About.
 *
 * The speech models on this computer are listed with their size and a
 * delete that asks the Models page's question (`SpeechModelStorage`), and
 * so are the models on this computer for post-processing
 * (`LocalModelStorage`, sidecar qa 2026-11-28_1346). At the bottom,
 * "Reset All Settings" with the way back (`ResetAllSettings`). */
export const StorageSettings: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.advanced.groups.history")}>
        <RecordingStorageLimitSetting
          descriptionMode="tooltip"
          grouped={true}
        />
        {/* DanyWhere: how long entries stay is set on the page History. */}
        <p className="px-4 py-3 text-sm text-ink-2">
          {t("settings.storage.historyLink")}{" "}
          <button
            type="button"
            onClick={() => openLocation({ kind: "history" })}
            className="cursor-pointer text-logo-primary underline underline-offset-2"
          >
            {t("settings.storage.historyLinkButton")}
          </button>
        </p>
      </SettingsGroup>
      <SettingsGroup title={t("sidebar.models")}>
        <ModelUnloadTimeoutSetting descriptionMode="tooltip" grouped={true} />
      </SettingsGroup>
      <SpeechModelStorage />
      <LocalModelStorage />
      <SettingsGroup>
        <AppDataDirectory descriptionMode="tooltip" grouped={true} />
        <LogDirectory grouped={true} />
      </SettingsGroup>
      <ResetAllSettings />
    </div>
  );
};
