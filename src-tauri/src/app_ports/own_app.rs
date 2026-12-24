//! DanyWhere itself as the application in front: the app side of
//! `danywhere_core::own_app` and, with it, of the core's question for the
//! application in front (`danywhere_core::app_profiles::FrontmostApp`).
//!
//! Which of its own windows has the focus the app knows from the system's
//! events (`app_ports::windows`), so asking for the application in front
//! waits for no window; only a window's title is asked of the window
//! itself, on the thread that captures it.

use danywhere_core::app_profiles::FrontmostApp;
use danywhere_core::own_app::OwnApp;
use danywhere_platform::window_capture;
use tauri::{AppHandle, Manager};

use super::AppSide;

/// The id DanyWhere goes by among the applications on this system.
pub(crate) fn id(app: &AppHandle) -> String {
    window_capture::own_app_id(&app.config().identifier)
}

impl OwnApp for AppSide {
    fn id(&self) -> String {
        id(&self.0)
    }

    fn name(&self) -> String {
        self.0.package_info().name.clone()
    }

    /// Not while the input method's activation round holds the front for a
    /// moment: DanyWhere's window has the focus then, but nobody went there.
    fn in_front(&self) -> bool {
        !danywhere_platform::input_method::current().holds_the_front()
            && super::windows::worked_in(&self.0).is_some()
    }

    fn window_title(&self) -> Option<String> {
        let label = super::windows::worked_in(&self.0)?;
        self.0.get_webview_window(&label)?.title().ok()
    }
}

/// The application in front, DanyWhere among them.
impl FrontmostApp for AppSide {
    fn frontmost_app(&self) -> Option<String> {
        window_capture::frontmost_id(self)
    }
}
