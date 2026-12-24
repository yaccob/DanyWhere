//! DanyWhere: the editor window's sheet (`danywhere_core::editor_sheet`).
//! No text of it is in an error or in the log.

use danywhere_core::editor_sheet::{EditorView, Sheet};
use tauri::AppHandle;

use crate::app_ports::windows::{editor_sheet, retitle_editor};

/// The sheet as the window begins with it, and the window's title with it.
#[tauri::command]
#[specta::specta]
pub async fn get_editor_sheet(app: AppHandle) -> Result<EditorView, String> {
    let Some(kept) = editor_sheet(&app) else {
        return Ok(EditorView::default());
    };
    tauri::async_runtime::spawn_blocking(move || {
        let view = kept.view();
        retitle_editor(&app);
        view
    })
    .await
    .map_err(|error| error.to_string())
}

/// Keeps `sheet` as the window has it now, and `cleared`, what its "Undo"
/// brings back; answers once it is on the disk, with the place of a file
/// that was set aside. The window's title follows first, whatever the disk
/// does; neither waits for the main thread, which may be ending the app.
#[tauri::command]
#[specta::specta]
pub async fn keep_editor_sheet(
    app: AppHandle,
    sheet: Sheet,
    cleared: Option<Sheet>,
) -> Result<Option<String>, String> {
    let kept = editor_sheet(&app).ok_or("there is no data folder in this run")?;
    tauri::async_runtime::spawn_blocking(move || {
        if kept.take(sheet, cleared) {
            retitle_editor(&app);
        }
        kept.write()
    })
    .await
    .map_err(|error| error.to_string())?
}
