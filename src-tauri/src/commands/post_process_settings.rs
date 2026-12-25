//! The commands of the post-processing providers and prompts: a provider's
//! address, API format, key and model, the provider in use, the model list,
//! and the prompts of the library all profiles share. What they decide is in
//! `post_process_providers` and `prompt_library`.

use crate::app_ports::AppSide;
use tauri::AppHandle;

use danywhere_core::post_process_providers;
use danywhere_core::post_process_providers::ModelList;
use danywhere_core::prompt_library::{self, DeletedPrompt, PromptOrders, UpdatedPrompt};
use danywhere_core::settings;
use danywhere_core::settings::LLMPrompt;

#[tauri::command]
#[specta::specta]
pub fn change_post_process_base_url_setting(
    app: AppHandle,
    provider_id: String,
    base_url: String,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        post_process_providers::set_base_url(settings, &provider_id, base_url)
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_post_process_api_format_setting(
    app: AppHandle,
    provider_id: String,
    api_format: settings::PostProcessApiFormat,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        post_process_providers::set_api_format(settings, &provider_id, api_format)
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_post_process_api_key_setting(
    app: AppHandle,
    provider_id: String,
    api_key: String,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        post_process_providers::set_api_key(settings, &provider_id, api_key)
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_post_process_model_setting(
    app: AppHandle,
    provider_id: String,
    model: String,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        post_process_providers::set_model(settings, &provider_id, model)
    })?;
    Ok(())
}

/// DanyWhere: where post-processing with the provider `provider_id` sends
/// a dictation's text in `scope` (`None`: the profile a dictation started
/// now gets), with what the server in use offers now
/// (`danywhere_core::words_go::post_process_goes`), for the sentence below
/// the choice of the provider: the provider, or the server that does it
/// instead, and the way back.
#[tauri::command]
#[specta::specta]
pub fn get_post_process_goes(
    app: AppHandle,
    scope: Option<danywhere_core::profile_layers::Scope>,
    provider_id: String,
) -> danywhere_core::words_go::PostProcessGoes {
    let mut settings = crate::app_ports::word_list_check::settings_in(&app, scope.as_ref());
    settings.post_process_provider_id = provider_id;
    let offer = crate::app_ports::word_list_check::server_offer(&app, &settings);
    let shut_out = crate::chosen_server::shut_out(&app, &settings);
    danywhere_core::words_go::post_process_goes(&settings, offer.as_ref(), shut_out)
}

/// DanyWhere: the way of the check of the word lists' names for a
/// dictation in `scope` (`None`: the profile a dictation started now gets)
/// as it would start now, where it goes through the server in use
/// (`danywhere_core::words_go::TextGoes::name_check_through_server`), for
/// the sentence below the choice of the provider and the page Server's;
/// `None` where it goes to the provider from here, or nowhere. The same
/// rule and values as the page Word Lists (`get_word_list_check_asks`).
#[tauri::command]
#[specta::specta]
pub fn get_name_check_server(
    app: AppHandle,
    scope: Option<danywhere_core::profile_layers::Scope>,
) -> Option<danywhere_core::words_go::TextTo> {
    let settings = crate::app_ports::word_list_check::settings_in(&app, scope.as_ref());
    crate::dictation_place::name_check_through_server_now(&app, &settings)
}

/// DanyWhere: what goes to the language model along with `prompt` in
/// `scope`, with its words, for the sentence below the prompt editor
/// (`danywhere_core::prompt_along`): read from the ends of the scope's
/// workflow, never from the profile in use, with the kinds of pieces the
/// collection holds now and the window's `placeholders` where only a
/// dictation has a text. Off the main thread: a workflow is worked out for
/// it.
#[tauri::command]
#[specta::specta]
pub async fn get_prompt_along(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    prompt: String,
    placeholders: danywhere_core::prompt_along::Placeholders,
) -> Result<danywhere_core::prompt_along::Along, String> {
    let stored = crate::settings_store::get_settings(&app);
    let collected = super::collected_context::kinds_now(&app);
    tauri::async_runtime::spawn_blocking(move || {
        danywhere_core::prompt_along::along_in_scope(
            &stored,
            &scope,
            &prompt,
            &placeholders,
            collected,
            danywhere_core::settings::system_platform(),
        )
    })
    .await
    .map_err(|error| format!("what goes along with a prompt wasn't worked out: {error}"))
}

/// DanyWhere: what the server in use does with a dictation's text for
/// post-processing by the settings (`danywhere_core::words_go::server_post_processing`),
/// for the sentence of the page Server's group; `None` where it does
/// nothing with it.
#[tauri::command]
#[specta::specta]
pub fn get_server_text_hands(app: AppHandle) -> Option<danywhere_core::words_go::ServerHands> {
    danywhere_core::words_go::server_post_processing(&crate::dictation_place::settings_now(&app))
}

/// DanyWhere: whether handing on to the profile's provider, chosen on the
/// server in use over an encrypted connection, is off since the server's
/// address has none (`danywhere_core::server_post_process_choice::forward_held_back`),
/// for the page Server's group to say why.
#[tauri::command]
#[specta::specta]
pub fn get_forward_held_back(app: AppHandle) -> bool {
    danywhere_core::server_post_process_choice::forward_held_back(
        &crate::dictation_place::settings_now(&app),
    )
}

#[tauri::command]
#[specta::specta]
pub fn set_post_process_provider(app: AppHandle, provider_id: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        post_process_providers::select(settings, &provider_id)
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn fetch_post_process_models(
    app: AppHandle,
    provider_id: String,
) -> Result<Vec<String>, String> {
    let settings = crate::settings_store::get_settings(&app);
    match post_process_providers::model_list(&settings, &provider_id, apple_intelligence_model())? {
        ModelList::Known(models) => Ok(models),
        ModelList::Fetch { provider, api_key } => {
            crate::llm_client::fetch_models(
                crate::post_process_signin::app_side::plan_session(&app).as_ref(),
                &provider,
                api_key,
                danywhere_core::llm_timeouts::model_list_timeout(&settings),
                &settings.effort_memory,
            )
            .await
        }
    }
}

/// Apple Intelligence's model where this build has it.
fn apple_intelligence_model() -> Option<&'static str> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some(settings::APPLE_INTELLIGENCE_DEFAULT_MODEL_ID)
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        None
    }
}

