import { createContext, useCallback, useContext } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { webManualUrl } from "@/lib/manual";

/** Shows the user manual at `page` (a page's slug, `MANUAL_PAGES` in
 * `src/lib/manual.ts`), or at its home page. */
export type OpenManual = (page?: string) => void;

const OpenManualContext = createContext<OpenManual | null>(null);

/**
 * DanyWhere: the settings window shows the user manual on a page of its own
 * (`ManualPage`); this lets a control deep inside a settings page, such as
 * the "?" next to End Shortcuts (`ManualHelpButton`), go there.
 * `SettingsPage` provides it, and `App` for the Secure Input bar above it.
 */
export const OpenManualProvider = OpenManualContext.Provider;

/** How to show the manual from here; none outside the settings window. */
export const useOpenManual = (): OpenManual | null =>
  useContext(OpenManualContext);

/**
 * DanyWhere: shows a chapter of DanyWhere's own manual from anywhere: on
 * the settings window's manual page where there is one (`useOpenManual`),
 * else the same chapter of the manual's website in the default browser
 * (`webManualUrl`), as during the onboarding.
 */
export const useShowManualPage = (): ((page: string) => void) => {
  const openManual = useOpenManual();
  const { i18n } = useTranslation();
  return useCallback(
    (page: string) => {
      if (openManual) {
        openManual(page);
        return;
      }
      openUrl(webManualUrl(i18n.language, page)).catch((error) =>
        console.warn(`Failed to open the manual's ${page}:`, error),
      );
    },
    [openManual, i18n.language],
  );
};
