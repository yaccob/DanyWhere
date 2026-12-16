//! DanyWhere: the app's side of the shortcuts of the collected context
//! (`danywhere_core::context_keys`): the host a press runs with, and the
//! three shortcut actions, which hand a press to the thread that runs them
//! one after the other and return at once, so the thread that hears the keys
//! never waits for a selection to be read.

use std::sync::Arc;
use std::time::Duration;

use danywhere_core::context_collection::ContextCollection;
use danywhere_core::context_keys::{CollectedNotice, ContextKey, ContextKeyHost, ContextKeys};
use danywhere_core::events::EventSink;
use danywhere_core::selection_request::{SelectionAnswer, SelectionOnRequest};
use danywhere_platform::selected_text::RequestedSelection;
use tauri::{AppHandle, Manager};

use crate::actions::ShortcutAction;
use crate::app_ports::AppSide;
use crate::app_surface::SurfaceExt;

impl ContextKeyHost for AppSide {
    fn collection(&self) -> Option<Arc<ContextCollection>> {
        self.0
            .try_state::<Arc<ContextCollection>>()
            .map(|state| state.inner().clone())
    }

    fn read_selection(&self) -> SelectionAnswer {
        // The profile in use names the excluded applications; macOS says
        // whether DanyWhere may read other applications.
        let settings = crate::settings_store::get_settings(&self.0);
        let granted = danywhere_platform::accessibility::state(&settings).trusted();
        RequestedSelection.read_now(&settings.dictation_context.excluded_apps, granted)
    }

    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or_default()
    }

    fn events(&self) -> &dyn EventSink {
        self
    }

    fn overlay_busy(&self) -> bool {
        crate::overlay::is_session_showing() || self.0.dictation_in_progress()
    }

    fn show_collected_notice(&self, notice: &CollectedNotice, duration: Duration) {
        crate::overlay::show_collected_notice(&self.0, notice, duration);
    }
}

/// Starts the thread the presses run on and keeps it in the app's state.
pub fn start(app: &AppHandle) {
    app.manage(ContextKeys::start(Arc::new(AppSide::of(app))));
}

/// A shortcut of the collected context: it acts on its release, so a held
/// key or its repeat counts once, as the word list's shortcut does.
struct ContextKeyAction(ContextKey);

impl ShortcutAction for ContextKeyAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        match app.try_state::<ContextKeys>() {
            Some(keys) => keys.press(self.0),
            None => log::warn!(
                "Collected context: the shortcuts aren't started; {:?} not run",
                self.0
            ),
        }
    }
}

/// The three actions by their binding ids, for `actions::ACTION_MAP`.
pub fn actions() -> Vec<(String, Arc<dyn ShortcutAction>)> {
    [
        ContextKey::Add,
        ContextKey::RemoveNewest,
        ContextKey::RemoveAll,
    ]
    .into_iter()
    .map(|key| {
        (
            key.binding().to_string(),
            Arc::new(ContextKeyAction(key)) as Arc<dyn ShortcutAction>,
        )
    })
    .collect()
}
