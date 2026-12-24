import React from "react";
import ReactDOM from "react-dom/client";
import { platform } from "@tauri-apps/plugin-os";
import App from "./App";
import EditorWindow from "./EditorWindow";
import ManualWindow from "./ManualWindow";
import SettingsWindow from "./SettingsWindow";
import { installCompatShims } from "./lib/compat";
import {
  applyTheme,
  getStoredTheme,
  syncThemeFromSettings,
} from "./lib/utils/theme";
import { keepPage } from "./lib/keepPage";
import { followStoredAppearance } from "./lib/followAppearance";
import { followKeyLabels } from "./lib/followKeyLabels";
import { loadUserTheme } from "./lib/loadUserTheme";
import { answerSelectionAsks } from "./lib/ownSelection";

// Initialize i18n
import "./i18n";

import { useModelStore } from "./stores/modelStore";
import { listenForPlaces } from "./stores/navigationRequestStore";
import { thisWindow } from "./lib/thisWindow";
import { useNoticeStore } from "./stores/noticeStore";
import { commands } from "./bindings";
import { useTranscriptionJobsStore } from "./stores/transcriptionJobsStore";

/** DanyWhere: starts the page of the window it is in: the main window's with
 * History, the settings window's, the manual's or the editor's
 * (`lib/thisWindow.ts`). */
const PAGES = {
  main: App,
  settings: SettingsWindow,
  manual: ManualWindow,
  editor: EditorWindow,
};

const startApp = () => {
  const window = thisWindow();
  const main = window === "main";
  const Page = PAGES[window];
  installCompatShims();

  // Set platform before render so CSS can scope per-platform (e.g. scrollbar styles)
  document.documentElement.dataset.platform = platform();
  // DanyWhere: no "Reload" or "Back", which would throw away what is typed.
  keepPage(document, platform());

  // Apply the last-known theme synchronously before render to avoid a flash of
  // the wrong palette, then reconcile with the persisted setting once it loads.
  applyTheme(getStoredTheme());
  syncThemeFromSettings();
  // DanyWhere: from here on the window's language and palette follow the
  // settings, also where another window changed them.
  followStoredAppearance();
  // DanyWhere: and the keys are called what is printed on them.
  followKeyLabels();
  // DanyWhere: the user's theme file, after the built-in styles.
  loadUserTheme();

  // Initialize model store (loads models and sets up event listeners)
  useModelStore.getState().initialize();
  useTranscriptionJobsStore.getState().initialize();
  // DanyWhere: the places the backend asks this window to show, for the
  // tray's menu, macOS's menu bar and the other windows' buttons.
  const places = listenForPlaces();
  // DanyWhere: what is selected in this window, for "Add to Text" and "Add to
  // Context" while it is in front.
  void answerSelectionAsks();
  // DanyWhere: once notices listen, warn about prompts that still have old
  // parts, so the warning also pops up (src-tauri/src/prompt_frame.rs); once
  // per start, which is the main window's.
  void useNoticeStore
    .getState()
    .initialize()
    .then(() => (main ? commands.checkPromptsForOldParts() : undefined));

  const root = ReactDOM.createRoot(
    document.getElementById("root") as HTMLElement,
  );
  const render = () =>
    root.render(
      <React.StrictMode>
        <Page />
      </React.StrictMode>,
    );
  // DanyWhere: a manual made for a "?" begins at its chapter, not at the page
  // one read last and then there.
  if (window === "manual") void places.then(render, render);
  else render();
};

// DanyWhere: the manual window shows the user manual in a frame
// (`ManualPage`). For a file the build lacks, the app's origin answers with
// this page; in a frame the app doesn't start a second time, and the manual's
// page moves on to another page (or says the build has no manual).
if (window.self === window.top) {
  startApp();
}
