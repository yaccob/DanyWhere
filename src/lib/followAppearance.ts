import i18n, { getSupportedLanguage } from "@/i18n";
import { applyTheme } from "@/lib/utils/theme";
import { useSettingsStore } from "@/stores/settingsStore";

/**
 * DanyWhere: keeps this window's language and palette what the settings
 * say, whoever changed them: this window (at once, while the backend stores
 * it, and back where it doesn't) or another one. The title bar's palette is
 * the backend's (`shortcut::apply_window_theme`), for every window alike;
 * the window's title is the app's name in every language. Returns what ends
 * it.
 *
 * A preview of the setup changes the language of this window alone, without
 * storing it; only a stored value that changes counts here.
 */
export const followStoredAppearance = (): (() => void) => {
  const stops = [
    useSettingsStore.subscribe(
      (state) => state.settings?.theme,
      (theme) => {
        if (theme) applyTheme(theme);
      },
    ),
    useSettingsStore.subscribe(
      (state) => state.settings?.app_language,
      (language) => {
        const supported = getSupportedLanguage(language);
        if (supported && supported !== i18n.language) {
          void i18n.changeLanguage(supported);
        }
      },
    ),
  ];
  return () => stops.forEach((stop) => stop());
};
