mod actions;
mod app_delivery;
mod app_dictation_keys;
mod app_events;
// DanyWhere: the app's side of the notice and machinery ports (strand W4b).
mod app_machinery;
// DanyWhere: the app's side of the managers' ports (step 1e-a).
mod app_managers;
mod app_ports;
mod app_setup_probe;
mod app_surface;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod apple_intelligence;
mod autostart;
pub mod cli;
mod commands;
mod coordinator_effects;
#[cfg(test)]
mod dictation_tests;
mod last_dictation;
mod license_notices;
mod llm_client;
mod local_llm;
mod log_file;
// DanyWhere: the Responses API for ChatGPT's plan (`llm_client` sends the
// provider format `Responses` there).
mod llm_responses;
mod managers;
// DanyWhere: loads a local post-processing model when a dictation starts.
mod model_warmup;
mod overlay;
pub mod portable;
// DanyWhere: the browser sign-in of OpenRouter and ChatGPT, its commands,
// its file and ChatGPT's session.
mod post_process_signin;
mod settings_store;
mod shortcut;
mod signal_handle;
mod theme_file;
mod tray;
mod update_checks;

// Modules that moved into danywhere-platform keep their old paths (strand
// A4); these bridges go in phase 4 with the core's.
pub use danywhere_platform::webkit_renderer;
use danywhere_platform::{
    accessibility, clipboard, input, input_method, insert_service, platform_host, secure_input,
    selected_text, system_languages, system_memory, utils, window_capture,
};

// Modules that moved into the core crate keep their old paths
// (`crate::<module>`), so code that has not moved yet compiles unchanged.
// These bridges go in phase 4 of the backend rework, when the paths name
// danywhere_core directly.
#[cfg(test)]
use danywhere_core::llm_test_server;
pub use danywhere_core::transcript_text;
use danywhere_core::{
    accessibility_choice, app_paths, app_profiles, append_text, catalog, delivery,
    dictation_context, dictation_flow, dictation_key_inserts, dictation_snapshot, dictation_start,
    end_keys, events, field_dictation, history_box, history_entry, history_search,
    history_versions, insertion, instruction_keys, key_combo, key_sides, language_guess, languages,
    llm_timeouts, machinery, notice_board, notices, overlay_look, post_process_effort,
    post_process_failure, post_process_mode, post_process_providers, post_process_setup,
    post_processing, profile_effects, profile_layers, profile_redo, profile_transfer, profiles,
    prompt_frame, prompt_library, reply_check, runtime, send_context, setting_choices,
    settings_access, sound_type, start_keys, surface, text_selection, transcription_coordinator,
    transcription_hook, transcription_result, tray_i18n, tray_state, variant, word_list_check,
    word_lists,
};

// Modules that moved into the audio adapter (danywhere-audio) keep their
// old paths too (bridges until phase 4).
use danywhere_audio::{audio_feedback, helpers, sound_file};

// Modules that moved into the transcription adapter
// (danywhere-transcription) keep their old paths too (bridges until
// phase 4); main.rs starts the engine's worker through engine_supervisor.
pub use danywhere_transcription::engine_supervisor;
use danywhere_transcription::{language_detection, memory};

/// The audio toolkit of danywhere-audio, plus the History's recording files
/// (Ogg Opus, old WAV) of danywhere-storage, under the one old path
/// `crate::audio_toolkit::…` (bridge until phase 4).
pub mod audio_toolkit {
    pub use danywhere_audio::audio_toolkit::*;
    pub use danywhere_storage::recording::{
        read_opus_samples, read_recording_samples, read_wav_samples, recording_file_name,
        save_opus_file, save_recording, save_wav_file, verify_recording, verify_wav_file,
        write_playback_wav, RECORDING_EXTENSION,
    };
}

/// The core's settings, plus the three functions of the app's store that
/// code calls as `crate::settings::…` (bridge until phase 4).
mod settings {
    pub use crate::settings_store::{get_settings, load_or_create_app_settings, update_settings};
    pub use danywhere_core::settings::*;
}

use crate::app_ports::AppSide;
pub use cli::CliArgs;
#[cfg(debug_assertions)]
use specta_typescript::{BigIntExportBehavior, Typescript};
use tauri_specta::{collect_commands, collect_events, Builder};
#[cfg(target_os = "linux")]
pub use utils::apply_handy_gdk_backend;
pub use utils::env_flag_enabled;
#[cfg(target_os = "linux")]
pub use utils::{disable_gamescope_wsi_layer, gamescope_wsi_disabled_by_handy};

use env_filter::Builder as EnvFilterBuilder;
use managers::audio::AudioRecordingManager;
use managers::history::HistoryManager;
use managers::model::ModelManager;
use managers::transcription::TranscriptionManager;
use managers::transcription_jobs::TranscriptionJobManager;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use tauri::image::Image;
pub use transcription_coordinator::TranscriptionCoordinator;

use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_log::{Builder as LogBuilder, RotationStrategy, Target, TargetKind};

use crate::settings::get_settings;

// Global atomic to store the file log level filter
// We use u8 to store the log::LevelFilter as a number
pub static FILE_LOG_LEVEL: AtomicU8 = AtomicU8::new(log::LevelFilter::Debug as u8);

/// When `true`, log records are also forwarded to the webview via the
/// `log://log` event for the debug panel's live log viewer. Gated on debug
/// mode — the live log viewer is its only consumer and only exists in debug
/// mode — so normal runs never broadcast log records (which can include file
/// paths or transcribed text) onto the frontend event bus. Synced at startup
/// and whenever debug mode is toggled (see `commands::app_settings::change_debug_mode_setting`).
pub static WEBVIEW_LOG_STREAMING: AtomicBool = AtomicBool::new(false);

fn level_filter_from_u8(value: u8) -> log::LevelFilter {
    match value {
        0 => log::LevelFilter::Off,
        1 => log::LevelFilter::Error,
        2 => log::LevelFilter::Warn,
        3 => log::LevelFilter::Info,
        4 => log::LevelFilter::Debug,
        5 => log::LevelFilter::Trace,
        _ => log::LevelFilter::Trace,
    }
}

fn build_console_filter() -> env_filter::Filter {
    let mut builder = EnvFilterBuilder::new();

    match std::env::var("RUST_LOG") {
        Ok(spec) if !spec.trim().is_empty() => {
            if let Err(err) = builder.try_parse(&spec) {
                log::warn!(
                    "Ignoring invalid RUST_LOG value '{}': {}. Falling back to info-level console logging",
                    spec,
                    err
                );
                builder.filter_level(log::LevelFilter::Info);
            }
        }
        _ => {
            builder.filter_level(log::LevelFilter::Info);
        }
    }

    builder.build()
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(main_window) = app.get_webview_window("main") {
        if let Err(e) = main_window.unminimize() {
            log::error!("Failed to unminimize webview window: {}", e);
        }
        if let Err(e) = main_window.show() {
            log::error!("Failed to show webview window: {}", e);
        }
        if let Err(e) = main_window.set_focus() {
            log::error!("Failed to focus webview window: {}", e);
        }
        #[cfg(target_os = "macos")]
        {
            if let Err(e) = app.set_activation_policy(tauri::ActivationPolicy::Regular) {
                log::error!("Failed to set activation policy to Regular: {}", e);
            }
        }
        return;
    }

    let webview_labels = app.webview_windows().keys().cloned().collect::<Vec<_>>();
    log::error!(
        "Main window not found. Webview labels: {:?}",
        webview_labels
    );
}

