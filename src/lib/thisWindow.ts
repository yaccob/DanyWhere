// DanyWhere: which of the app's own windows this page is in. Every window
// loads the same page (`src/main.tsx`); the backend names each as it makes
// it (`danywhere_core::app_windows`).
import { getAllWindows, getCurrentWindow } from "@tauri-apps/api/window";

/** The main window shows History, the manual window the user manual, the
 * editor window the sheet one writes on, the settings window all else. */
export type AppWindow = "main" | "settings" | "manual" | "editor";

export const thisWindow = (): AppWindow => {
  const { label } = getCurrentWindow();
  return label === "settings" || label === "manual" || label === "editor"
    ? label
    : "main";
};

/** Whether the person is in another window of DanyWhere now, or closed this
 * one; not where another app is in front. */
export const leftForOwnWindow = async (): Promise<boolean> => {
  const here = getCurrentWindow();
  if (!(await here.isVisible())) return true;
  for (const other of await getAllWindows())
    if (other.label !== here.label && (await other.isFocused())) return true;
  return false;
};
