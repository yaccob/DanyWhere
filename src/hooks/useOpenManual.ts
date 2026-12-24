import { createContext, useCallback, useContext } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { webManualUrl } from "@/lib/manual";

/** Shows the user manual at `page` (a page's slug, `MANUAL_PAGES` in
 * `src/lib/manual.ts`), or at its home page. */
export type OpenManual = (page?: string) => void;

const OpenManualContext = createContext<OpenManual | null>(null);

/**
 * DanyWhere: the user manual has a window of its own (`ManualWindow`); this
 * lets a control deep inside a page, such as the "?" next to Workflow
 * (`ManualHelpButton`), show it there. `SettingsPage` and `SettingsWindow`
 * provide it, and `App` for History; the first setup, during which only the
 * main window shows, doesn't.
 */
export const OpenManualProvider = OpenManualContext.Provider;

/** How to show the manual from here; none in the first setup. */
export const useOpenManual = (): OpenManual | null =>
  useContext(OpenManualContext);

/**
 * DanyWhere: shows a chapter of DanyWhere's own manual from anywhere: in
 * the manual's window where it can show (`useOpenManual`), else the same chapter of the manual's website in the default browser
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
