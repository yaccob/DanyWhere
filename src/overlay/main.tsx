import React from "react";
import ReactDOM from "react-dom/client";
import { platform } from "@tauri-apps/plugin-os";
import RecordingOverlay from "./RecordingOverlay";
import {
  applyTheme,
  getStoredTheme,
  syncThemeFromSettings,
} from "@/lib/utils/theme";
import { keepPage } from "@/lib/keepPage";
import { loadUserTheme } from "@/lib/loadUserTheme";
import { followKeyLabels } from "@/lib/followKeyLabels";
import { events } from "@/bindings";
import "@/i18n";

// A separate webview from the settings window, so the overlay has to set
// `data-theme` on its own document: last-known theme before render (shared
// localStorage) to avoid a flash, reconcile with the persisted setting in case
// the overlay booted first, then follow live changes.
applyTheme(getStoredTheme());
syncThemeFromSettings();
void events.themeChanged.listen((event) => applyTheme(event.payload));
// DanyWhere: the user's theme file, after the built-in styles.
loadUserTheme();
// DanyWhere: the keys it names are called what is printed on them.
followKeyLabels();

// The overlay floats over other apps, so a stray right-click must not open the
// webview's default menu (Reload, Save as, Print, ...). Kept in dev for Inspect.
if (import.meta.env.PROD) {
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}
// DanyWhere: nor do the keys and buttons for loading anew, back and forward.
keepPage(document, platform());

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <RecordingOverlay />
  </React.StrictMode>,
);
