//! The commands of transcription: languages, translation, the word list and
//! its check, language detection, the recording buffer, voice activity
//! detection, long recordings, filler words, the Chinese script and the
//! accelerator.

use crate::app_events::EventSinkExt;
use tauri::{AppHandle, Manager};

use crate::tray;
use danywhere_core::events::CoreEvent;
use danywhere_core::settings;
use danywhere_core::settings::{ChineseScript, LanguageDetectionMode};
use danywhere_transcription::server_client::{LinkState, ServerClient, ServerState};

#[tauri::command]
#[specta::specta]
pub fn change_language_detection_window_setting(app: AppHandle, secs: u32) -> Result<(), String> {
    let secs = danywhere_core::setting_choices::language_detection_window_secs(secs);
    crate::settings_store::update_settings(&app, |settings| {
        settings.language_detection_window_secs = secs;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_translate_to_english_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.translate_to_english = enabled;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_selected_language_setting(app: AppHandle, language: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.selected_language = language.clone();
        Ok(())
    })?;
    tray::update_tray_menu(&app);

    // The tray can change it too; keep the settings window in sync.
    app.send(CoreEvent::SettingsChanged {
        setting: "selected_language",
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_spoken_languages_setting(
    app: AppHandle,
    languages: Vec<String>,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.spoken_languages = languages;
        Ok(())
    })?;
    tray::update_tray_menu(&app);
    // DanyWhere: a server model that doesn't speak a new language gives way
    // to one that does (`server_model_choice`).
    let chooser = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = crate::server_model_choice::choose_now(&chooser) {
            log::warn!("Choosing the server's speech model failed: {error}");
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn update_custom_words(app: AppHandle, words: Vec<String>) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.custom_words = words;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_language_detection_setting(
    app: AppHandle,
    mode: LanguageDetectionMode,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.language_detection = mode;
        Ok(())
    })?;
    tray::update_tray_menu(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_extra_recording_buffer_setting(app: AppHandle, ms: u64) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.extra_recording_buffer_ms = ms;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_lazy_stream_close_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.lazy_stream_close = enabled;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_vad_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.vad_enabled = enabled;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_long_form_chunking_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.long_form_chunking = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: why a dictation in `selected_language`, by a profile that
/// names `spoken_languages`, gets no words from the preview's model beside
/// its own (`live_preview`), for the row of the setting to say; `None` when
/// it does. The languages are the ones of the page the row is on (the
/// defaults or a profile), which need not be the ones in use.
#[tauri::command]
#[specta::specta]
pub fn get_live_preview_unavailable(
    app: AppHandle,
    selected_language: String,
    spoken_languages: Vec<String>,
) -> Option<danywhere_core::live_preview::PreviewUnavailable> {
    app.state::<std::sync::Arc<danywhere_transcription::transcription::TranscriptionManager>>()
        .preview_unavailable(&selected_language, &spoken_languages)
}

/// DanyWhere: the id of the speech model that shows the words of the
/// preview beside another model (`live_preview::PREVIEW_MODEL_ID`), so the
/// row of the setting can offer its download without the frontend naming
/// the model a second time.
#[tauri::command]
#[specta::specta]
pub fn get_live_preview_model_id() -> String {
    danywhere_core::live_preview::PREVIEW_MODEL_ID.to_string()
}

#[tauri::command]
#[specta::specta]
pub fn change_filler_word_removal_enabled_setting(
    app: AppHandle,
    enabled: bool,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.filler_word_removal_enabled = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: switches the word list check (`word_list_check`) on or off.
#[tauri::command]
#[specta::specta]
pub fn change_word_list_llm_check_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.word_list_llm_check = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: whom the word list check asks in `scope` now, as a dictation
/// there would have it asked (`danywhere_core::word_list_check::whom`), for
/// the page Word Lists; whether the switch is on or not.
#[tauri::command]
#[specta::specta]
pub fn get_word_list_check_asks(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> danywhere_core::word_list_check::CheckAsks {
    crate::app_ports::word_list_check::asks_in(&app, &scope)
}

/// DanyWhere: whether the speech model of a dictation in `scope` takes the
/// word lists while it recognizes, on whichever computer it runs now, so
/// the step "Check names" of the page Workflow asks nobody there; `model`:
/// the one the exit's recognizing step names instead of the scope's.
#[tauri::command]
#[specta::specta]
pub fn get_model_takes_word_lists(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    model: Option<String>,
) -> bool {
    crate::app_ports::word_list_check::gets_word_lists_in(&app, &scope, model)
}

/// DanyWhere: whether the recognition of a dictation in `scope` gets the
/// word lists now (`danywhere_core::word_list_recognition`), for the page
/// Word Lists' hint; `None` where nothing transcribes a dictation now.
#[tauri::command]
#[specta::specta]
pub fn get_word_list_recognition(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> Option<danywhere_core::word_list_recognition::WordListRecognition> {
    crate::app_ports::first_terms::word_list_recognition_in(&app, &scope)
}

#[tauri::command]
#[specta::specta]
pub fn change_chinese_script_setting(app: AppHandle, script: ChineseScript) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.chinese_script = script;
        Ok(())
    })?;
    Ok(())
}

/// Save accelerator settings and make the next model use reload with them.
/// The currently running transcription, if any, keeps its existing engine.
fn save_accelerator_and_reload_next_use(
    app: &AppHandle,
    change: impl FnOnce(&mut settings::AppSettings),
) -> Result<(), String> {
    crate::settings_store::update_settings(app, |s| {
        change(s);
        Ok(())
    })?;

    let tm =
        app.state::<std::sync::Arc<danywhere_transcription::transcription::TranscriptionManager>>();
    tm.reload_model_on_next_use();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_transcribe_accelerator_setting(
    app: AppHandle,
    accelerator: settings::TranscribeAcceleratorSetting,
) -> Result<(), String> {
    save_accelerator_and_reload_next_use(&app, |s| s.transcribe_accelerator = accelerator)?;
    app.state::<std::sync::Arc<danywhere_transcription::transcription::TranscriptionManager>>()
        .retry_gpu();
    // DanyWhere: with "Auto" the helper has its models to prepare for the GPU.
    if let Some(speech) = app.try_state::<crate::app_managers::SpeechHelper>() {
        speech.nudge();
    }
    Ok(())
}

/// DanyWhere: tells the app's link the server the settings name now
/// (`danywhere_transcription::server_client`), and has the model in use
/// loaded again at its next use, by whoever holds it then: the server, or
/// this computer once none is set.
pub(crate) fn apply_server_settings(app: &AppHandle) {
    let stored = crate::settings_store::get_settings(app);
    if let Some(server) = app.try_state::<ServerClient>() {
        server.set_target(crate::app_managers::server_target(&stored));
    }
    if let Some(sharplight) =
        app.try_state::<danywhere_transcription::sharplight_client::SharplightClient>()
    {
        let sign_ins = app.try_state::<crate::server_signin::commands::ServerSignIns>();
        sharplight.set_target(crate::app_managers::sharplight_target(
            &stored,
            sign_ins.as_ref().map(|state| state.inner()),
        ));
    }
    app.state::<std::sync::Arc<danywhere_transcription::transcription::TranscriptionManager>>()
        .reload_model_on_next_use();
}

/// DanyWhere: the address of the DanyWhere server the app holds a session
/// with (`danywhere_core::speech_server`), the application's, on the page
/// Server; empty, as it comes: none, and nothing changes. The link dials the
/// new address at once, and the model in use is loaded again at its next
/// use, by whoever holds it then.
#[tauri::command]
#[specta::specta]
pub fn change_server_address_setting(app: AppHandle, address: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.server_address = address.trim().to_string();
        Ok(())
    })?;
    apply_server_settings(&app);
    Ok(())
}

/// DanyWhere: the app's access key for that server; the link dials again
/// with it at once.
#[tauri::command]
#[specta::specta]
pub fn change_server_access_key_setting(app: AppHandle, key: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.server_access_key = settings::Secret::new(key.trim());
        Ok(())
    })?;
    apply_server_settings(&app);
    Ok(())
}

/// DanyWhere: whether the app uses the server its settings name
/// (`server_enabled`, the switch "Use Server" of the page Server). Off, the
/// link has no server to dial although the address and the access key stay
/// stored, and this computer transcribes; the model in use is loaded again
/// at its next use, by whoever holds it then.
#[tauri::command]
#[specta::specta]
pub fn change_server_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.server_enabled = enabled;
        Ok(())
    })?;
    apply_server_settings(&app);
    Ok(())
}

