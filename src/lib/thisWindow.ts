// DanyWhere: which of the app's own windows this page is in. Every window
// loads the same page (`src/main.tsx`); the backend names each as it makes
// it (`danywhere_core::app_windows`).
import { getCurrentWindow } from "@tauri-apps/api/window";

/** The main window shows History, the settings window all else. */
export type AppWindow = "main" | "settings";

export const thisWindow = (): AppWindow =>
  getCurrentWindow().label === "settings" ? "settings" : "main";
