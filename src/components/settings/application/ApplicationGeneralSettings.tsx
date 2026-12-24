import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { AutostartToggle } from "../AutostartToggle";
import { StartHidden } from "../StartHidden";
import { StartPageChoice } from "../StartPageChoice";
import { ShowInDockChoice } from "../ShowInDockChoice";
import { ShowTrayIcon } from "../ShowTrayIcon";
import { AppLanguageSelector } from "../AppLanguageSelector";
import { ThemeSelector } from "../ThemeSelector";
import { WindowSizes } from "../WindowSizes";
import { ShortcutInput } from "../ShortcutInput";
import {
  APP_BINDINGS,
  LISTED_WITH_KEYS_ONLY,
  PIECE_BINDINGS,
} from "@/lib/appKeys";
import { useSettingsStore } from "@/stores/settingsStore";
import { useSelectionOnRequest } from "@/hooks/useSelectionOnRequest";
import { useOsType } from "@/hooks/useOsType";

/** DanyWhere: Application settings › General (qa 2026-11-19_1711 P11): how
 * the app starts and looks, and the shortcuts of the whole app. Formerly
 * in Advanced › App and About. */
export const ApplicationGeneralSettings: React.FC = () => {
  const { t } = useTranslation();
  // Where no selection can be read, the shortcuts of the pieces do
  // nothing: switched off, with the reason (`selection_request`).
  const readsSelection = useSelectionOnRequest() !== false;
  // Linux reads where the desktop session offers its selection (not
  // GNOME under Wayland): the reason is the session's, not the system's.
  const notHere =
    useOsType() === "linux"
      ? t("settings.general.shortcut.notInThisSession")
      : t("settings.general.shortcut.notOnThisSystem");
  const bindings = useSettingsStore((state) => state.settings?.bindings);
  const listed = APP_BINDINGS.filter(
    (id) =>
      !LISTED_WITH_KEYS_ONLY.includes(id) ||
      Boolean(bindings?.[id]?.current_binding?.trim()),
  );
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("sidebar.general")}>
        <AutostartToggle descriptionMode="tooltip" grouped={true} />
        <StartHidden descriptionMode="tooltip" grouped={true} />
        <StartPageChoice descriptionMode="tooltip" grouped={true} />
        <ShowTrayIcon descriptionMode="tooltip" grouped={true} />
        <ShowInDockChoice descriptionMode="tooltip" grouped={true} />
        <AppLanguageSelector descriptionMode="tooltip" grouped={true} />
        <ThemeSelector descriptionMode="tooltip" grouped={true} />
        <WindowSizes descriptionMode="tooltip" grouped={true} />
      </SettingsGroup>
      {/* DanyWhere: the shortcuts that do the same in every profile and
          leave it as it is (`danywhere_core::app_keys`): kept once, outside
          any scope, so they read and write the app's own bindings. Without
          Accessibility, on macOS, the paste shortcut is the "Insert Last
          Dictation" service's (insert_service.rs). */}
      <SettingsGroup title={t("settings.general.appShortcuts")}>
        {listed.map((id) => (
          <ShortcutInput
            key={id}
            shortcutId={id}
            grouped={true}
            unavailable={
              !readsSelection && PIECE_BINDINGS.includes(id)
                ? notHere
                : undefined
            }
          />
        ))}
      </SettingsGroup>
    </div>
  );
};