/// DanyWhere: which kind of server the app uses (`server_kind`, the page
/// Server): a DanyWhere server, as it comes, or a Sharplight server
/// (`danywhere_core::sharplight_server`). Each kind keeps its own address
/// and key. The links ask the server now chosen at once, and the model in
/// use is loaded again at its next use, by whoever holds it then.
#[tauri::command]
#[specta::specta]
pub fn change_server_kind_setting(
    app: AppHandle,
    kind: danywhere_core::sharplight_server::ServerKind,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.server_kind = kind;
        Ok(())
    })?;
    apply_server_settings(&app);
    Ok(())
}

/// DanyWhere: the base address of the Sharplight server
/// (`danywhere_core::sharplight_server`), the application's, on the page
/// Server; DanyWhere's own as it comes. The link asks the new address at
/// once, and the model in use is loaded again at its next use, by whoever
/// holds it then.
#[tauri::command]
#[specta::specta]
pub fn change_sharplight_address_setting(app: AppHandle, address: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.sharplight_address = address.trim().to_string();
        Ok(())
    })?;
    apply_server_settings(&app);
    Ok(())
}

/// The link to the server of the kind the settings choose
/// (`crate::chosen_server`); `None` in a run without a window.
fn chosen_link(
    app: &AppHandle,
    settings: &settings::AppSettings,
) -> Option<crate::chosen_server::ChosenLink> {
    crate::chosen_server::ChosenLink::of(app, settings.server_kind)
}