/// Choose the macOS activation policy the process *launches* with.
///
/// Must run between `build()` and `run()`: that is the only point where
/// `App::set_activation_policy` sets tao's initial policy, which
/// `applicationDidFinishLaunching` then applies directly. Calling the
/// `AppHandle` variant from `setup` (which Tauri runs on `RunEvent::Ready`,
/// i.e. after launch) is instead a runtime Regular → Accessory demotion of an
/// already-activated foreground app — the transition Apple documents as
/// unreliable, and what left a Dock icon behind for start-hidden and
/// login-item launches on macOS 26+ (#1787). Launching as Accessory avoids the
/// transition entirely; showing the window later promotes to Regular, which is
/// the supported direction.
///
/// Mirrors the show-window decision in `setup`: the app launches without a
/// Dock icon only when it will start hidden (setting or `--start-hidden`) AND a
/// tray icon is available (setting and not `--no-tray`). With no tray the Dock
/// icon stays as the only way back into the app (#903). Headless one-shot
/// runs are left alone.
#[cfg(target_os = "macos")]
fn apply_startup_activation_policy(app: &mut tauri::App, headless_mode: bool) {
    if headless_mode {
        return;
    }

    let cli_args = app.state::<CliArgs>().inner().clone();
    let settings = settings::get_settings(app.handle());

    let should_hide = settings.start_hidden || cli_args.start_hidden;
    let tray_available = settings.show_tray_icon && !cli_args.no_tray;

    if should_hide && tray_available {
        log::info!("Starting hidden with tray available: launching as Accessory (no Dock icon)");
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}

#[allow(unused_variables)]
fn should_force_show_permissions_window(app: &AppHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        let model_manager = app.state::<Arc<ModelManager>>();
        let has_downloaded_models = model_manager
            .get_available_models()
            .iter()
            .any(|model| model.is_downloaded);

        if !has_downloaded_models {
            return false;
        }

        let status = commands::audio::get_windows_microphone_permission_status();
        if status.supported && status.overall_access == commands::audio::PermissionAccess::Denied {
            log::info!(
                "Windows microphone permissions are denied; forcing main window visible for onboarding"
            );
            return true;
        }
    }

    false
}

