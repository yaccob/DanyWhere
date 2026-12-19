//! DanyWhere: "Report a Problem" on the page About
//! (`danywhere_core::problem_report`).

use danywhere_core::notices::NoticeAsked;
use danywhere_core::problem_report::{self, ProblemReport};
use tauri::AppHandle;

/// The report's lines, gathered once each time the window opens it: the
/// window takes lines out and joins what goes out itself, without asking
/// again. Sends nothing anywhere: the window opens the address once the
/// person presses its button. `asked`: the message whose panel asked for the
/// report, a notice by its code and source or a fault only the window saw,
/// which the report names; without one the report's own choice
/// (`notices::for_report`).
#[tauri::command]
#[specta::specta]
pub async fn get_problem_report(app: AppHandle, asked: Option<NoticeAsked>) -> ProblemReport {
    danywhere_core::runtime::spawn_blocking(move || {
        let facts = crate::app_ports::problem_report::facts(&app, asked);
        problem_report::report(&facts)
    })
    .await
    .expect("get_problem_report panicked")
}
