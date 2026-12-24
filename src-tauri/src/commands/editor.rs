//! DanyWhere: the editor window's sheet (`danywhere_core::editor_sheet`).
//! No text of it is in an error or in the log.

use danywhere_core::editor_sheet::{EditorView, Sheet};
use tauri::AppHandle;

use crate::app_ports::windows::{editor_sheet, retitle_editor};

/// The sheet as the window begins with it.
#[tauri::command]
#[specta::specta]
pub fn get_editor_sheet(app: AppHandle) -> EditorView {
    editor_sheet(&app)
        .map(|sheet| sheet.view())
        .unwrap_or_default()
}

/// Keeps `sheet` as the window has it now, and `cleared`, what its "Undo"
/// brings back; answers once it is on the disk. The window's title follows
/// first, whatever the disk does.
#[tauri::command]
#[specta::specta]
pub async fn keep_editor_sheet(
    app: AppHandle,
    sheet: Sheet,
    cleared: Option<Sheet>,
) -> Result<(), String> {
    let kept = editor_sheet(&app).ok_or("there is no data folder in this run")?;
    tauri::async_runtime::spawn_blocking(move || {
        kept.take(sheet, cleared);
        retitle_editor(&app);
        kept.write()
    })
    .await
    .map_err(|error| error.to_string())?
}
