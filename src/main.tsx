import React from "react";
import ReactDOM from "react-dom/client";
import { platform } from "@tauri-apps/plugin-os";
import App from "./App";
import SettingsWindow from "./SettingsWindow";
import { installCompatShims } from "./lib/compat";
import {
  applyTheme,
  getStoredTheme,
  syncThemeFromSettings,
} from "./lib/utils/theme";
import { followStoredAppearance } from "./lib/followAppearance";
import { loadUserTheme } from "./lib/loadUserTheme";

// Initialize i18n
import "./i18n";

import { useModelStore } from "./stores/modelStore";
import { listenForPlaces } from "./stores/navigationRequestStore";
import { thisWindow } from "./lib/thisWindow";
import { useNoticeStore } from "./stores/noticeStore";
import { commands } from "./bindings";
import { useTranscriptionJobsStore } from "./stores/transcriptionJobsStore";

/** DanyWhere: starts the page of the window it is in: the main window's with
 * History, or the settings window's (`lib/thisWindow.ts`). */
const startApp = () => {
  const main = thisWindow() === "main";
  installCompatShims();

  // Set platform before render so CSS can scope per-platform (e.g. scrollbar styles)
  document.documentElement.dataset.platform = platform();

  // Apply the last-known theme synchronously before render to avoid a flash of
  // the wrong palette, then reconcile with the persisted setting once it loads.
  applyTheme(getStoredTheme());
  syncThemeFromSettings();
  // DanyWhere: from here on the window's language and palette follow the
  // settings, also where another window changed them.
  followStoredAppearance();
  // DanyWhere: the user's theme file, after the built-in styles.
  loadUserTheme();

  // Initialize model store (loads models and sets up event listeners)
  useModelStore.getState().initialize();
  useTranscriptionJobsStore.getState().initialize();
  // DanyWhere: the places the backend asks this window to show, for the
  // tray's menu, macOS's menu bar and the other window's buttons.
  void listenForPlaces();
  // DanyWhere: once notices listen, warn about prompts that still have old
  // parts, so the warning also pops up (src-tauri/src/prompt_frame.rs); once
  // per start, which is the main window's.
  void useNoticeStore
    .getState()
    .initialize()
    .then(() => (main ? commands.checkPromptsForOldParts() : undefined));

  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>{main ? <App /> : <SettingsWindow />}</React.StrictMode>,
  );
};

// DanyWhere: the settings window shows the user manual in a frame
// (`ManualPage`). For a file the build lacks, the app's origin answers with
// this page; in a frame the app doesn't start a second time, and the manual's
// page moves on to another page (or says the build has no manual).
if (window.self === window.top) {
  startApp();
}