/// DanyWhere: the speech models the defaults and the profiles chose, each
/// with who transcribes with it now (`danywhere_core::speech_server`), with
/// the server of the kind the settings choose, for the page Server. Empty
/// while no server is in use.
#[tauri::command]
#[specta::specta]
pub fn get_server_models(app: AppHandle) -> Vec<danywhere_core::speech_server::ServerModel> {
    let settings = crate::settings_store::get_settings(&app);
    match chosen_link(&app, &settings) {
        Some(link) => danywhere_core::speech_server::chosen_models(&settings, link.link()),
        // A run without a window has no link.
        None => Vec::new(),
    }
}

/// DanyWhere: what the page Server says of the link to the server of the
/// kind the settings choose: where it stands and what the server offers;
/// the page Models asks it as well, so that it looks at the server too.
#[tauri::command]
#[specta::specta]
pub fn get_server_state(app: AppHandle) -> ServerState {
    let settings = crate::settings_store::get_settings(&app);
    match chosen_link(&app, &settings) {
        Some(link) => {
            // DanyWhere: a Sharplight server's link asks when the
            // page Server, the page Models or the onboarding opens or its
            // window gets the focus again, and while it stays open only
            // while the server isn't reached (`SharplightClient::look`). A
            // window behind others, hidden in the tray or minimized looks at
            // nothing.
            let in_front = app.get_webview_window("main").is_some_and(|window| {
                window.is_visible().unwrap_or(false)
                    && !window.is_minimized().unwrap_or(false)
                    && window.is_focused().unwrap_or(false)
            });
            link.looked_at(in_front);
            link.settings_state(crate::chosen_server::credential(&app, &settings))
        }
        // A run without a window has no link.
        None => ServerState::of(&LinkState::Off),
    }
}

/// DanyWhere: where a dictation with the selected model is transcribed now
/// (`danywhere_core::dictation_place`), for the main window's footer when
/// it opens; each change after that comes as `DictationPlaceChanged`.
/// `None` while there is nothing to say. A dictation started in the
/// window goes into it, so the footer answers with the profile in use
/// (`danywhere_core::app_profiles::SeenFrom::OwnWindow`).
#[tauri::command]
#[specta::specta]
pub fn get_dictation_place(
    app: AppHandle,
) -> Option<danywhere_core::dictation_place::DictationPlace> {
    crate::dictation_place::place_now(&app, &footer_settings(&app))
}

/// DanyWhere: whom the footer's line names as getting a dictation's text
/// as it would start now (`danywhere_core::words_go`), beside
/// [`get_dictation_place`] when the window opens; each change after that
/// comes as `DictationPlaceChanged`. Empty where the text stays here.
#[tauri::command]
#[specta::specta]
pub fn get_dictation_text_to(app: AppHandle) -> Vec<danywhere_core::words_go::LineRecipient> {
    crate::dictation_place::now(&app, &footer_settings(&app)).text_to
}