fn initialize_core_logic(app_handle: &AppHandle) {
    // Note: Enigo (keyboard/mouse simulation) is NOT initialized here.
    // The frontend is responsible for calling the `initialize_enigo` command
    // after onboarding completes. This avoids triggering permission dialogs
    // on macOS before the user is ready.

    // Initialize the managers. The audio recorder receives the streaming router
    // explicitly, so always-on microphone startup can wire live-preview frames
    // even before Tauri state is populated. DanyWhere: the managers tell the
    // frontend what changed through the app's event sink.
    let events = app_events::sink(app_handle);
    let paths = app_handle.state::<app_paths::AppPaths>();
    let settings = app_managers::settings_file(app_handle);
    let model_manager = Arc::new(
        ModelManager::new(&paths, events.clone(), settings.clone())
            .expect("Failed to initialize model manager"),
    );
    // DanyWhere: the local post-processing model's helper and files
    // (`local_llm`); ends a server a crashed DanyWhere left running.
    local_llm::init(
        local_llm::Paths {
            helper: std::env::current_exe()
                .ok()
                .and_then(|exe| local_llm::helper_path(&exe)),
            models_dir: model_manager.models_dir().to_path_buf(),
        },
        &paths.log_dir().unwrap_or_else(|_| std::env::temp_dir()),
    );
    let transcription_manager = Arc::new(
        TranscriptionManager::new(
            model_manager.clone(),
            events.clone(),
            app_managers::transcription_host(app_handle, &paths),
        )
        .expect("Failed to initialize transcription manager"),
    );
    let recording_manager = Arc::new(
        AudioRecordingManager::new(
            &paths,
            transcription_manager.stream_router(),
            settings.clone(),
            events.clone(),
            app_managers::surface(app_handle),
        )
        .expect("Failed to initialize recording manager"),
    );
    let history_manager = Arc::new(
        HistoryManager::new(&paths, events.clone(), settings)
            .expect("Failed to initialize history manager"),
    );

    // Add managers to Tauri's managed state
    app_handle.manage(recording_manager.clone());
    app_handle.manage(model_manager.clone());
    app_handle.manage(transcription_manager.clone());
    app_handle.manage(history_manager.clone());
    app_handle.manage(tray::TrayState::new());
    app_handle.manage(TranscriptionJobManager::new(app_managers::job_host(
        app_handle,
        history_manager.clone(),
        transcription_manager.clone(),
        events,
    )));

    // Recordings from before Opus are converted once, in the background, and
    // the storage limit is applied to what they take afterwards.
    {
        let history_manager = history_manager.clone();
        std::thread::spawn(move || {
            if let Err(e) = history_manager.convert_wav_recordings() {
                log::warn!("Converting WAV recordings failed: {}", e);
            }
        });
    }

    // DanyWhere: without Accessibility, read in the background which apps can
    // tell their window title, so a dictation's capture finds it in a cache.
    window_capture::warm_up(&settings::get_settings(app_handle));

    // Note: Shortcuts are NOT initialized here.
    // The frontend is responsible for calling the `initialize_shortcuts` command
    // after permissions are confirmed (on macOS) or after onboarding completes.
    // This matches the pattern used for Enigo initialization.

    // Set up signal handlers for toggling transcription. On Linux, SIGUSR1 is
    // deliberately not handled — it belongs to WebKitGTK's garbage collector
    // (#1660) — see signal_handle.rs.
    #[cfg(unix)]
    signal_handle::setup_signal_handler(app_handle.clone());

    // The macOS activation policy for a start-hidden launch is applied before
    // the event loop runs (see `apply_startup_activation_policy`), not here:
    // by the time `setup` runs the app has already launched as a Regular
    // (Dock) app, and demoting it at runtime is unreliable (#1787).

    // Get the current theme to set the appropriate initial icon
    let initial_theme = tray::get_current_theme(app_handle);

    // Choose the appropriate initial icon based on theme
    let initial_icon_path =
        tray::get_icon_path(initial_theme, tray::TrayIconState::Idle, false, false);

    let mut tray_builder = TrayIconBuilder::new()
        .icon(Image::from_path(paths.resource(initial_icon_path).unwrap()).unwrap())
        .tooltip(tray::tray_tooltip())
        .icon_as_template(true);

    // Windows notification-area convention: left click opens the app, right click
    // shows the menu. Elsewhere (macOS menu bar, Linux) the menu stays on left click.
    #[cfg(target_os = "windows")]
    {
        tray_builder = tray_builder
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
                let opens_window = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if opens_window {
                    show_main_window(tray.app_handle());
                }
            });
    }
    #[cfg(not(target_os = "windows"))]
    {
        tray_builder = tray_builder.show_menu_on_left_click(true);
    }

    let tray = tray_builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "settings" => {
                show_main_window(app);
            }
            "secure_input_warning" => {
                // Full explanation lives in the settings-window banner
                show_main_window(app);
            }
            "notice" => {
                show_main_window(app);
            }
            "check_updates" => {
                let settings = settings::get_settings(app);
                if update_checks::effectively_enabled(&settings) {
                    show_main_window(app);
                    let _ = app.emit("check-for-updates", ());
                }
            }
            "copy_last_transcript" => {
                tray::copy_last_transcript(app);
            }
            "unload_model" => {
                let transcription_manager = app.state::<Arc<TranscriptionManager>>();
                if !transcription_manager.is_model_loaded() {
                    log::warn!("No model is currently loaded.");
                    return;
                }
                if let Err(e) = transcription_manager.ensure_model_unlocked() {
                    log::warn!("{}", e);
                    return;
                }
                transcription_manager.request_unload();
                log::info!("Model unloaded via tray.");
            }
            "cancel" => {
                use crate::app_ports::cancel::cancel_current_operation;

                // Use centralized cancellation that handles all operations
                cancel_current_operation(app);
            }
            "quit" => {
                app.exit(0);
            }
            id if id.starts_with("model_select:") => {
                let model_id = id.strip_prefix("model_select:").unwrap().to_string();
                let current_model = settings::get_settings(app).selected_model;
                if model_id == current_model {
                    return;
                }
                let app_clone = app.clone();
                std::thread::spawn(move || {
                    match commands::models::switch_active_model(&app_clone, &model_id) {
                        Ok(()) => {
                            log::info!("Model switched to {} via tray.", model_id);
                        }
                        Err(e) => {
                            log::error!("Failed to switch model via tray: {}", e);
                        }
                    }
                    tray::update_tray_menu(&app_clone);
                });
            }
            id if id.starts_with("language_select:") => {
                let language = id.strip_prefix("language_select:").unwrap().to_string();
                if let Err(e) = commands::transcription_settings::change_selected_language_setting(
                    app.clone(),
                    language.clone(),
                ) {
                    log::error!("Failed to switch language via tray: {}", e);
                    return;
                }
                log::info!("Language switched to {} via tray.", language);
                tray::rebuild_tray_menu(app);
            }
            id if id.starts_with(tray::WORD_LIST_SELECT_PREFIX) => {
                let list_id = id
                    .strip_prefix(tray::WORD_LIST_SELECT_PREFIX)
                    .filter(|list_id| !list_id.is_empty());
                if let Err(e) = word_lists::select_from_tray(&AppSide::of(app), list_id) {
                    log::error!("Failed to switch word list via tray: {}", e);
                }
                // Re-picking the checked item unchecks it natively; rebuild.
                tray::rebuild_tray_menu(app);
            }
            tray::PROFILE_AUTO_ID => {
                app_profiles::toggle_from_tray(&AppSide::of(app));
            }
            id if id.starts_with(tray::PROFILE_SELECT_PREFIX) => {
                let profile_id = id
                    .strip_prefix(tray::PROFILE_SELECT_PREFIX)
                    .unwrap_or_default();
                if let Err(e) = profiles::select_from_tray(&AppSide::of(app), profile_id) {
                    log::error!("Failed to switch profile via tray: {}", e);
                }
                // Re-picking the checked item unchecks it natively; rebuild.
                tray::rebuild_tray_menu(app);
            }
            _ => {}
        })
        .build(app_handle)
        .unwrap();
    app_handle.manage(tray);

    // Initialize tray menu with idle state
    tray::update_tray_menu(app_handle);

    // Apply show_tray_icon setting
    let settings = settings::get_settings(app_handle);
    if !settings.show_tray_icon {
        tray::set_tray_visibility(app_handle, false);
    }

    // Refresh tray menu when model state changes
    let app_handle_for_listener = app_handle.clone();
    app_handle.listen("model-state-changed", move |_| {
        tray::update_tray_menu(&app_handle_for_listener);
    });
    // A download or delete can change what the language submenu offers (the
    // language detector arriving makes Auto usable).
    for event in ["model-download-complete", "model-deleted"] {
        let app_handle_for_listener = app_handle.clone();
        app_handle.listen(event, move |_| {
            tray::update_tray_menu(&app_handle_for_listener);
        });
    }

    // Apply the autostart preference (SMAppService login item on macOS 13+,
    // tauri-plugin-autostart elsewhere)
    autostart::apply_autostart(app_handle, settings.autostart_enabled);

    // Create the recording overlay window (hidden by default)
    overlay::create_recording_overlay(app_handle);
}

/// Convert an unexpected panic on the headless worker into a normal CLI
/// failure. Without this guard the Tauri event loop remains alive after the
/// worker exits, leaving `--transcribe-file` hung indefinitely.
fn run_headless_guarded<F>(operation: F) -> i32
where
    F: FnOnce() -> i32,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)) {
        Ok(code) => code,
        Err(payload) => {
            let message = if let Some(message) = payload.downcast_ref::<&str>() {
                (*message).to_string()
            } else if let Some(message) = payload.downcast_ref::<String>() {
                message.clone()
            } else {
                "unknown panic".to_string()
            };
            eprintln!("error: headless transcription panicked: {message}");
            1
        }
    }
}

#[cfg(test)]
mod headless_guard_tests {
    use super::run_headless_guarded;

    #[test]
    fn preserves_normal_exit_codes() {
        assert_eq!(run_headless_guarded(|| 2), 2);
    }

    #[test]
    fn converts_worker_panics_to_runtime_failures() {
        assert_eq!(run_headless_guarded(|| panic!("simulated failure")), 1);
    }
}

#[cfg(test)]
mod package_metadata_tests {
    /// The Linux .deb takes its `Maintainer` field from the crate's authors,
    /// so whoever is named there gets the questions about DanyWhere's
    /// packages; Handy's developers must not.
    #[test]
    fn the_packages_name_only_danywheres_maintainer() {
        assert_eq!(env!("CARGO_PKG_AUTHORS"), "yaccob");
    }
}

