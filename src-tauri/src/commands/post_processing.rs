//! Commands of post-processing: time limits, effort, the prompt list and the
//! warning about prompts with old parts. Each takes what it needs from the
//! app and calls the core function that does the work.

use crate::app_ports::AppSide;
use tauri::AppHandle;

use crate::settings_store::{get_settings, update_settings};
use danywhere_core::notices;
use danywhere_core::notices::NoticeSource;
use danywhere_core::post_process_effort;
use danywhere_core::post_process_effort::EffortOptions;
use danywhere_core::prompt_library;
use danywhere_core::prompt_library::PromptOrderEntry;
use danywhere_core::{llm_timeouts, prompt_frame};

/// Sets the time limit for post-processing, in whole seconds.
#[tauri::command]
#[specta::specta]
pub fn change_post_process_timeout_setting(app: AppHandle, secs: u64) -> Result<(), String> {
    update_settings(&app, |settings| {
        llm_timeouts::set_post_process_timeout(settings, secs)
    })?;
    Ok(())
}

/// Sets the time limit for the model list request, in whole seconds.
#[tauri::command]
#[specta::specta]
pub fn change_model_list_timeout_setting(app: AppHandle, secs: u64) -> Result<(), String> {
    update_settings(&app, |settings| {
        llm_timeouts::set_model_list_timeout(settings, secs)
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn get_post_process_effort_options(
    app: AppHandle,
    provider_id: String,
    model: String,
) -> Result<EffortOptions, String> {
    post_process_effort::options_for(&get_settings(&app), &provider_id, &model)
}

#[tauri::command]
#[specta::specta]
pub fn change_post_process_effort_setting(
    app: AppHandle,
    provider_id: String,
    effort: Option<String>,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        post_process_effort::set_for_provider(settings, &provider_id, effort.as_deref())
    })?;
    Ok(())
}

/// Sets which prompts the active profile runs, and their order (the whole
/// list). The list editor sends it after every tick, drag or arrow key.
#[tauri::command]
#[specta::specta]
pub fn change_post_process_prompt_order_setting(
    app: AppHandle,
    order: Vec<PromptOrderEntry>,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        prompt_library::set_order(settings, order);
        Ok(())
    })?;
    // A prompt with ${output} may now leave others out, or no longer.
    prompt_frame::prompts_changed(&AppSide::of(&app));
    Ok(())
}

/// The shown names of the profiles that have prompt `id` active, so deleting
/// it can name them first.
#[tauri::command]
#[specta::specta]
pub fn profiles_using_prompt(app: AppHandle, id: String) -> Vec<String> {
    prompt_library::profiles_using_prompt(&get_settings(&app), &id)
}

/// At startup: raises the warning, or clears it. The frontend calls this
/// once its notices listen, so the warning also pops up in the window; after
/// a dismissal it comes back at the next start while a prompt still has old
/// parts.
#[tauri::command]
#[specta::specta]
pub fn check_prompts_for_old_parts(app: AppHandle) {
    match prompt_frame::outdated_prompts_notice_for(&get_settings(&app)) {
        Some(notice) => {
            // DanyWhere: the notice names the prompts; the log doesn't
            // (names a person gave stay out of it, `log_without_words`).
            log::info!(
                "Prompts with ${{output}} or <transcript> tags: {}",
                danywhere_core::log_without_words::words_left_out(
                    notice.detail.as_deref().unwrap_or_default()
                )
            );
            notices::raise(&AppSide::of(&app), notice);
        }
        None => notices::clear(&AppSide::of(&app), NoticeSource::Prompts),
    }
}