/// DanyWhere: whom the sentence one sees when pointing at the footer's
/// line adds as getting the text where the server can't (the way back,
/// `danywhere_core::words_go::line_fallback`), beside
/// [`get_dictation_text_to`]; each change after that comes as
/// `DictationPlaceChanged`.
#[tauri::command]
#[specta::specta]
pub fn get_dictation_text_fallback(
    app: AppHandle,
) -> Option<danywhere_core::words_go::LineRecipient> {
    crate::dictation_place::now(&app, &footer_settings(&app)).text_fallback
}

/// DanyWhere: what the page Models shows above and beside its list for a
/// dictation in `scope` (`None`: the profile a dictation started now gets):
/// the footer's line, the server in use with the models it writes text
/// with, and why this computer transcribes
/// (`danywhere_core::model_places`). The page asks again at each
/// `DictationPlaceChanged`, which a change of the server's offer brings too.
#[tauri::command]
#[specta::specta]
pub fn get_model_places(
    app: AppHandle,
    scope: Option<danywhere_core::profile_layers::Scope>,
) -> crate::dictation_place::ModelPlaces {
    let settings = crate::app_ports::word_list_check::settings_in(&app, scope.as_ref());
    crate::dictation_place::model_places(&app, &settings)
}

/// The settings the footer answers with: a dictation into DanyWhere's own
/// window, with the profile in use.
fn footer_settings(app: &AppHandle) -> danywhere_core::settings::AppSettings {
    crate::dictation_place::settings_seen_from(
        app,
        danywhere_core::app_profiles::SeenFrom::OwnWindow,
    )
}

/// DanyWhere: who post-processes while a DanyWhere server is set
/// (`danywhere_core::post_process_place`), the application's: each
/// profile's provider from this computer, as it comes; a model of the
/// server's own, for every profile; or each profile's provider, asked by
/// the server with the profile's key. It applies to the next dictation.
#[tauri::command]
#[specta::specta]
pub fn change_server_post_processing_setting(
    app: AppHandle,
    value: danywhere_core::post_process_place::ServerPostProcessing,
) -> Result<(), String> {
    let value = value.cleaned();
    crate::settings_store::update_settings(&app, |settings| {
        // The person's choice, which the app never fills again
        // (`server_post_process_choice`).
        danywhere_core::server_post_process_choice::set_by_person(settings, value.clone());
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: what follows a server that was to post-process a dictation
/// and didn't, the application's: the text as it was dictated, as it comes,
/// or the profile's provider from this computer, with a warning.
#[tauri::command]
#[specta::specta]
pub fn change_server_post_processing_fallback_setting(
    app: AppHandle,
    value: danywhere_core::post_process_place::ServerFallback,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.server_post_processing_fallback = value;
        Ok(())
    })?;
    Ok(())
}

/// What "Hardware Acceleration" offers on this computer: "Auto" and "CPU",
/// or only "CPU" where the GPU can't be used. No particular card since the
/// user's 358 b, so nothing is enumerated.
#[tauri::command]
#[specta::specta]
pub fn get_available_accelerators() -> danywhere_transcription::speech_devices::AvailableAccelerators
{
    danywhere_transcription::speech_devices::available_accelerators(
        danywhere_transcription::speech_devices::gpu_disabled_for_host(),
    )
}

/// DanyWhere: the compute devices the speech helper sees, and whether this
/// computer has a GPU for speech: the machine's tier, which the models'
/// recommendations and the onboarding's first choice follow
/// (`src/hooks/useMachineTier.ts`). The list comes from the helper's
/// `--info`, read once, on the blocking pool.
#[tauri::command]
#[specta::specta]
pub async fn get_speech_devices(
    app: AppHandle,
) -> danywhere_transcription::speech_devices::SpeechDevices {
    danywhere_core::runtime::spawn_blocking(move || {
        let devices = app
            .try_state::<crate::app_managers::SpeechHelper>()
            .map(|speech| speech.devices().get())
            .unwrap_or_else(|| Err("no speech helper in this run".to_string()))
            .unwrap_or_else(|error| {
                log::info!("Speech devices: none listed ({error})");
                Vec::new()
            });
        danywhere_transcription::speech_devices::report(
            devices,
            danywhere_transcription::speech_devices::gpu_disabled_for_host(),
        )
    })
    .await
    .expect("get_speech_devices panicked")
}