/// Headless one-shot transcription for the `--transcribe-file` / `--list-devices`
/// path. Drives the same `TranscriptionManager::transcribe` the app uses; no
/// mic, no VAD, no download. Returns a process exit code (0 ok, 1 runtime
/// failure, 2 bad input/usage).
fn run_headless_transcription(app: &AppHandle, args: &CliArgs) -> i32 {
    use std::time::Instant;

    // --list-devices: print registered compute devices (with indices) and exit.
    // Useful on multi-GPU machines to discover the index for --device-index.
    if args.list_devices {
        let tm = app.state::<Arc<TranscriptionManager>>();
        let devices = match crate::managers::transcription::describe_compute_devices(&tm) {
            Ok(devices) => devices,
            Err(e) => {
                eprintln!("error: {}", e);
                return 1;
            }
        };
        if devices.is_empty() {
            println!("No transcribe-cpp compute devices registered.");
        } else {
            println!("transcribe-cpp compute devices:");
            for d in &devices {
                println!("  {}", d);
            }
        }
        if args.transcribe_file.is_none() {
            return 0;
        }
    }

    // --list-models: print the model registry (catalog + on-disk + custom) with
    // their ids — the same ids `--model` accepts — then exit. `--json` emits the
    // full ModelInfo array for scripting.
    if args.list_models {
        let model_manager = app.state::<Arc<ModelManager>>();
        let models = model_manager.get_available_models();
        if args.json {
            match serde_json::to_string_pretty(&models) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("error: failed to serialize models: {}", e);
                    return 1;
                }
            }
        } else if models.is_empty() {
            println!("No models available.");
        } else {
            println!("Available models (✓ = installed):");
            let width = models.iter().map(|m| m.id.len()).max().unwrap_or(0);
            for m in &models {
                let mark = if m.is_downloaded { "✓" } else { " " };
                let rec = if m.is_recommended {
                    "  [recommended]"
                } else {
                    ""
                };
                println!(
                    "  {}  {:<width$}  {}{}",
                    mark,
                    m.id,
                    m.name,
                    rec,
                    width = width
                );
            }
        }
        if args.transcribe_file.is_none() {
            return 0;
        }
    }

    let Some(wav) = args.transcribe_file.clone() else {
        return 0;
    };

    // read_wav_samples reads 16-bit int samples and does no validation; the app
    // only ever saves 16 kHz mono 16-bit PCM, so reject anything else rather than
    // transcribe garbage / mis-time / mis-decode.
    match hound::WavReader::open(&wav) {
        Ok(reader) => {
            let spec = reader.spec();
            if spec.sample_rate != 16_000
                || spec.channels != 1
                || spec.bits_per_sample != 16
                || spec.sample_format != hound::SampleFormat::Int
            {
                eprintln!(
                    "error: expected 16 kHz mono 16-bit PCM WAV, got {} Hz / {} ch / {}-bit {:?}",
                    spec.sample_rate, spec.channels, spec.bits_per_sample, spec.sample_format
                );
                return 2;
            }
        }
        Err(e) => {
            eprintln!("error: cannot open {}: {}", wav.display(), e);
            return 2;
        }
    }

    let samples = match crate::audio_toolkit::read_wav_samples(&wav) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read {}: {}", wav.display(), e);
            return 2;
        }
    };
    let audio_secs = samples.len() as f64 / 16_000.0;

    let tm = app.state::<Arc<TranscriptionManager>>();

    let model_id = args
        .model
        .clone()
        .unwrap_or_else(|| get_settings(app).selected_model);
    if model_id.is_empty() {
        eprintln!("error: no model selected (pass --model or pick one in the app)");
        return 2;
    }

    // --device-index hard-selects a compute device by its --list-devices registry
    // index (transcribe-cpp / whisper-family models only; not persisted). Omit it
    // to use the persisted accelerator setting.
    let device_index = args.device_index;
    let requested_device = match device_index {
        Some(idx) => format!("index {}", idx),
        None => "settings".to_string(),
    };

    // Cold load (timed).
    let load_start = Instant::now();
    if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
        eprintln!("error: load_model('{}') failed: {}", model_id, e);
        return 1;
    }
    let load_ms = load_start.elapsed().as_millis() as u64;
    let bound_backend = tm.current_backend();

    let runs = args.repeat.unwrap_or(1).max(1);
    let mut times_ms: Vec<u64> = Vec::new();
    let mut text = String::new();
    for i in 0..runs {
        // If the model's unload-timeout is "Immediately", transcribe() unloads
        // the engine after each run; reload (untimed) so repeats keep working
        // and the inference timing below stays clean.
        if !tm.is_model_loaded() {
            if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
                eprintln!("error: reload before run {} failed: {}", i + 1, e);
                return 1;
            }
        }
        let t = Instant::now();
        // The stored settings: no dictation runs in a headless run.
        match tm.transcribe(samples.clone(), &settings::get_settings(app)) {
            Ok(out) => text = out,
            Err(e) => {
                eprintln!("error: transcribe failed: {}", e);
                return 1;
            }
        }
        times_ms.push(t.elapsed().as_millis() as u64);
    }
    let best_ms = times_ms.iter().copied().min().unwrap_or(0);
    let rtf = if best_ms > 0 {
        audio_secs / (best_ms as f64 / 1000.0)
    } else {
        0.0
    };

    if args.json {
        println!(
            "{}",
            serde_json::json!({
                "model": model_id,
                "requested_device": requested_device,
                "bound_backend": bound_backend,
                "audio_secs": audio_secs,
                "load_ms": load_ms,
                "transcribe_ms": times_ms,
                "best_ms": best_ms,
                "rtf": rtf,
                "text": text,
            })
        );
    } else {
        println!(
            "model={} device={} backend={} audio={:.2}s load={}ms best={}ms rtf={:.2}x",
            model_id,
            requested_device,
            bound_backend.as_deref().unwrap_or("?"),
            audio_secs,
            load_ms,
            best_ms,
            rtf,
        );
        println!("text: {}", text);
    }
    0
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run(cli_args: CliArgs) {
    // Avoid ggml-metal residency-set teardown assertions when a native engine
    // outlives the Tauri shutdown sequence (#1902). This must happen before
    // transcribe-cpp initializes its Metal device. Advanced users can restore
    // upstream residency behavior with DANYWHERE_METAL_RESIDENCY=1.
    #[cfg(target_os = "macos")]
    if utils::env_var("DANYWHERE_METAL_RESIDENCY").as_deref() == Some("1") {
        // ggml treats GGML_METAL_NO_RESIDENCY as presence-based, so remove an
        // inherited value as well when explicitly opting back in.
        std::env::remove_var("GGML_METAL_NO_RESIDENCY");
    } else {
        std::env::set_var("GGML_METAL_NO_RESIDENCY", "1");
    }

    // Pin glibc's dynamic mmap threshold before the first large allocation,
    // so per-dictation transient buffers are returned to the OS on free
    // instead of accumulating in malloc arenas (#1792). No-op off Linux/glibc.
    memory::init_allocator();

    // Detect portable mode before anything else
    portable::init();

    // Hand the core's async runtime (`runtime`) to Tauri, so that Tauri and
    // the core run on one runtime, as when both used Tauri's. `set` panics
    // once Tauri has built its own, so it comes before anything of Tauri's;
    // and after the environment set above, so that no runtime thread runs
    // while it is changed. Building the runtime here, before the log plugin
    // exists, also keeps its Trace logs from reaching the webview target
    // mid-build, which deadlocked a start with `--debug`.
    tauri::async_runtime::set(runtime::handle());

    // The system's locale and languages, the platform, the on-device
    // post-processing offered here and the app's version, for the settings'
    // defaults and migrations, before anything reads the settings.
    settings::set_system_facts(settings_store::system_facts_here());
    // Whether a model of DanyWhere's own is on this computer, for the
    // post-processing's readiness (the core names no engine; strand W4c).
    post_process_setup::set_local_model_check(app_setup_probe::local_model_check());

    // Parse console logging directives from RUST_LOG, falling back to info-level logging
    // when the variable is unset
    let console_filter = build_console_filter();

    let specta_builder = Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::shortcuts::change_binding,
            commands::shortcuts::reset_binding,
            commands::shortcuts::change_hold_threshold_ms_setting,
            commands::sound::change_audio_feedback_setting,
            commands::sound::change_audio_feedback_volume_setting,
            commands::sound::change_sound_theme_setting,
            commands::app_settings::change_theme_setting,
            commands::app_settings::change_start_hidden_setting,
            commands::app_settings::change_autostart_setting,
            commands::transcription_settings::change_translate_to_english_setting,
            commands::transcription_settings::change_selected_language_setting,
            commands::transcription_settings::change_spoken_languages_setting,
            commands::app_settings::change_overlay_position_setting,
            commands::app_settings::change_overlay_style_setting,
            commands::app_settings::change_debug_mode_setting,
            commands::transcription_settings::change_extra_recording_buffer_setting,
            commands::transcription_settings::change_language_detection_setting,
            commands::transcription_settings::change_language_detection_window_setting,
            commands::text_output::change_paste_delay_ms_setting,
            commands::text_output::change_clipboard_notice_ms_setting,
            commands::sound::change_done_sound_setting,
            commands::post_processing::change_post_process_timeout_setting,
            commands::post_processing::change_model_list_timeout_setting,
            // DanyWhere: the height of History's text boxes.
            commands::history_view::change_history_box_height_setting,
            commands::text_output::change_dictation_key_inserts_setting,
            commands::text_output::get_end_key_insertions,
            commands::text_output::change_dictation_service_when_idle_setting,
            commands::text_output::change_paste_delay_after_ms_setting,
            commands::text_output::change_reliable_paste_setting,
            commands::text_output::change_paste_method_setting,
            commands::text_output::get_available_typing_tools,
            commands::text_output::change_typing_tool_setting,
            commands::text_output::change_external_script_path_setting,
            commands::text_output::change_clipboard_handling_setting,
            commands::text_output::change_auto_submit_setting,
            commands::text_output::change_auto_submit_key_setting,
            commands::post_process_mode::change_post_process_mode_setting,
            commands::app_settings::change_experimental_enabled_setting,
            commands::post_process_settings::change_post_process_base_url_setting,
            commands::post_process_settings::change_post_process_api_format_setting,
            commands::post_process_settings::change_post_process_api_key_setting,
            commands::post_process_settings::change_post_process_model_setting,
            commands::post_process_settings::set_post_process_provider,
            commands::post_process_settings::fetch_post_process_models,
            commands::post_processing::get_post_process_effort_options,
            commands::post_processing::change_post_process_effort_setting,
            commands::post_process_setup::get_post_process_setup_status,
            commands::post_process_setup::set_post_process_setup_answers,
            commands::post_process_setup::apply_post_process_choice,
            commands::post_process_setup::check_post_process_key,
            commands::post_process_setup::run_post_process_sample,
            commands::post_process_setup::start_post_process_sign_in,
            commands::post_process_setup::reopen_post_process_sign_in,
            commands::post_process_setup::cancel_post_process_sign_in,
            commands::post_process_setup::disconnect_post_process_sign_in,
            commands::post_process_setup::refresh_openrouter_connection,
            commands::system::get_system_memory_bytes,
            commands::post_process_settings::add_post_process_prompt,
            commands::post_process_settings::update_post_process_prompt,
            commands::post_process_settings::delete_post_process_prompt,
            commands::post_process_settings::set_post_process_selected_prompt,
            commands::post_processing::change_post_process_prompt_order_setting,
            commands::post_processing::profiles_using_prompt,
            commands::transcription_settings::update_custom_words,
            commands::word_lists::add_word_list,
            commands::word_lists::rename_word_list,
            commands::word_lists::set_word_list_words,
            commands::word_lists::delete_word_list,
            commands::word_lists::set_active_word_list,
            commands::word_lists::update_profile_words,
            commands::profiles::switch_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::create_profile,
            commands::profiles::rename_profile,
            commands::profiles::delete_profile,
            commands::profile_values::get_profile_fields,
            commands::profile_values::set_profile_value,
            commands::profile_values::hold_profile_value,
            commands::profile_values::reset_profile_values,
            commands::profile_values::reset_whole_profile,
            commands::profile_values::use_profile_value_as_default,
            commands::profile_values::set_profile_entry,
            commands::profile_values::remove_profile_entry,
            commands::profile_values::reset_profile_entry,
            commands::profiles::profile_export_needs_password,
            commands::profiles::export_profile,
            commands::profiles::inspect_profile_import,
            commands::profiles::import_profile,
            commands::profiles::set_profile_apps,
            commands::profiles::set_profile_auto_by_app,
            commands::profiles::list_applications,
            commands::key_lists::change_end_keys_setting,
            commands::key_lists::change_start_keys_setting,
            commands::key_lists::change_hold_keys_setting,
            commands::key_lists::change_instruction_keys_setting,
            commands::shortcuts::suspend_all_bindings,
            commands::shortcuts::resume_all_bindings,
            commands::sound::change_mute_while_recording_setting,
            commands::text_output::change_append_trailing_space_setting,
            commands::append_text::append_key_options,
            commands::append_text::split_append_text,
            commands::append_text::compose_append_text,
            commands::transcription_settings::change_lazy_stream_close_setting,
            commands::transcription_settings::change_vad_enabled_setting,
            commands::transcription_settings::change_long_form_chunking_setting,
            commands::transcription_settings::change_vad_backend_setting,
            commands::transcription_settings::change_filler_word_removal_enabled_setting,
            commands::transcription_settings::change_word_list_llm_check_setting,
            commands::transcription_settings::change_chinese_script_setting,
            commands::app_settings::change_app_language_setting,
            commands::app_settings::change_update_checks_setting,
            commands::app_settings::change_show_whats_new_on_update_setting,
            commands::app_settings::change_whats_new_last_seen_version_setting,
            commands::shortcuts::change_keyboard_implementation_setting,
            commands::shortcuts::get_keyboard_implementation,
            commands::app_settings::change_show_tray_icon_setting,
            commands::transcription_settings::change_transcribe_accelerator_setting,
            commands::transcription_settings::change_transcribe_gpu_device,
            commands::transcription_settings::get_available_accelerators,
            commands::shortcuts::start_handy_keys_recording,
            commands::shortcuts::stop_handy_keys_recording,
            commands::system::get_secure_input_status,
            commands::system::run_keyboard_diagnostic,
            commands::app_settings::trigger_update_check,
            commands::app_settings::show_main_window_command,
            commands::cancel_operation,
            commands::is_portable,
            commands::is_update_checks_locked,
            commands::get_app_dir_path,
            commands::get_app_settings,
            commands::get_default_settings,
            commands::get_log_dir_path,
            commands::set_log_level,
            commands::open_recordings_folder,
            commands::open_log_dir,
            commands::open_app_data_dir,
            commands::check_apple_intelligence_available,
            commands::initialize_enigo,
            commands::initialize_shortcuts,
            commands::skip_accessibility_permission,
            commands::reset_macos_permission,
            commands::complete_onboarding,
            // DanyWhere: the input method (input_method).
            commands::input_method::get_input_method_status,
            commands::input_method::set_up_input_method,
            commands::input_method::set_input_method_guide_seen,
            commands::models::get_available_models,
            commands::models::get_model_info,
            commands::models::download_model,
            commands::local_llm::get_local_model_status,
            commands::local_llm::download_local_model,
            commands::local_llm::cancel_local_model_download,
            commands::local_llm::delete_local_model,
            commands::models::download_language_detector,
            commands::models::is_language_detector_downloaded,
            commands::models::delete_model,
            commands::models::get_retired_models,
            commands::models::delete_retired_model,
            commands::models::cancel_download,
            commands::models::set_active_model,
            commands::models::get_current_model,
            commands::models::get_transcription_model_status,
            commands::models::is_model_loading,
            commands::models::rescan_local_models,
            commands::audio::update_microphone_mode,
            commands::audio::get_microphone_mode,
            commands::audio::get_windows_microphone_permission_status,
            commands::audio::open_microphone_privacy_settings,
            commands::audio::get_available_microphones,
            commands::audio::set_selected_microphone,
            commands::audio::get_selected_microphone,
            commands::audio::get_available_output_devices,
            commands::audio::set_selected_output_device,
            commands::audio::get_selected_output_device,
            commands::audio::play_test_sound,
            commands::audio::check_custom_sounds,
            commands::audio::set_clamshell_microphone,
            commands::audio::get_clamshell_microphone,
            commands::audio::is_recording,
            commands::audio::get_microphone_channels,
            commands::audio::set_selected_channel,
            commands::audio::change_airpods_mode_setting,
            commands::transcription::set_model_unload_timeout,
            commands::transcription::get_model_load_status,
            commands::transcription::get_language_status,
            commands::transcription::unload_model_manually,
            commands::history::get_history_entries,
            commands::history::toggle_history_entry_saved,
            commands::history::get_audio_file_path,
            commands::history::delete_history_entry,
            commands::history::retry_history_entry_transcription,
            commands::history::reprocess_history_entry,
            commands::field_dictation::dictate_into_field,
            commands::field_dictation::stop_field_dictation,
            commands::field_dictation::release_field_dictation,
            // DanyWhere: versions of History entries.
            commands::history_view::save_history_version,
            commands::history_view::delete_history_version,
            commands::history_view::move_history_version,
            commands::history_view::set_dictation_context_settings,
            commands::history_view::get_history_entries_in_window,
            commands::history_view::get_history_entries_by_ids,
            commands::history_view::search_history_entries,
            commands::history_view::history_entry_matches_search,
            commands::system::get_window_title_access,
            commands::system::request_window_title_access,
            commands::history::cancel_history_entry_transcription,
            commands::history::transcribe_file,
            commands::history::update_history_limit,
            commands::history::update_recording_retention_period,
            commands::history::get_recording_playback_path,
            commands::history::get_recording_storage_usage,
            commands::history::update_recording_storage_limit,
            commands::system::is_laptop,
            commands::notices::get_active_notices,
            commands::notices::dismiss_notice,
            commands::notices::dismiss_overlay_notice,
            commands::post_processing::check_prompts_for_old_parts,
            commands::user_files::get_user_theme,
            commands::user_files::open_theme_file,
            commands::user_files::open_sound_file,
            // DanyWhere: the About page's open-source licenses.
            commands::app_settings::open_license_notices,
        ])
        .events(collect_events![
            app_events::HistoryUpdatePayload,
            app_events::TranscriptionJob,
            app_events::FieldDictation,
            app_events::StreamTextEvent,
            app_events::StreamPhaseEvent,
            app_events::RecordingStateEvent,
            app_events::TranscriptionCompleteEvent,
            app_events::NoticesChanged,
            app_events::PostProcessSignInFinished,
        ]);

    #[cfg(debug_assertions)] // <- Only export on non-release builds
    specta_builder
        .export(
            Typescript::default().bigint(BigIntExportBehavior::Number),
            "../src/bindings.ts",
        )
        .expect("Failed to export typescript bindings");

    let invoke_handler = specta_builder.invoke_handler();

    // The headless path must run as its own instance (see the single-instance
    // note below), not forward to an already-running app.
    let headless_mode =
        cli_args.transcribe_file.is_some() || cli_args.list_devices || cli_args.list_models;

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // DanyWhere: the app's folders, resolved once before every other
        // plugin sets up (`app_paths`, `portable::app_paths_plugin`).
        .plugin(portable::app_paths_plugin())
        .plugin(tauri_plugin_dialog::init())
        // DanyWhere: renames an old handy.log before the log plugin opens
        // the file (`log_file`).
        .plugin(log_file::adopt_legacy_log_plugin())
        .plugin(
            LogBuilder::new()
                .level(log::LevelFilter::Trace) // Set to most verbose level globally
                .max_file_size(500_000)
                .rotation_strategy(RotationStrategy::KeepOne)
                .clear_targets()
                .targets([
                    // Console output respects RUST_LOG environment variable. In
                    // headless mode (--transcribe-file/--list-devices/--list-models)
                    // stdout carries only the result (JSON or plain), so send console
                    // logs to stderr instead to keep stdout clean for CI parsing.
                    Target::new(if headless_mode {
                        TargetKind::Stderr
                    } else {
                        TargetKind::Stdout
                    })
                    .filter({
                        let console_filter = console_filter.clone();
                        move |metadata| console_filter.enabled(metadata)
                    }),
                    // File logs respect the user's settings (stored in FILE_LOG_LEVEL atomic)
                    Target::new(if let Some(data_dir) = portable::data_dir() {
                        TargetKind::Folder {
                            path: data_dir.join("logs"),
                            file_name: Some(log_file::LOG_FILE_NAME.into()),
                        }
                    } else {
                        TargetKind::LogDir {
                            file_name: Some(log_file::LOG_FILE_NAME.into()),
                        }
                    })
                    .filter(|metadata| {
                        let file_level = FILE_LOG_LEVEL.load(Ordering::Relaxed);
                        metadata.level() <= level_filter_from_u8(file_level)
                    }),
                    // Stream logs to the webview (via the `log://log` event) so the
                    // debug panel's live log viewer can show them in real time. Only
                    // active while debug mode is on (its sole consumer), and shares the
                    // file log level so the "Log Level" setting controls verbosity.
                    Target::new(TargetKind::Webview).filter(|metadata| {
                        WEBVIEW_LOG_STREAMING.load(Ordering::Relaxed)
                            && metadata.level()
                                <= level_filter_from_u8(FILE_LOG_LEVEL.load(Ordering::Relaxed))
                    }),
                ])
                .build(),
        );

    #[cfg(target_os = "macos")]
    {
        builder = builder.plugin(tauri_nspanel::init());
    }

    // Single-instance forwards CLI args to an already-running Handy and exits.
    // That would make the headless path
    // (--transcribe-file/--list-devices/--list-models) a silent no-op whenever the
    // app is already open, so skip it in headless mode and run a standalone
    // instance instead.
    if !headless_mode {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--toggle-transcription") {
                signal_handle::send_transcription_input(app, false, "CLI");
            } else if args.iter().any(|a| a == "--toggle-post-process") {
                signal_handle::send_transcription_input(app, true, "CLI");
            } else if args.iter().any(|a| a == "--cancel") {
                crate::app_ports::cancel::cancel_current_operation(app);
            } else {
                // A second process was launched without remote-control flags
                // (e.g. the binary run from a shell). On macOS, relaunching the
                // bundle from Spotlight/Finder/Dock does not start a process —
                // it arrives as RunEvent::Reopen below — but treat this the
                // same way: raise the window and recreate a possibly vanished
                // tray icon (#1948).
                #[cfg(target_os = "macos")]
                tray::recreate_tray_icon(app);
                show_main_window(app);
            }
        }));
    }

    #[allow(unused_mut)]
    let mut app = builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_os::init())
        .plugin(app_ports::system_languages::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .manage(cli_args.clone())
        .manage(notices::NoticeStore::default())
        // DanyWhere: the profile of the dictation in progress, for the
        // app's edges of a dictation (`app_profiles::CurrentDictation`).
        .manage(app_profiles::CurrentDictation::default())
        .manage(danywhere_core::dictation_state::DictationState::default())
        .setup(move |app| {
            #[cfg(target_os = "windows")]
            log::info!(
                "Vulkan layer policy: VK_LOADER_LAYERS_DISABLE={:?}, DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS={}",
                std::env::var_os("VK_LOADER_LAYERS_DISABLE"),
                utils::env_flag_enabled("DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS"),
            );
            #[cfg(target_os = "linux")]
            log::info!(
                "GTK backend: GDK_BACKEND={:?}, DANYWHERE_GDK_BACKEND={:?} (set from: {})",
                std::env::var_os("GDK_BACKEND"),
                danywhere_core::env_vars::env_var_os("DANYWHERE_GDK_BACKEND"),
                utils::gdk_backend_set_by(),
            );
            #[cfg(target_os = "linux")]
            log::info!(
                "Gamescope WSI layer policy: DISABLE_GAMESCOPE_WSI={:?} (set by Handy: {})",
                std::env::var_os("DISABLE_GAMESCOPE_WSI"),
                utils::gamescope_wsi_disabled_by_handy(),
            );
            system_languages::log_system_languages();
            log_file::log_adoption();

            specta_builder.mount_events(app);

            // Headless one-shot path (`--transcribe-file` / `--list-devices` /
            // `--list-models`): initialize only what transcription needs — the
            // store/paths plugins, the model + transcription managers, and the
            // transcribe-cpp backend + accelerator settings — then run on a worker
            // thread and exit. Deliberately skips the window, tray, overlay, audio
            // recorder (so it never opens the mic, even with always_on_microphone),
            // signal handlers, and autostart that initialize_core_logic sets up.
            if headless_mode {
                let app_handle = app.handle().clone();
                let events = app_events::sink(&app_handle);
                let paths = app_handle.state::<app_paths::AppPaths>();
                let model_manager = Arc::new(
                    ModelManager::new(
                        &paths,
                        events.clone(),
                        app_managers::settings_file(&app_handle),
                    )
                    .expect("Failed to initialize model manager"),
                );
                let transcription_manager = Arc::new(
                    TranscriptionManager::new(
                        model_manager.clone(),
                        events,
                        app_managers::transcription_host(&app_handle, &paths),
                    )
                    .expect("Failed to initialize transcription manager"),
                );
                managers::transcription::report_compute_devices(&transcription_manager);
                app_handle.manage(model_manager);
                app_handle.manage(transcription_manager);

                let handle = app_handle.clone();
                let args = cli_args.clone();
                std::thread::spawn(move || {
                    let code = run_headless_guarded(|| run_headless_transcription(&handle, &args));
                    // Drop the loaded engine before exit so its transcription
                    // worker is told to shut down cleanly.
                    if let Some(tm) = handle.try_state::<Arc<TranscriptionManager>>() {
                        let _ = tm.unload_model();
                    }
                    // process::exit (not app.exit, which exits 0 regardless) so the
                    // exit code propagates to the shell for CI gating. Flush first
                    // since process::exit runs no destructors / buffer flushes.
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    let _ = std::io::stderr().flush();
                    std::process::exit(code);
                });
                return Ok(());
            }

            // DanyWhere: the user's theme file, written if it is missing before
            // the first window loads it (theme_file.rs).
            theme_file::init(app.handle());
            // DanyWhere: the user's sound file, written if it is missing
            // (sound_file.rs).
            sound_file::init(&app.state::<app_paths::AppPaths>());

            // Create main window programmatically so we can set data_directory
            // for portable mode (redirects WebView2 cache to portable Data dir)
            let mut win_builder =
                tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("/".into()))
                    .title(variant::main_window_title(&app.package_info().name))
                    .inner_size(
                        app_ports::main_window::MAIN_WINDOW_SIZE.0,
                        app_ports::main_window::MAIN_WINDOW_SIZE.1,
                    )
                    .min_inner_size(
                        app_ports::main_window::MAIN_WINDOW_SIZE.0,
                        app_ports::main_window::MAIN_WINDOW_SIZE.1,
                    )
                    .resizable(true)
                    .maximizable(true)
                    .visible(false);

            if let Some(data_dir) = portable::data_dir() {
                win_builder = win_builder.data_directory(data_dir.join("webview"));
            }

            // Only used on macOS (to size it) and Windows (to disable WebView2
            // browser accelerators).
            #[cfg_attr(
                not(any(target_os = "macos", target_os = "windows")),
                allow(unused_variables)
            )]
            let main_window = win_builder.build()?;

            // macOS draws the title bar inside the inner size; grow the window to fit it.
            #[cfg(target_os = "macos")]
            {
                let bar = app_ports::main_window::measure_title_bar(&main_window);
                if bar > 0.0 {
                    let (width, height) = app_ports::main_window::MAIN_WINDOW_SIZE;
                    let size = tauri::LogicalSize::new(width, height + bar);
                    let _ = main_window.set_min_size(Some(size));
                    let _ = main_window.set_size(size);
                    let _ = main_window.center();
                }
            }

            // Disable WebView2 browser accelerators (F5, F6, Ctrl+F, F12, ...).
            // A settings window has no use for them, and pressing F6 while
            // recording a shortcut was reported to turn the whole window white
            // (cjpais/Handy#1940), likely by triggering WebView2 focus cycling.
            // DevTools stays enabled; only the F12 accelerator is lost.
            #[cfg(target_os = "windows")]
            {
                let _ = main_window.with_webview(|webview| unsafe {
                    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                    use windows::core::Interface;

                    let result = webview
                        .controller()
                        .CoreWebView2()
                        .and_then(|core| core.Settings())
                        .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                        .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false));

                    if let Err(error) = result {
                        log::warn!("Failed to disable WebView2 browser accelerators: {error}");
                    }
                });
            }

            let mut settings = get_settings(app.handle());

            // Apply the persisted appearance theme to the native title bar before
            // the window is shown, so it matches the in-app palette without a flash
            // of the wrong theme. See `apply_window_theme` for what this does per
            // platform.
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            shortcut::apply_window_theme(app.handle(), settings.theme);

            // CLI --debug flag overrides debug_mode and log level (runtime-only, not persisted)
            if cli_args.debug {
                settings.debug_mode = true;
                settings.log_level = settings::LogLevel::Trace;
            }

            let tauri_log_level = log_file::plugin_level(settings.log_level);
            let file_log_level: log::Level = tauri_log_level.into();
            // Store the file log level in the atomic for the filter to use
            FILE_LOG_LEVEL.store(file_log_level.to_level_filter() as u8, Ordering::Relaxed);
            // Only forward logs to the webview while debug mode is on (the live log
            // viewer is the sole consumer and only exists in debug mode). This also
            // honors the runtime `--debug` override applied to `settings` above.
            // The async runtime was built at the start of `run`: its Trace logs
            // would otherwise re-enter spawn() mid-init and deadlock.
            WEBVIEW_LOG_STREAMING.store(settings.debug_mode, Ordering::Relaxed);
            let app_handle = app.handle().clone();
            app.manage(coordinator_effects::app_coordinator(app_handle.clone()));
            // DanyWhere: the browser sign-in in progress, and ChatGPT's
            // session for the requests through its plan.
            app.manage(post_process_signin::commands::SignIns::default());
            app.manage(post_process_signin::commands::SignInApp(
                std::sync::Arc::new(app_ports::AppSide::of(&app_handle)),
            ));
            post_process_signin::session::install(
                std::sync::Arc::new(post_process_signin::commands::AppSessionStore::new(
                    app_handle.clone(),
                )),
                post_process_signin::chatgpt::TOKEN.to_string(),
            );
            // DanyWhere: OpenRouter's tier asked again by itself, in a thread
            // of its own, first shortly after the start.
            post_process_signin::openrouter_tier::start(app_handle.clone());

            initialize_core_logic(&app_handle);

            // Secure Input monitor (macOS): detects stuck secure input that
            // silently blocks keyed shortcuts, warns the user, and activates
            // the Carbon fallback. See secure_input.rs and issue #1578.
            app_ports::secure_input::init(&app_handle);

            // DanyWhere: "Insert Last Dictation", a macOS service that inserts
            // the last dictation without Accessibility (insert_service.rs).
            insert_service::register(app_ports::platform::host(&app_handle));
            insert_service::sync_dictation_service_shortcuts(&app_ports::AppSide::of(&app_handle));

            // DanyWhere: an input method of DanyWhere's own, macOS's way of
            // inserting once its source is added (input_method/platform).
            #[cfg(target_os = "macos")]
            input_method::platform::start(
                &app_ports::platform::host(&app_handle),
                &app_handle.state::<app_paths::AppPaths>(),
            );

            // Populate the overlay-enabled cache from initial settings so the
            // audio path (overlay::emit_levels, called ~24 Hz during recording)
            // can do a single atomic load instead of reading the Tauri store.
            // Kept in sync by commands::app_settings::change_overlay_style_setting.
            overlay::update_overlay_enabled_cache(
                settings.overlay_style != settings::OverlayStyle::None,
            );

            // Pre-warm GPU/accelerator enumeration on a background thread. The first
            // device listing opens the GPU, which on macOS loads ggml's Metal library
            // and compiles it when the system shader cache does not have it yet, so it
            // stays off the startup path. get_available_accelerators then enumerates
            // ORT execution providers and transcribe-cpp compute devices; without this
            // the cost is paid synchronously when the user first opens Advanced
            // settings, freezing the UI. The device list is kept by the
            // transcription engine and refreshed by every worker it starts that may
            // use the GPU (CPU-only workers can't see it).
            let devices_app_handle = app_handle.clone();
            std::thread::spawn(move || {
                let tm = devices_app_handle.state::<Arc<TranscriptionManager>>();
                crate::managers::transcription::report_compute_devices(&tm);
                let _ = crate::managers::transcription::get_available_accelerators(&tm);
            });

            // Hide tray icon if --no-tray was passed
            if cli_args.no_tray {
                tray::set_tray_visibility(&app_handle, false);
            }

            // Show main window only if not starting hidden.
            // CLI --start-hidden flag overrides the setting.
            // But if permission onboarding is required, always show the window.
            let should_hide = settings.start_hidden || cli_args.start_hidden;
            let should_force_show = should_force_show_permissions_window(&app_handle);

            // If start_hidden but tray is disabled, we must show the window
            // anyway. Without a tray icon, the dock is the only way back in.
            // Keep in sync with `apply_startup_activation_policy` (macOS).
            let tray_available = settings.show_tray_icon && !cli_args.no_tray;
            if should_force_show || !should_hide || !tray_available {
                show_main_window(&app_handle);
            }

            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _res = window.hide();

                #[cfg(target_os = "macos")]
                {
                    let settings = get_settings(window.app_handle());
                    let tray_visible =
                        settings.show_tray_icon && !window.app_handle().state::<CliArgs>().no_tray;
                    if tray_visible {
                        // Tray is available: hide the dock icon, app lives in the tray
                        let res = window
                            .app_handle()
                            .set_activation_policy(tauri::ActivationPolicy::Accessory);
                        if let Err(e) = res {
                            log::error!("Failed to set activation policy: {}", e);
                        }
                    }
                    // No tray: keep the dock icon visible so the user can reopen
                }
            }
            tauri::WindowEvent::ThemeChanged(theme) => {
                log::info!("Theme changed to: {:?}", theme);
                // Re-apply the current tray state with the new theme's icon set
                tray::refresh_tray_icon(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(invoke_handler)
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // Must sit between build() and run(): see the doc comment.
    #[cfg(target_os = "macos")]
    apply_startup_activation_policy(&mut app, headless_mode);

    // `app` is only used by the macOS arm.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    app.run(|app, event| match &event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            // Fired when the already-running bundle is launched again from
            // Spotlight/Finder or the Dock icon is clicked. If the settings
            // window is hidden, the user is likely looking for a tray icon
            // that vanished (#1948): recreate it. When the window is
            // already visible this is just a focus request and the tray is
            // left alone.
            let window_visible = app
                .get_webview_window("main")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if !window_visible {
                tray::recreate_tray_icon(app);
            }
            show_main_window(app);
        }
        // DanyWhere: the local model's server is a process of its own.
        tauri::RunEvent::Exit => local_llm::shutdown(),
        // No transcription teardown on exit: transcribe.cpp runs only in the
        // worker process, which exits by itself as soon as this process's end
        // of its stdin closes, even if it is hung. Waiting on an unload here
        // could block quitting behind a hung model load.
        _ => {}
    });
}