#[tauri::command]
#[specta::specta]
pub fn add_post_process_prompt(
    app: AppHandle,
    name: String,
    prompt: String,
) -> Result<LLMPrompt, String> {
    // DanyWhere: into the library all profiles share (`prompt_library`):
    // under a name no other prompt has, at the end, active in no profile.
    let added_at = chrono::Utc::now().timestamp_millis();
    let mut new_prompt = None;
    crate::settings_store::update_settings(&app, |settings| {
        new_prompt = Some(danywhere_core::prompt_library::add(
            settings, &name, &prompt, added_at,
        )?);
        Ok(())
    })?;
    let new_prompt = new_prompt.expect("an added prompt");
    // DanyWhere: the warning about prompts with old parts.
    danywhere_core::prompt_frame::prompts_changed(&AppSide::of(&app));

    Ok(new_prompt)
}

/// DanyWhere: changes the library's prompts by `change` (`prompt_library`)
/// and looks again whether one has old parts, which has a warning.
fn change_prompts<T>(
    app: &AppHandle,
    change: impl FnOnce(&mut settings::AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let mut answer = None;
    crate::settings_store::update_settings(app, |settings| {
        answer = Some(change(settings)?);
        Ok(())
    })?;
    danywhere_core::prompt_frame::prompts_changed(&AppSide::of(app));
    Ok(answer.expect("a stored change has its answer"))
}

/// DanyWhere: changes a prompt in every profile; a name another prompt has
/// is refused. The answer is what [`take_back_prompt_update`] needs for
/// "Undo".
#[tauri::command]
#[specta::specta]
pub fn update_post_process_prompt(
    app: AppHandle,
    id: String,
    name: String,
    prompt: String,
) -> Result<UpdatedPrompt, String> {
    change_prompts(&app, |settings| {
        prompt_library::update(settings, &id, &name, &prompt)
    })
}

/// DanyWhere: takes an [`update_post_process_prompt`] back.
#[tauri::command]
#[specta::specta]
pub fn take_back_prompt_update(app: AppHandle, updated: UpdatedPrompt) -> Result<(), String> {
    change_prompts(&app, |settings| {
        prompt_library::take_back_update(settings, &updated)
    })
}

/// DanyWhere: deletes a prompt out of the library and every profile's
/// order, at once; never the last one. The window names the profiles that
/// have it active before it asks for this. The answer is what
/// [`restore_post_process_prompt`] needs for "Undo"; `earlier`: the `before`
/// of the last deleted prompt that can still come back.
#[tauri::command]
#[specta::specta]
pub fn delete_post_process_prompt(
    app: AppHandle,
    id: String,
    earlier: Option<PromptOrders>,
) -> Result<DeletedPrompt, String> {
    change_prompts(&app, |settings| {
        prompt_library::delete(settings, &id, earlier.as_ref())
    })
}

/// DanyWhere: takes a [`delete_post_process_prompt`] back.
#[tauri::command]
#[specta::specta]
pub fn restore_post_process_prompt(app: AppHandle, deleted: DeletedPrompt) -> Result<(), String> {
    change_prompts(&app, |settings| {
        prompt_library::restore(settings, &deleted);
        Ok(())
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_post_process_selected_prompt(app: AppHandle, id: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        // DanyWhere: the prompt becomes the active profile's only active one
        // (`prompt_library`).
        danywhere_core::prompt_library::select_only(settings, &id)?;
        Ok(())
    })?;
    danywhere_core::prompt_frame::prompts_changed(&AppSide::of(&app));
    Ok(())
}
