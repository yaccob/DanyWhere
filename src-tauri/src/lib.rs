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
#[cfg(debug_assertions)]
mod bindings_export;
pub mod build_info;
mod chosen_server;
pub mod cli;
mod commands;
mod coordinator_effects;
mod dictation_place;
#[cfg(test)]
mod dictation_tests;
#[cfg(test)]
mod first_dictation_tests;
mod headless;
mod http_route;
mod last_dictation;
mod license_notices;
mod llm_client;
mod local_llm;
mod log_file;
// DanyWhere: the Responses API for ChatGPT's plan (`llm_client` sends the
// provider format `Responses` there).
mod llm_responses;
mod logging;
mod managers;
// DanyWhere: macOS's menu bar.
mod menu_bar;
// DanyWhere: loads a local post-processing model when a dictation starts.
mod model_warmup;
mod overlay;
pub mod portable;
// DanyWhere: the browser sign-in of OpenRouter and ChatGPT, its commands,
// its file and ChatGPT's session.
mod post_process_signin;
mod server_model_choice;
mod server_post_process_choice;
mod server_signin;
mod settings_store;
mod sharplight_post_process;
mod shortcut;
mod signal_handle;
mod theme_file;
mod tray;
mod update_checks;

use crate::app_ports::AppSide;
pub use cli::CliArgs;
#[cfg(debug_assertions)]
use specta_typescript::{BigIntExportBehavior, Typescript};
use tauri_specta::{collect_commands, collect_events, Builder, Event};

use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_log::{Builder as LogBuilder, Target, TargetKind};

use crate::settings_store::get_settings;

fn initialize_core_logic(app_handle: &AppHandle) {
    // Note: Enigo (keyboard/mouse simulation) is NOT initialized here: that
    // would trigger permission dialogs on macOS before the user is ready.
    // DanyWhere: the end of `setup` initializes it with the shortcuts, once
    // onboarding is complete and the permissions are there
    // (`shortcut::register_at_start`); until then the frontend calls the
    // `initialize_enigo` command, from onboarding and its permission screens.

    // Initialize the managers. The audio recorder receives the streaming router
    // explicitly, so always-on microphone startup can wire live-preview frames
    // even before Tauri state is populated. DanyWhere: the managers tell the
    // frontend what changed through the app's event sink.
    let events = app_events::sink(app_handle);
    let paths = app_handle.state::<danywhere_core::app_paths::AppPaths>();
    let settings = app_managers::settings_file(app_handle);
    let model_manager = Arc::new(
        ModelManager::new(&paths, events.clone(), settings.clone())
            .expect("Failed to initialize model manager"),
    );
    // DanyWhere: the local post-processing model's helper, files and
    // Sharplight's storage (`local_llm`); ends a server a crashed DanyWhere
    // left running.
    {
        let app_data = paths.data_dir().unwrap_or_else(|_| std::env::temp_dir());
        let bundled = paths.resource(local_llm::engine::SHARPLIGHT_HOST).ok();
        local_llm::init(
            local_llm::Paths {
                sharplight: local_llm::engine::sharplight_locations(
                    std::env::consts::OS,
                    &app_managers::named_helper(app_handle, local_llm::engine::SHARPLIGHT_HOST_ENV),
                    bundled.as_deref(),
                    &app_data,
                ),
                models_dir: model_manager.models_dir().to_path_buf(),
                sharplight_home: local_llm::sharplight_home(&app_data),
            },
            &paths.log_dir().unwrap_or_else(|_| std::env::temp_dir()),
        );
    }
    // DanyWhere: the preview's model, which shows a dictation's words beside
    // a model that doesn't stream when its profile says so (`live_preview`).
    // Its helper also recognizes whole recordings where the core's rule
    // says so (`recognition`), in a process of its own.
    let speech_helper = app_managers::speech_helper(app_handle, &paths);
    let mut transcription_host =
        app_managers::transcription_host(app_handle, &speech_helper, &model_manager);
    // DanyWhere: the link to a DanyWhere server, which shows a dictation's
    // words where it offers the preview's model and holds the dictation's
    // model where it offers that; without a server set it dials nothing and
    // everything is this computer's.
    let server = app_managers::server_client();
    // DanyWhere: the link to a Sharplight server, the other kind of server;
    // the settings choose at most one of the two
    // (`danywhere_core::server_choice`).
    let sharplight = app_managers::sharplight_client(
        paths
            .data_dir()
            .ok()
            .map(|dir| dir.join(app_managers::SHARPLIGHT_OFFER_FILE)),
    );
    // DanyWhere: the Sharplight link's target is set only once
    // its followers below are in place and the link is in Tauri's state: with
    // an offer kept from the last run it is connected at once, and whoever
    // follows it (the tray, `server_model_choice`, `server_post_process_choice`)
    // is to hear of that and find the link when told.
    let sharplight_target = {
        let stored = danywhere_core::settings::load(&*settings);
        server.set_target(app_managers::server_target(&stored));
        let sign_ins = app_handle.try_state::<server_signin::commands::ServerSignIns>();
        app_managers::sharplight_target(&stored, sign_ins.as_ref().map(|state| state.inner()))
    };
    // DanyWhere: the tray's menu says where a dictation is transcribed
    // (`dictation_place`), so it follows every change of either link's
    // state: the kind the settings choose is the one it names
    // (`chosen_server`); each of its looks tells the main window too.
    {
        let app = app_handle.clone();
        server.when_state_changes(move || tray::update_tray_menu(&app));
        let app = app_handle.clone();
        sharplight.when_state_changes(move || tray::update_tray_menu(&app));
        // DanyWhere: once the server lets the person in, after a start and
        // whenever its list changes, the app chooses the server's model for
        // the person's languages where none can run (`server_model_choice`).
        server_model_choice::follow(app_handle, &sharplight, &model_manager);
        // DanyWhere (253 a): and the model the server post-processes with,
        // where the person never chose (`server_post_process_choice`).
        server_post_process_choice::follow(app_handle, &sharplight);
    }
    transcription_host.server = Some(app_managers::server_recognition(&server, &sharplight, {
        let app = app_handle.clone();
        Arc::new(move || chosen_server::credential_now(&app))
    }));
    let (preview, preview_preparation) = app_managers::live_preview(
        &speech_helper,
        &model_manager,
        &server,
        &sharplight,
        settings.clone(),
    );
    // DanyWhere: loading the local post-processing model pages the idle
    // preview's model out on a computer short of memory. Once it is loaded,
    // the preview has its model run once (`PreviewEngine::rewarm`), so the
    // next dictation's first words don't wait until it is read back. Only
    // the preview's process: the one that holds a dictation's model for
    // whole recordings (`recognition`) is left as it is.
    {
        let preview = preview.clone();
        local_llm::when_model_loaded(move || preview.rewarm());
    }
    transcription_host.preview = Some(preview);
    let transcription_manager = Arc::new(
        danywhere_transcription::transcription::TranscriptionManager::new(
            model_manager.clone(),
            events.clone(),
            transcription_host,
        )
        .expect("Failed to initialize transcription manager"),
    );
    // DanyWhere: a model this computer took because the server didn't
    // answer goes back to the server once it has a session again.
    {
        let transcription = transcription_manager.clone();
        let app = app_handle.clone();
        server.when_session_opens(move || {
            transcription.server_session_opened();
            let app = app.clone();
            // It may write the settings; the link's runtime must not wait.
            tauri::async_runtime::spawn_blocking(move || {
                server_model_choice::note_places_from_before(&app)
            });
        });
    }
    let recording_manager = Arc::new(
        danywhere_audio::recorder::AudioRecordingManager::new(
            transcription_manager.stream_router(),
            settings.clone(),
            app_managers::surface(app_handle),
            app_managers::microphone(app_handle),
            app_managers::input_level(app_handle),
            app_managers::output_mute(app_handle),
        )
        .expect("Failed to initialize recording manager"),
    );
    // DanyWhere: the helper is prepared in the background, never while a
    // dictation is recorded or transcribed and only for what a setting has on: the preview's model
    // for the preview, the models a dictation is written with
    // (`danywhere_transcription::speech_prepare`).
    {
        let recording = recording_manager.clone();
        let transcription = transcription_manager.clone();
        let preview_settings = settings.clone();
        let recognition_settings = settings.clone();
        let chosen_settings = settings.clone();
        preview_preparation.start(
            move || recording.is_recording() || transcription.helper_at_work(),
            move || {
                danywhere_core::live_preview::wanted_anywhere(&danywhere_core::settings::load(
                    &*preview_settings,
                ))
            },
            app_managers::RecognitionPreparation {
                // On the CPU the helper compiles nothing.
                wanted: Arc::new(move || {
                    !danywhere_transcription::speech_devices::helper_on_cpu(
                        danywhere_core::settings::load(&*recognition_settings)
                            .transcribe_accelerator,
                        danywhere_transcription::speech_devices::gpu_disabled_for_host(),
                    )
                }),
                // The Models page says which models are being prepared.
                changed: {
                    let events = events.clone();
                    Arc::new(move || events.send(danywhere_core::events::CoreEvent::ModelsUpdated))
                },
                chosen: Arc::new(move || {
                    danywhere_core::recognition::chosen_models(&danywhere_core::settings::load(
                        &*chosen_settings,
                    ))
                }),
            },
        );
    }
    // DanyWhere: History opens whatever state its database is in; without
    // it the app starts and dictates, and a notice says why (review finding
    // 8, `danywhere_storage::history_open`).
    let (history_manager, history_start) = danywhere_storage::history::HistoryManager::new(
        &paths,
        events.clone(),
        settings,
        app_managers::notice_board(app_handle),
    )
    .expect("Failed to find the app's data folder for History");
    let history_opened = history_start == danywhere_storage::history_open::HistoryStart::Opened;
    if !history_opened {
        log::warn!("History started as {history_start:?}");
    }
    let history_manager = Arc::new(history_manager);
    // DanyWhere: how long History keeps its entries: a new installation
    // gets its limit before anything applies one, every other keeps what it
    // stored, for ever where it stored nothing
    // (`danywhere_storage::history_clear::at_start`, `history_keep`); each
    // application reads the setting anew.
    danywhere_storage::history_clear::at_start(
        &history_manager,
        settings_store::settings_file_new(app_handle),
        |keep| {
            settings_store::update_settings(app_handle, |settings| {
                settings.history_keep_for = keep;
                Ok(())
            })
            .map(|_| ())
        },
    );
    {
        let file = app_managers::settings_file(app_handle);
        history_manager.set_age_limit(danywhere_storage::history_clear::AgeLimit {
            keep: Arc::new(move || danywhere_core::settings::load(&*file).history_keep_for),
            uptime: Arc::new(danywhere_platform::system_uptime::SystemUptime),
            clock: danywhere_storage::history_clear::AgeLimit::computer_clock(),
        });
    }

    // Add managers to Tauri's managed state
    app_handle.manage(recording_manager.clone());
    // DanyWhere: also where the process ends without `RunEvent::Exit`.
    app_managers::put_back_at_cleanup(app_handle, recording_manager.clone());
    app_handle.manage(model_manager.clone());
    app_handle.manage(transcription_manager.clone());
    // DanyWhere: an older version's choices of a speech model say where they
    // run from now on (`server_model_choice`).
    server_model_choice::note_places_from_before(app_handle);
    app_handle.manage(speech_helper);
    app_handle.manage(server);
    app_handle.manage(sharplight.clone());
    sharplight.set_target(sharplight_target);
    app_handle.manage(history_manager.clone());
    // DanyWhere: the collected context, one collection per app, from its
    // file beside the settings file (`danywhere_storage::context_file`);
    // the dictation takes its pieces when a recording ends. Without the
    // app's data folder there is none, and a dictation goes on without.
    match paths.data_dir() {
        Ok(folder) => {
            let (collection, _opened) = danywhere_storage::context_file::open(&folder);
            app_handle.manage(Arc::new(collection));
            // DanyWhere: the editor's sheet, from its file there too.
            app_handle.manage(Arc::new(danywhere_storage::editor_file::open(&folder)));
        }
        Err(error) => log::warn!(
            "The collected context and the editor's sheet aren't opened, as the app's data folder is unknown: {error}"
        ),
    }
    // DanyWhere: the thread the shortcuts of the collected context run on,
    // one press after the other (`app_ports::context_keys`); without a
    // collection a press says that nothing was added or removed.
    app_ports::context_keys::start(app_handle);
    app_handle.manage(tray::TrayState::new());
    // What is new before an update, kept for the version it belongs to.
    app_handle.manage(danywhere_core::update_notes::NotesKept::new());
    // DanyWhere: the theme the tray's icons follow, taken here on the main
    // thread and kept at each change (`tray::KeptTheme`).
    app_handle.manage(tray::KeptTheme::of_window(app_handle));
    // DanyWhere: the person's copies, one after the other, each once no
    // paste is under way (`clipboard_copy`).
    app_handle.manage(danywhere_platform::clipboard_copy::Copies::start(
        app_ports::platform::host(app_handle),
    ));
    // DanyWhere: what the main window was last told of where a dictation is
    // transcribed (`dictation_place::announce`, on the tray's looks).
    app_handle.manage(dictation_place::Announced::default());
    app_handle.manage(dictation_place::FrontFollowed::new(app_ports::own_app::id(
        app_handle,
    )));
    // DanyWhere: the key that holds a recording and the profile it began
    // in (`app_profiles::HeldKey`, `app_ports::held_key`).
    app_handle.manage(danywhere_core::app_profiles::HeldKey::default());
    // DanyWhere: a new version announced by itself, once, never during a
    // dictation (`app_ports::update_announce`).
    app_ports::update_announce::start(app_handle);
    // DanyWhere: after each stored change of the settings
    // (`SettingsFile::changed`) the windows get the size they are to have
    // and read the settings again, the one place that tells them; the workflows of the keys are worked out again, so
    // that a press finds them (`shortcut::profile_sync::work_out_workflows`);
    // then the tray and the footer look again, since it may change where a
    // dictation's words go. Once here at the start too.
    let after_change = tray::AfterChange::start({
        let app = app_handle.clone();
        move || {
            app_ports::window_zoom::follow(&app);
            app_events::Bus::put(&app, app_events::SettingsChanged);
            shortcut::profile_sync::work_out_workflows(&app);
            tray::update_tray_menu(&app)
        }
    });
    after_change.poke();
    app_handle.manage(after_change);
    // DanyWhere: the work beside dictations that an update's restart waits
    // for and holds off (`danywhere_core::updates::install::AppWork`).
    app_handle.manage(danywhere_core::updates::install::AppWork::default());
    app_handle.manage(app_ports::update_install::Quitting::default());
    app_handle.manage(
        danywhere_transcription::transcription_jobs::TranscriptionJobManager::new(
            app_managers::job_host(
                app_handle,
                history_manager.clone(),
                transcription_manager.clone(),
                events,
            ),
        ),
    );
    // DanyWhere: History's clearings of this run, each taken back with
    // "Undo" or finished after its ten seconds; the space goes back once no
    // dictation runs, and History's jobs at work on a hidden entry stop
    // (`danywhere_storage::history_clear::clearings`).
    let clearings = {
        let idle_app = app_handle.clone();
        let jobs_app = app_handle.clone();
        Arc::new(danywhere_storage::history_clear::clearings::Clearings::new(
            history_manager.clone(),
            Arc::new(move || {
                app_surface::phase_now(&idle_app)
                    == danywhere_core::transcription_coordinator::DictationPhase::Idle
            }),
            Arc::new(move |ids: &[i64]| {
                if let Some(jobs) = jobs_app
                    .try_state::<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>>()
                {
                    for id in ids {
                        jobs.cancel(*id);
                    }
                }
            }),
        ))
    };
    app_handle.manage(clearings.clone());
    // DanyWhere: the local model's preparation and earlier warm-up.
    commands::local_llm::start_background(app_handle, recording_manager.clone());

    // Recordings from before Opus are converted once, in the background, and
    // the storage limit is applied to what they take afterwards. DanyWhere:
    // first, a recording a quit or crash left without its entry gets one,
    // to be transcribed again (`recordings_without_entry`); only when History
    // opened as it was, never after its file was set aside or while it is
    // unavailable, since then no entry names the recordings.
    {
        let history_manager = history_manager.clone();
        std::thread::spawn(move || {
            // DanyWhere: first what a clearing a crash or a locked file left
            // goes, so no hidden entry's recording is taken for one
            // without an entry.
            clearings.at_start();
            if history_opened {
                if let Err(e) = history_manager.keep_recordings_without_entry() {
                    log::warn!("Looking for recordings without an entry failed: {}", e);
                }
            }
            if let Err(e) = history_manager.convert_wav_recordings() {
                log::warn!("Converting WAV recordings failed: {}", e);
            }
        });
    }

    // DanyWhere: without Accessibility, read in the background which apps can
    // tell their window title, so a dictation's capture finds it in a cache.
    danywhere_platform::window_capture::warm_up(&crate::settings_store::get_settings(app_handle));

    // Note: Shortcuts are NOT initialized here, but at the end of `setup`
    // (`shortcut::register_at_start`), and only once onboarding is complete
    // and the permissions are there. Otherwise the frontend calls the
    // `initialize_shortcuts` command after permissions are confirmed (on
    // macOS) or after onboarding completes.

    // Set up signal handlers for toggling transcription. On Linux, SIGUSR1 is
    // deliberately not handled — it belongs to WebKitGTK's garbage collector
    // (#1660) — see signal_handle.rs.
    #[cfg(unix)]
    signal_handle::setup_signal_handler(app_handle.clone());
    // DanyWhere: a signal that ends the app ends it as its Quit does, so
    // the sound a recording muted comes back.
    #[cfg(unix)]
    signal_handle::end_on_signals(app_handle.clone());

    // The macOS activation policy for a start-hidden launch is applied before
    // the event loop runs (see `app_ports::main_window::apply_startup_activation_policy`), not here:
    // by the time `setup` runs the app has already launched as a Regular
    // (Dock) app, and demoting it at runtime is unreliable (#1787).

    let mut tray_builder = TrayIconBuilder::new()
        .icon(tray::at_start::first_icon(
            &paths,
            tray::get_current_theme(app_handle),
        ))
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
                    tray::icon_clicked(tray.app_handle());
                    // DanyWhere: where the click on an update's
                    // notification didn't come, its news open now.
                    app_ports::update_announce::app_opened(tray.app_handle());
                }
            });
    }
    #[cfg(not(target_os = "windows"))]
    {
        tray_builder = tray_builder.show_menu_on_left_click(true);
    }

    let tray_builder = tray_builder
        .tooltip(tray::tray_tooltip())
        .on_menu_event(|app, event| match event.id.as_ref() {
            // DanyWhere: the lines that open the window: "Open History",
            // "Settings…" and the line about where a dictation goes at
            // their pages, a warning and a notice at whatever it shows; and
            // "Quit", which asks the window to save first
            // (`danywhere_core::tray_menu`, `danywhere_core::quit`).
            id if tray::opened_or_quit(app, id) => {}
            "check_updates" => {
                app_ports::update_announce::look_by_hand(app);
            }
            // DanyWhere: the top line of a new version: the window with
            // what is new (`app_ports::update_announce`).
            "update_news" => {
                app_ports::update_announce::open_shown_news(app);
            }
            // DanyWhere: the collected pieces' items
            // (`tray::collected_menu`).
            id if tray::collected_menu::clicked(app, id) => {}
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
            // DanyWhere: back to rest from the state the workflow is in;
            // nothing while a recording runs.
            danywhere_core::tray_menu::CIRCLE_TO_REST_ID => {
                app_ports::workflow_circle::to_rest(app);
            }
            id if danywhere_core::tray_menu::insert_now_turn(id).is_some() => {
                if let Some(turn) = danywhere_core::tray_menu::insert_now_turn(id) {
                    app_ports::insert_now::asked_in_menu(app, turn);
                }
            }
            id if danywhere_core::tray_menu::insert_recording_turn(id).is_some() => {
                if let Some(turn) = danywhere_core::tray_menu::insert_recording_turn(id) {
                    app_ports::offered_recording::asked_in_menu(app, turn);
                }
            }
            "cancel" => {
                use crate::app_ports::cancel::cancel_current_operation;

                // Use centralized cancellation that handles all operations
                cancel_current_operation(app);
            }
            id if id.starts_with("model_select:") => {
                let model_id = id.strip_prefix("model_select:").unwrap().to_string();
                let current_model = crate::settings_store::get_settings(app).selected_model;
                let app_clone = app.clone();
                if model_id == current_model {
                    std::thread::spawn(move || {
                        crate::server_model_choice::confirmed_by_person(&app_clone, &model_id)
                    });
                    return;
                }
                std::thread::spawn(move || {
                    let by = crate::server_model_choice::ChosenBy::Person;
                    match commands::models::switch_active_model(&app_clone, &model_id, by) {
                        Ok(()) => {
                            let model = danywhere_core::model_choice::for_log(&model_id);
                            log::info!("Model switched to {model} via tray.");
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
                if let Err(e) =
                    danywhere_core::word_lists::select_from_tray(&AppSide::of(app), list_id)
                {
                    log::error!("Failed to switch word list via tray: {}", e);
                }
                // Re-picking the checked item unchecks it natively; rebuild.
                tray::rebuild_tray_menu(app);
            }
            tray::PROFILE_AUTO_ID => {
                danywhere_core::app_profiles::toggle_from_tray(&AppSide::of(app));
            }
            id if id.starts_with(tray::PROFILE_SELECT_PREFIX) => {
                let profile_id = id
                    .strip_prefix(tray::PROFILE_SELECT_PREFIX)
                    .unwrap_or_default();
                if let Err(e) =
                    danywhere_core::profiles::select_from_tray(&AppSide::of(app), profile_id)
                {
                    log::error!("Failed to switch profile via tray: {}", e);
                }
                // Re-picking the checked item unchecks it natively; rebuild.
                tray::rebuild_tray_menu(app);
            }
            _ => {}
        });
    // DanyWhere: without a tray the app starts all the same, with its window
    // open (`app_ports::window_close::tray_icon_on`).
    match tray::at_start::built(|| tray_builder.build(app_handle)) {
        Some(tray) => app_handle.manage(tray),
        None => app_handle.manage(tray::at_start::NoTray),
    };

    // DanyWhere: macOS's menu bar, in place of Tauri's own.
    menu_bar::start(app_handle);

    // Initialize tray menu with idle state
    tray::update_tray_menu(app_handle);

    // Apply show_tray_icon setting
    let settings = crate::settings_store::get_settings(app_handle);
    if !settings.show_tray_icon {
        tray::set_tray_visibility(app_handle, false);
    }

    // Refresh tray menu when model state changes
    let app_handle_for_listener = app_handle.clone();
    app_events::ModelStateChanged::listen(app_handle, move |_| {
        tray::update_tray_menu(&app_handle_for_listener);
    });
    // A download or delete can change what the language submenu offers (the
    // language detector arriving makes Auto usable).
    let app_handle_for_listener = app_handle.clone();
    app_events::ModelDownloadComplete::listen(app_handle, move |_| {
        tray::update_tray_menu(&app_handle_for_listener);
    });
    let app_handle_for_listener = app_handle.clone();
    app_events::ModelDeleted::listen(app_handle, move |_| {
        tray::update_tray_menu(&app_handle_for_listener);
    });

    // Apply the autostart preference (SMAppService login item on macOS 13+,
    // tauri-plugin-autostart elsewhere)
    autostart::apply_autostart(app_handle, settings.autostart_enabled);

    // Create the recording overlay window (hidden by default)
    overlay::create_recording_overlay(app_handle);
}

/// DanyWhere: what the app does before its process ends: at
/// `RunEvent::Exit`, and before an update's installer ends it without one
/// (Windows, `app_ports::update_install`).
pub(crate) fn end_of_app(app: &AppHandle) {
    // DanyWhere: a dictation under way waits in History at the next start,
    // however the app ends (`dictation_flow::at_exit`).
    app_ports::at_exit::keep_dictation(app);
    app_ports::at_exit::keep_editor_sheet(app);
    // DanyWhere: keys "Forward typed keys" holds go out before the app
    // ends (`shortcut::typed_keys`).
    if let Some(typed) = shortcut::typed_keys::of(app) {
        typed.let_out_at_exit();
    }
    local_llm::shutdown();
    // DanyWhere: the last dictation's entry gets a moment to be saved; past
    // it the next start saves it, from the note beside its recording
    // (`danywhere_storage::save_queue`).
    last_dictation::save_before_the_end(app);
    // DanyWhere: a clearing of History still within its ten seconds is
    // finished now (`history_clear::clearings`).
    if let Some(clearings) =
        app.try_state::<Arc<danywhere_storage::history_clear::clearings::Clearings>>()
    {
        clearings.finish_all();
    }
    // DanyWhere: an output a recording muted and a microphone
    // level it raised go back before the process ends.
    if let Some(recorder) = app.try_state::<Arc<danywhere_audio::recorder::AudioRecordingManager>>()
    {
        recorder.put_back_at_exit();
    }
    // DanyWhere: a browser's accessibility flag a press of "Add
    // Selected Text" switched on goes off again.
    app_ports::context_keys::put_back_at_exit(app);
    // DanyWhere: a paste's pending restore would end with the
    // process and leave the dictation on the clipboard.
    danywhere_platform::clipboard_restore::settle_now(&*app_ports::platform::host(app));
    // DanyWhere: the last change on disk, and a backup of it.
    settings_store::finish(app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run(cli_args: CliArgs) {
    // DanyWhere: the thread that runs `run` is the main thread, which never
    // waits for the shortcuts' thread (`shortcut::work`), kept in Tauri's
    // state below.
    let shortcut_work = shortcut::work::start_for_app();
    // DanyWhere: every panic from here on leaves its place and message in
    // the log, once the log plugin is up (`panic_log`, review finding 8).
    danywhere_core::panic_log::install();

    // Pin glibc's dynamic mmap threshold before the first large allocation,
    // so per-dictation transient buffers are returned to the OS on free
    // instead of accumulating in malloc arenas (#1792). No-op off Linux/glibc.
    danywhere_transcription::memory::init_allocator();

    // Detect portable mode before anything else
    portable::init();

    // Hand the core's async runtime (`runtime`) to Tauri, so that Tauri and
    // the core run on one runtime, as when both used Tauri's. `set` panics
    // once Tauri has built its own, so it comes before anything of Tauri's;
    // and after the environment set above, so that no runtime thread runs
    // while it is changed. Building the runtime here, before the log plugin
    // exists, also keeps its Trace logs from reaching the webview target
    // mid-build, which deadlocked a start with `--debug`.
    tauri::async_runtime::set(danywhere_core::runtime::handle());

    // The system's locale and languages, the platform, the on-device
    // post-processing offered here and the app's version, for the settings'
    // defaults and migrations, before anything reads the settings.
    // DanyWhere: Linux hands them over at the start of `setup` instead. One
    // of them, whether the overlay shows through the compositor's layer
    // shell, is GTK's to say, and GTK runs only then; nothing reads the
    // settings before `setup`.
    #[cfg(not(target_os = "linux"))]
    danywhere_core::settings::set_system_facts(settings_store::system_facts_here(false));
    // The hosts the system's proxy settings exempt are the platform's to
    // read, for the HTTP client's crate, which names no platform
    // (`danywhere_llm::http_route`); handed over before any request goes out.
    http_route::read_exceptions_from_the_system();

    // Parse console logging directives from RUST_LOG, falling back to info-level logging
    // when the variable is unset
    let console_filter = logging::build_console_filter();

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
            commands::app_settings::change_start_page_setting,
            commands::app_settings::change_show_in_dock_setting,
            commands::app_settings::change_autostart_setting,
            commands::transcription_settings::change_translate_to_english_setting,
            commands::transcription_settings::change_selected_language_setting,
            commands::transcription_settings::change_spoken_languages_setting,
            commands::app_settings::change_overlay_position_setting,
            commands::app_settings::change_overlay_style_setting,
            commands::app_settings::overlay_is_ordinary_window,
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
            commands::text_output::copy_to_clipboard,
            commands::text_output::change_dictation_service_when_idle_setting,
            commands::text_output::change_paste_delay_after_ms_setting,
            commands::text_output::change_reliable_paste_setting,
            commands::text_output::change_forward_typed_keys_setting,
            commands::text_output::get_forward_typed_keys_availability,
            commands::text_output::change_paste_method_setting,
            commands::text_output::get_available_typing_tools,
            commands::text_output::change_typing_tool_setting,
            commands::text_output::change_external_script_path_setting,
            commands::text_output::change_clipboard_handling_setting,
            commands::text_output::change_auto_submit_setting,
            commands::text_output::change_auto_submit_key_setting,
            commands::post_process_mode::change_post_process_mode_setting,
            commands::post_process_settings::change_post_process_base_url_setting,
            commands::post_process_settings::change_post_process_api_format_setting,
            commands::post_process_settings::change_post_process_api_key_setting,
            commands::post_process_settings::change_post_process_model_setting,
            commands::post_process_settings::set_post_process_provider,
            commands::post_process_settings::get_post_process_goes,
            commands::post_process_settings::get_server_text_hands,
            commands::post_process_settings::get_forward_held_back,
            commands::post_process_settings::get_name_check_server,
            commands::post_process_settings::get_prompt_along,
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
            commands::post_process_settings::add_post_process_prompt,
            commands::post_process_settings::update_post_process_prompt,
            commands::post_process_settings::take_back_prompt_update,
            commands::post_process_settings::delete_post_process_prompt,
            commands::post_process_settings::restore_post_process_prompt,
            commands::post_process_settings::set_post_process_selected_prompt,
            commands::post_processing::change_post_process_prompt_order_setting,
            commands::post_processing::profiles_using_prompt,
            commands::transcription_settings::update_custom_words,
            commands::first_terms::get_first_terms_way,
            commands::first_terms::get_account_name_suggestion,
            commands::first_terms::save_first_terms,
            commands::first_terms::settle_first_terms,
            commands::first_terms::get_first_terms_not_found,
            commands::word_lists::add_word_list,
            commands::word_lists::rename_word_list,
            commands::word_lists::set_word_list_words,
            commands::word_lists::delete_word_list,
            commands::word_lists::restore_word_list,
            commands::word_lists::remove_word,
            commands::word_lists::restore_words,
            commands::word_lists::set_active_word_list,
            commands::word_lists::update_profile_words,
            commands::profiles::switch_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::create_profile,
            commands::profiles::rename_profile,
            commands::profiles::delete_profile,
            commands::profiles::restore_profile,
            commands::profile_values::get_profile_fields,
            commands::profile_values::set_profile_value,
            commands::profile_values::hold_profile_value,
            commands::profile_values::reset_profile_values,
            commands::profile_values::reset_whole_profile,
            commands::profile_values::use_profile_value_as_default,
            commands::profile_values::set_profile_entry,
            commands::profile_values::remove_profile_entry,
            commands::profile_values::reset_profile_entry,
            commands::profile_values::take_back_profile_values,
            commands::profile_values::can_take_back_profile_values,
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
            commands::key_lists::change_practice_keys_setting,
            commands::key_lists::check_key_choice,
            commands::key_lists::get_pressed_key_names,
            commands::key_lists::get_key_labels,
            commands::key_lists::get_key_test_reason,
            commands::key_lists::get_workflow_view,
            commands::key_lists::get_workflow_editing,
            commands::key_lists::edit_workflow,
            commands::key_lists::check_workflow_edit,
            commands::key_lists::get_workflow_circle_now,
            commands::key_lists::bring_workflow_to_rest,
            commands::key_lists::get_circles_to_number,
            commands::key_lists::tell_circle_numbers,
            commands::key_lists::start_workflow_over,
            commands::key_lists::apply_workflow_template,
            commands::key_lists::undo_workflow_template,
            commands::key_lists::get_previous_workflow,
            commands::key_lists::restore_previous_workflow,
            commands::key_lists::get_workflows_replaced_by,
            commands::key_lists::get_post_process_modes_not_fitting,
            commands::key_lists::change_instruction_keys_setting,
            commands::shortcuts::suspend_all_bindings,
            commands::shortcuts::resume_all_bindings,
            commands::sound::change_mute_while_recording_setting,
            commands::sound::change_raise_microphone_level_setting,
            commands::text_output::change_append_trailing_space_setting,
            commands::append_text::append_key_options,
            commands::append_text::split_append_text,
            commands::append_text::compose_append_text,
            commands::transcription_settings::change_lazy_stream_close_setting,
            commands::transcription_settings::change_vad_enabled_setting,
            commands::transcription_settings::change_long_form_chunking_setting,
            commands::transcription_settings::get_live_preview_unavailable,
            commands::transcription_settings::get_live_preview_model_id,
            commands::transcription_settings::change_server_address_setting,
            commands::transcription_settings::change_server_access_key_setting,
            commands::transcription_settings::change_server_enabled_setting,
            commands::transcription_settings::change_server_kind_setting,
            commands::transcription_settings::change_sharplight_address_setting,
            commands::server_sign_in::get_server_sign_in,
            commands::server_offer::get_server_offer,
            commands::settings_reset::get_settings_backup,
            commands::settings_reset::reset_all_settings,
            commands::settings_reset::restore_settings,
            commands::settings_reset::delete_settings_backup,
            commands::update_notice::note_window_use,
            commands::update_notice::note_unsaved_input,
            commands::update_notice::answer_unsaved_input,
            commands::update_notice::get_restart_now,
            commands::update_notice::restart_now,
            commands::update_notice::get_update_offer,
            commands::update_notice::choose_for_update,
            commands::update_notice::take_back_update_skip,
            commands::update_notice::get_update_way,
            commands::update_notice::get_update_notes_shown,
            commands::update_notice::update_news_seen,
            commands::update_notice::get_news_after_update,
            commands::server_offer::server_offer_shown,
            commands::server_offer::remove_models_once_on_server,
            commands::server_sign_in::start_server_sign_in,
            commands::server_sign_in::announce_server_notifications,
            commands::server_sign_in::reopen_server_sign_in,
            commands::server_sign_in::cancel_server_sign_in,
            commands::server_sign_in::sign_out_of_server,
            commands::server_sign_in::set_sharplight_access_key,
            commands::transcription_settings::get_server_models,
            commands::transcription_settings::get_server_state,
            commands::transcription_settings::get_dictation_place,
            commands::transcription_settings::get_dictation_text_to,
            commands::transcription_settings::get_dictation_text_fallback,
            commands::transcription_settings::get_model_places,
            commands::transcription_settings::change_server_post_processing_setting,
            commands::transcription_settings::change_server_post_processing_fallback_setting,
            commands::transcription_settings::change_filler_word_removal_enabled_setting,
            commands::transcription_settings::change_word_list_llm_check_setting,
            commands::transcription_settings::get_word_list_check_asks,
            commands::transcription_settings::get_model_takes_word_lists,
            commands::transcription_settings::get_word_list_recognition,
            commands::transcription_settings::change_chinese_script_setting,
            commands::app_settings::change_app_language_setting,
            commands::app_settings::change_update_checks_setting,
            commands::app_settings::change_news_after_update_setting,
            commands::app_settings::change_whats_new_last_seen_version_setting,
            commands::shortcuts::change_keyboard_implementation_setting,
            commands::app_settings::change_show_tray_icon_setting,
            commands::transcription_settings::change_transcribe_accelerator_setting,
            commands::transcription_settings::get_available_accelerators,
            commands::transcription_settings::get_speech_devices,
            commands::shortcuts::start_handy_keys_recording,
            commands::shortcuts::stop_handy_keys_recording,
            commands::system::get_key_lock_bar,
            commands::system::close_key_lock_bar,
            commands::system::run_keyboard_diagnostic,
            commands::app_settings::show_main_window_command,
            commands::cancel_operation,
            commands::end_recording_inserting_only,
            commands::insert_without_waiting,
            commands::insert_recording,
            commands::is_portable,
            commands::is_update_checks_locked,
            commands::get_app_dir_path,
            commands::get_app_settings,
            commands::get_server_access_key,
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
            commands::models::get_speech_here,
            commands::models::get_right_package,
            commands::models::download_model,
            commands::local_llm::list_local_models,
            commands::local_llm::get_local_model_offer,
            commands::local_llm::get_strong_computer,
            commands::local_llm::download_local_model,
            commands::local_llm::cancel_local_model_download,
            commands::local_llm::delete_local_model,
            commands::models::download_language_detector,
            commands::models::is_language_detector_downloaded,
            commands::models::get_language_detector_size_bytes,
            commands::models::delete_model,
            commands::models::speech_model_users,
            commands::models::get_retired_models,
            commands::models::delete_retired_model,
            commands::models::get_dropped_models,
            commands::models::get_model_notes,
            commands::models::delete_dropped_model,
            commands::models::cancel_download,
            commands::models::set_active_model,
            commands::models::choose_server_model,
            commands::models::use_server_model,
            commands::models::get_current_model,
            commands::models::get_transcription_model_status,
            commands::models::rescan_local_models,
            commands::audio::update_microphone_mode,
            commands::audio::get_windows_microphone_permission_status,
            commands::audio::open_microphone_privacy_settings,
            commands::audio::get_available_microphones,
            commands::audio::set_selected_microphone,
            commands::audio::get_available_output_devices,
            commands::audio::set_selected_output_device,
            commands::audio::play_test_sound,
            commands::audio::check_custom_sounds,
            commands::audio::set_clamshell_microphone,
            commands::audio::is_recording,
            commands::audio::get_microphone_channels,
            commands::audio::set_selected_channel,
            commands::audio::change_airpods_mode_setting,
            commands::transcription::set_model_unload_timeout,
            commands::transcription::get_language_status,
            commands::history::get_history_entries,
            commands::history::get_dictation_in_progress,
            commands::collected_context::get_selection_on_request,
            commands::collected_context::note_own_selection,
            commands::collected_context::answer_own_selection,
            commands::collected_context::get_collected_context,
            commands::collected_context::remove_collected_piece,
            commands::collected_context::enable_collected_piece,
            commands::collected_context::remove_all_collected_context,
            commands::collected_context::place_collected_piece,
            commands::collected_context::clear_collected_role,
            commands::collected_context::get_removed_pieces,
            commands::collected_context::bring_back_pieces,
            commands::collected_context::bring_back_from_overlay,
            commands::history::toggle_history_entry_saved,
            commands::history::delete_history_entry,
            commands::history::count_history_to_clear,
            commands::history::clear_history,
            commands::history::undo_history_clear,
            commands::history::count_history_beyond,
            commands::history::change_history_keep_for_setting,
            commands::history::reprocess_history_entry,
            commands::history::post_process_history_entry_in_app_profile,
            commands::field_dictation::dictate_into_field,
            commands::field_dictation::stop_field_dictation,
            commands::field_dictation::release_field_dictation,
            // DanyWhere: versions of History entries.
            commands::history_view::save_history_version,
            commands::history_view::delete_history_version,
            commands::history_view::restore_history_version,
            commands::history_view::move_history_version,
            commands::history_view::set_dictation_context_settings,
            commands::history_view::get_history_entries_in_window,
            commands::history_view::count_history_entries_in_app,
            commands::history_view::count_history_search_matches,
            commands::history_view::get_history_profiles,
            commands::history_view::get_history_apps,
            commands::history_view::get_history_windows,
            commands::history_view::change_history_entry_place,
            commands::history_view::restore_history_entry_place,
            commands::history_view::get_history_entries_by_ids,
            commands::history_view::search_history_entries,
            commands::history_view::history_entry_matches_search,
            commands::system::get_window_title_access,
            commands::system::request_window_title_access,
            commands::history::cancel_history_entry_transcription,
            commands::history::get_transcription_jobs,
            commands::history::transcribe_file,
            commands::history::update_history_limit,
            commands::history::update_recording_retention_period,
            commands::history::get_recording_playback_path,
            commands::history::get_recording_storage_usage,
            commands::history::count_recordings_over_limit,
            commands::history::update_recording_storage_limit,
            commands::system::is_laptop,
            commands::windows::open_page,
            commands::windows::show_place,
            commands::windows::take_asked_place,
            commands::windows::note_setup_screens,
            commands::windows::note_shown_page,
            commands::windows::answer_quit,
            commands::editor::get_editor_sheet,
            commands::editor::keep_editor_sheet,
            commands::windows::zoom_window,
            commands::system::quit_app,
            commands::notices::get_active_notices,
            commands::notices::dismiss_notice,
            commands::notices::dismiss_overlay_notice,
            commands::notices::report_update_available,
            commands::notices::report_update_address_not_ours,
            commands::updates::load_update,
            commands::updates::get_update_load,
            commands::post_processing::check_prompts_for_old_parts,
            commands::user_files::get_user_theme,
            commands::user_files::open_theme_file,
            commands::user_files::open_sound_file,
            // DanyWhere: the About page's open-source licenses.
            commands::app_settings::open_license_notices,
            // DanyWhere: the About page's "Report a Problem".
            commands::problem_report::get_problem_report,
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
            server_signin::commands::ServerSignInFinished,
            app_events::LocalModelActivityChanged,
            app_events::PlaceAsked,
            app_events::OwnSelectionAsked,
            app_events::DictationPlaceChanged,
            app_events::ServerSignChanged,
            app_events::OverlayGivenBack,
            app_events::WaitingKeysChanged,
            app_events::DictationInProgressChanged,
            app_events::KeyLockHintChanged,
            app_events::PreviewHintChanged,
            app_events::InsertNowOffered,
            app_events::RecordingInsertOffered,
            app_events::KeyHintShown,
            app_events::KeyLabelsChanged,
            app_events::CircleShown,
            app_events::CollectedContextChanged,
            app_events::CollectedContextNotice,
            app_events::DictationPiecesChanged,
            app_events::SettingsChanged,
            app_events::ModelStateChanged,
            app_events::ModelsUpdated,
            app_events::ModelDeleted,
            app_events::ModelDownloadProgress,
            app_events::ModelVerificationStarted,
            app_events::ModelVerificationCompleted,
            app_events::ModelDownloadComplete,
            app_events::ModelDownloadCancelled,
            app_events::ModelDownloadFailed,
            app_events::SecureInputChanged,
            app_events::WorkflowCircleChanged,
            app_events::ThemeChanged,
            app_events::UserThemeChanged,
            app_events::CheckForUpdates,
            app_events::QuitAsked,
            app_events::UpdateAnnounced,
            app_events::UnsavedInputAsked,
            app_events::UpdateNewsAsked,
            app_events::UpdateLoadChanged,
            app_events::RestartNowChanged,
            shortcut::handy_keys::HandyKeysEvent,
            app_events::overlay::ShowOverlay,
            app_events::overlay::HideOverlay,
            app_events::overlay::RecordingReady,
            app_events::overlay::MicLevel,
            app_events::overlay::OverlayNotice,
            app_events::overlay::OverlayReady,
            app_events::overlay::ProfileSwitchShown,
            app_events::overlay::OverlayDictationProfile,
            app_events::overlay::OverlayDictationContext,
            app_events::overlay::OverlayDictationInstruction,
        ])
        // The rules of updates that announce themselves (`danywhere_core::updates`),
        // for the window's notice and notes, before a command hands them over.
        .typ::<danywhere_core::updates::notice::UpdateOffer>()
        .typ::<danywhere_core::updates::notice::UpdateChoice>()
        .typ::<danywhere_core::updates::notes::ReleaseVersionsShown>()
        .typ::<danywhere_core::updates::notes::ReleaseNoteText>()
        .typ::<danywhere_core::updates::UpdateWay>();

    // Only a debug build exports, into the source tree it was built from
    // (`bindings_export`); a release build never writes the bindings.
    #[cfg(debug_assertions)]
    if let Some(file) = bindings_export::target() {
        specta_builder
            .export(
                Typescript::default().bigint(BigIntExportBehavior::Number),
                &file,
            )
            .expect("Failed to export typescript bindings");
    }

    let invoke_handler = specta_builder.invoke_handler();

    // The headless path must run as its own instance (see the single-instance
    // note below), not forward to an already-running app.
    let headless_mode = cli_args.runs_headless();

    let (log_folder, log_file_target) = log_file::file_target();

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .manage(shortcut_work)
        // DanyWhere: whether Escape is registered now (`shortcut::cancel`).
        .manage(shortcut::cancel::CancelShortcut::new())
        // DanyWhere: the app's folders, resolved once before every other
        // plugin sets up (`app_paths`, `portable::app_paths_plugin`).
        .plugin(portable::app_paths_plugin())
        .plugin(tauri_plugin_dialog::init())
        // DanyWhere: finds the log folder for the log's files and renames an
        // old handy.log before the log plugin starts the logger (`log_file`).
        .plugin(log_file::log_folder_plugin(log_folder))
        .plugin(
            LogBuilder::new()
                .level(log::LevelFilter::Trace) // Set to most verbose level globally
                // DanyWhere (user, 2026-12-12, 284 a): the plugin's lines,
                // in UTC as before, with the time to the millisecond.
                .format(|out, message, record| {
                    // DanyWhere: a line of a press that may be a key typed
                    // as such is kept, and no target takes it
                    // (`logging::held`, `danywhere_core::tapped_key_log`).
                    logging::keep_if_held(record, message);
                    out.finish(format_args!(
                        "{}",
                        logging::line(chrono::Utc::now(), record.level(), record.target(), message)
                    ))
                })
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
                        move |metadata| !logging::held(metadata) && console_filter.enabled(metadata)
                    }),
                    // File logs respect the user's settings (stored in logging::FILE_LOG_LEVEL atomic).
                    // DanyWhere: `danywhere.log` and up to nine older files of
                    // 2 MB each, for the user only (`log_file::LIMITS`).
                    Target::new(log_file_target)
                        // DanyWhere: Debug and Trace only from its own crates,
                        // libraries from Warn (`logging::file_takes`).
                        .filter(logging::file_takes),
                    // Stream logs to the webview (via the `log://log` event) so the
                    // debug panel's live log viewer can show them in real time. Only
                    // active while debug mode is on (its sole consumer), and shares the
                    // file log level so the "Log Level" setting controls verbosity.
                    Target::new(TargetKind::Webview).filter(|metadata| {
                        logging::WEBVIEW_LOG_STREAMING.load(Ordering::Relaxed)
                            && logging::file_takes(metadata)
                    }),
                ])
                .build(),
        );

    // DanyWhere: a start takes the focus from nobody by itself: a window
    // that opens takes it (`show_main_window_by_app`), a hidden start leaves
    // it where it is, with the Dock icon too ("Show in Dock" on "Always").
    #[cfg(target_os = "macos")]
    {
        builder = builder.activate_ignoring_other_apps(false);
    }

    #[cfg(target_os = "macos")]
    {
        builder = builder.plugin(tauri_nspanel::init());
    }

    // DanyWhere, Linux: what DanyWhere wrote on the primary selection and
    // the arboard `Clipboard` that serves it, one for the life of the app,
    // shared by the paste and "Add to Context" (`primary_selection`).
    #[cfg(target_os = "linux")]
    {
        builder = builder.manage(Arc::new(
            danywhere_platform::primary_selection::PrimarySelection::default(),
        ));
    }

    // Single-instance forwards CLI args to an already-running Handy and exits.
    // That would make the headless path
    // (--transcribe-file/--list-devices/--list-models) a silent no-op whenever the
    // app is already open, so skip it in headless mode and run a standalone
    // instance instead.
    if !headless_mode {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            use signal_handle::SecondStart;
            match signal_handle::second_start(&args) {
                SecondStart::Toggle { post_process } => {
                    signal_handle::send_transcription_input(app, post_process, "CLI");
                }
                SecondStart::Cancel => crate::app_ports::cancel::cancel_current_operation(app),
                // DanyWhere: a start asked to be hidden shows nothing here
                // either (`SecondStart::Hidden`).
                SecondStart::Hidden => {
                    log::info!("A second start asked to start hidden; the window stays as it is")
                }
                SecondStart::ShowWindow => {
                    // A second process was launched without remote-control flags
                    // (e.g. the binary run from a shell). On macOS, relaunching the
                    // bundle from Spotlight/Finder/Dock does not start a process —
                    // it arrives as RunEvent::Reopen below — but treat this the
                    // same way: raise the window and recreate a possibly vanished
                    // tray icon (#1948).
                    #[cfg(target_os = "macos")]
                    tray::recreate_tray_icon(app);
                    app_ports::windows::bring_back(app);
                    // DanyWhere: where the click on an update's notification
                    // didn't come, its news open now.
                    app_ports::update_announce::app_opened(app);
                }
            }
        }));
    }

    #[allow(unused_mut)]
    let mut app = builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_os::init())
        .plugin(app_ports::system_languages::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .manage(cli_args.clone())
        // DanyWhere: the settings file, opened at its first use; a one-shot
        // run from the command line only reads it (`settings_store`).
        .manage(settings_store::SettingsFileSlot::new(headless_mode))
        .manage(danywhere_core::notices::NoticeStore::default())
        // DanyWhere: the clipboard a paste puts back once the app in front
        // could pick up the dictation (`clipboard_restore`).
        .manage(danywhere_platform::platform_host::PendingRestore::default())
        // DanyWhere: the window a recording was dictated into, from the
        // capture's thread to the recording's end (`window_capture`), and the
        // "Insert Last Dictation" service's call waiting for a dictation's
        // text (`insert_service`): one each for the app, never a global.
        .manage(Arc::new(danywhere_platform::window_capture::CaptureSlot::new()))
        .manage(danywhere_platform::insert_service::WaitSlot::new())
        // DanyWhere: the window the tray's menu took the focus from, for its
        // line "Insert" (`app_ports::insert_now`).
        .manage(danywhere_platform::front_before_menu::FrontBeforeMenu::default())
        // DanyWhere: the profile of the dictation in progress, for the
        // app's edges of a dictation (`danywhere_core::app_profiles::CurrentDictation`).
        .manage(danywhere_core::app_profiles::CurrentDictation::default())
        .manage({
            // DanyWhere: the person's keyboards, read where DanyWhere's own
            // modifiers hid the release of a hold (`own_keys::held_back`).
            let state = danywhere_core::dictation_state::DictationState::default();
            if let Some(keyboards) = danywhere_platform::keyboards::keyboards() {
                state.own_keys().read_keyboards_with(keyboards);
            }
            state
        })
        // DanyWhere: the release of one of Tauri's shortcuts waits for its
        // main key to go up, read from the system on macOS (`main_key`).
        .manage(danywhere_core::main_key::MainKeyReleases::new(
            danywhere_platform::key_state::key_state(),
        ))
        // DanyWhere: the dictation between its recording's end and its
        // History entry, for History's page (`dictation_flow::in_progress`).
        .manage(danywhere_core::dictation_flow::in_progress::InProgressBoard::default())
        .manage(app_ports::key_lock::KeyLockNotices::default())
        .manage(danywhere_core::preview_hint::HintTeller::default())
        .manage(app_ports::key_hints::KeyHints::default())
        // DanyWhere: what is printed on the keyboard's keys, for every
        // combination shown (`key_combo::key_labels`).
        .manage(danywhere_core::key_combo::key_labels::KeyboardNow::default())
        // DanyWhere: the workflows of the keys, worked out at a change of
        // the settings (`shortcut::profile_sync::work_out_workflows`).
        .manage(Arc::new(danywhere_core::workflow::KeptWorkflows::new()))
        .manage(app_ports::workflow_circle::Told::default())
        .manage(danywhere_core::circle_sign::CircleNumbers::default())
        .manage(danywhere_core::circle_sign::CircleTeller::default())
        // DanyWhere: "Report a problem" reads the helper's devices on one
        // thread at a time.
        .manage(app_ports::problem_report::DevicesRead::default())
        .setup(move |app| {
            // DanyWhere: the keys taken from typing are only on loan
            // (`shortcut::lease`).
            app.manage(shortcut::lease::for_app(app.handle()));
            // DanyWhere, Linux: the system's facts for the settings' defaults
            // (see the start of `run`), first of all here, where GTK can say
            // whether the overlay shows through the layer shell. A one-shot
            // run from the command line makes no overlay and doesn't ask.
            #[cfg(target_os = "linux")]
            {
                let layer_shell = !headless_mode && overlay::layer_shell_found();
                let mut facts = settings_store::system_facts_here(layer_shell);
                // Whether this session lets a request read the primary
                // selection (not GNOME's Wayland): where it doesn't, the
                // collected context's keys come without a combination and
                // "End Without Inserting" keeps its own, until a start in a
                // session that reads (`context_keys::migrate`). A one-shot
                // run doesn't ask.
                if !headless_mode {
                    let offered = danywhere_platform::primary_selection::offered();
                    facts.selection_on_request = Some(offered);
                    log::info!("Primary selection readable on request: {offered}");
                }
                danywhere_core::settings::set_system_facts(facts);
                log::info!("Overlay: layer shell found: {layer_shell}");
            }
            log::info!("DanyWhere {}", *build_info::VERSION_WITH_COMMIT);
            // DanyWhere: whether the coordinator or the workflow's rules
            // decide a dictation, before anything reads the settings.
            coordinator_effects::choose_who_decides(app.handle());
            #[cfg(target_os = "windows")]
            log::info!(
                "Vulkan layer policy: VK_LOADER_LAYERS_DISABLE={:?}, DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS={}",
                std::env::var_os("VK_LOADER_LAYERS_DISABLE"),
                danywhere_core::env_vars::env_flag_enabled("DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS"),
            );
            #[cfg(target_os = "linux")]
            log::info!(
                "GTK backend: GDK_BACKEND={:?}, DANYWHERE_GDK_BACKEND={:?} (set from: {})",
                std::env::var_os("GDK_BACKEND"),
                danywhere_core::env_vars::env_var_os("DANYWHERE_GDK_BACKEND"),
                danywhere_platform::utils::gdk_backend_set_by(),
            );
            #[cfg(target_os = "linux")]
            log::info!(
                "Gamescope WSI layer policy: DISABLE_GAMESCOPE_WSI={:?} (set by Handy: {})",
                std::env::var_os("DISABLE_GAMESCOPE_WSI"),
                danywhere_platform::utils::gamescope_wsi_disabled_by_handy(),
            );
            danywhere_platform::system_languages::log_system_languages();
            log_file::log_adoption();
            // The lists of common words the choice of the collected context's
            // names reads (`known_terms_choice::set_common_words`), out of
            // the folder the package put among the resources; handed over
            // before any post-processing, which comes after `setup`.
            match app.path().resource_dir() {
                Ok(resources) => danywhere_core::known_terms_choice::set_common_words(Box::new(
                    danywhere_storage::common_words::Folder::in_resources(&resources),
                )),
                Err(error) => log::warn!(
                    "No resource folder for the common words ({error}): the collected context's names are chosen without them"
                ),
            }

            specta_builder.mount_events(app);

            // Headless one-shot path (`--transcribe-file` / `--list-devices` /
            // `--list-models`): initialize only what transcription needs — the
            // store/paths plugins, the model + transcription managers and the
            // speech helper — then run on a thread of its own and exit. Deliberately skips the window, tray, overlay, audio
            // recorder (so it never opens the mic, even with always_on_microphone),
            // signal handlers, and autostart that initialize_core_logic sets up.
            if headless_mode {
                let app_handle = app.handle().clone();
                let events = app_events::sink(&app_handle);
                let paths = app_handle.state::<danywhere_core::app_paths::AppPaths>();
                let model_manager = Arc::new(
                    ModelManager::new(
                        &paths,
                        events.clone(),
                        app_managers::settings_file(&app_handle),
                    )
                    .expect("Failed to initialize model manager"),
                );
                // DanyWhere: the speech helper, for the transcription host and
                // for `--list-devices`, which lists the devices it sees.
                let speech_helper = app_managers::speech_helper(&app_handle, &paths);
                app_handle.manage(speech_helper.clone());
                let transcription_manager = Arc::new(
                    danywhere_transcription::transcription::TranscriptionManager::new(
                        model_manager.clone(),
                        events,
                        app_managers::transcription_host(
                            &app_handle,
                            &speech_helper,
                            &model_manager,
                        ),
                    )
                    .expect("Failed to initialize transcription manager"),
                );
                app_handle.manage(model_manager);
                app_handle.manage(transcription_manager);

                let handle = app_handle.clone();
                let args = cli_args.clone();
                std::thread::spawn(move || {
                    let code = headless::run_headless_guarded(|| headless::run_headless_transcription(&handle, &args));
                    // Let the model go before exit, which ends the speech
                    // helper's process.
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

            // DanyWhere: a version kept for the start after a Quit is
            // installed first, before a window opens or a key is
            // registered (`app_ports::update_install::at_start`), and the
            // app starts again as it; else it waits as loaded.
            app_ports::update_install::at_start(app.handle());

            // DanyWhere: the user's theme file, written if it is missing before
            // the first window loads it (theme_file.rs).
            theme_file::init(app.handle());
            // DanyWhere: the user's sound file, written if it is missing
            // (sound_file.rs).
            danywhere_audio::sound_file::init(&app.state::<danywhere_core::app_paths::AppPaths>());

            // DanyWhere: whether one of its windows is in use, from its
            // first use on (`app_ports::package_replaced`).
            app_ports::package_replaced::keep_window_use(app.handle());
            // DanyWhere: which window shows what, and the windows a Quit
            // waits for.
            app_ports::windows::keep(app.handle());
            app.manage(danywhere_core::quit::WindowsSaving::default());

            // DanyWhere: the main window; the settings window is made the
            // first time somebody asks for it (`app_ports::windows`).
            app_ports::main_window::make(app.handle())?;

            let mut settings = get_settings(app.handle());

            // CLI --debug flag overrides debug_mode and log level (runtime-only, not persisted)
            if cli_args.debug {
                settings.debug_mode = true;
                settings.log_level = danywhere_core::settings::LogLevel::Trace;
            }

            let tauri_log_level = log_file::plugin_level(settings.log_level);
            let file_log_level: log::Level = tauri_log_level.into();
            // Store the file log level in the atomic for the filter to use
            logging::FILE_LOG_LEVEL.store(file_log_level.to_level_filter() as u8, Ordering::Relaxed);
            logging::init_third_party_level();
            // Only forward logs to the webview while debug mode is on (the live log
            // viewer is the sole consumer and only exists in debug mode). This also
            // honors the runtime `--debug` override applied to `settings` above.
            // The async runtime was built at the start of `run`: its Trace logs
            // would otherwise re-enter spawn() mid-init and deadlock.
            logging::WEBVIEW_LOG_STREAMING.store(settings.debug_mode, Ordering::Relaxed);
            let app_handle = app.handle().clone();
            app.manage(coordinator_effects::app_coordinator(app_handle.clone()));
            // DanyWhere: the browser sign-in in progress, and ChatGPT's
            // session for the requests through its plan.
            app.manage(post_process_signin::sign_ins::SignIns::default());
            app.manage(post_process_signin::app_side::SignInApp(
                std::sync::Arc::new(app_ports::AppSide::of(&app_handle)),
            ));
            app.manage(post_process_signin::session::PlanSession::new(
                std::sync::Arc::new(post_process_signin::app_side::AppSessionStore::new(
                    app_handle.clone(),
                )),
                post_process_signin::chatgpt::TOKEN.to_string(),
            ));
            // DanyWhere: OpenRouter's tier asked again by itself, in a thread
            // of its own, first shortly after the start.
            post_process_signin::openrouter_tier::start(app_handle.clone());
            // DanyWhere: a connection stored by an earlier version loses the
            // free models that are no longer asked.
            post_process_signin::app_side::drop_retired_free_models_at_start(&app_handle);
            // DanyWhere: the sign-in to a Sharplight server from the app and
            // the key pasted for it, both in the sign-in file; a key that
            // settings of an earlier build held moves there first.
            server_signin::app::move_pasted_key_at_start(&app_handle);
            server_signin::app::install(&app_handle);

            initialize_core_logic(&app_handle);
            // DanyWhere: loading and installing updates, after the
            // coordinator and History's jobs it keeps out of the way of.
            app_ports::update_install::manage(&app_handle);
            // DanyWhere: a package Homebrew, apt or dnf replaced while it
            // runs: DanyWhere starts again as it once nothing runs.
            app_ports::package_replaced::start(&app_handle);

            // DanyWhere: what opening the settings file found (a file set
            // aside, settings from a backup or the factory), as a notice.
            settings_store::report_opened(&app_handle);
            // DanyWhere: a chosen speech model DanyWhere doesn't run any
            // more (the user's 173 a), as a notice.
            commands::models::report_dropped_choices(&app_handle);
            // DanyWhere: the package for another processor, once per
            // version, as a notice (`package_fit`).
            app_ports::package_fit::report_at_start(&app_handle);
            // DanyWhere: the speech helper's language detector, for an
            // installation that has none yet, in a thread of its own.
            app_managers::fetch_due_language_identifier(&app_handle.state::<Arc<ModelManager>>());

            // Secure Input monitor (macOS): detects stuck secure input that
            // silently blocks keyed shortcuts, warns the user, and activates
            // the Carbon fallback. See secure_input.rs and issue #1578.
            app_ports::secure_input::init(&app_handle);

            // DanyWhere: the layout of the keyboard, for the names of the keys
            // in the windows, now and at each switch.
            app_ports::key_labels::follow(&app_handle);

            // DanyWhere: "Insert Last Dictation", a macOS service that inserts
            // the last dictation without Accessibility (insert_service.rs).
            danywhere_platform::insert_service::register(app_ports::platform::host(&app_handle));
            danywhere_platform::insert_service::sync_dictation_service_shortcuts(&app_ports::AppSide::of(&app_handle));

            // DanyWhere: an input method of DanyWhere's own, macOS's way of
            // inserting once its source is added (input_method/platform).
            #[cfg(target_os = "macos")]
            danywhere_platform::input_method::platform::start(
                &app_ports::platform::host(&app_handle),
                &app_handle.state::<danywhere_core::app_paths::AppPaths>(),
            );
            // DanyWhere: the end shortcuts it catches without Accessibility
            // (shortcut/input_method_keys.rs).
            #[cfg(target_os = "macos")]
            {
                shortcut::input_method_keys::listen(&app_handle);
                // The factory ends that press a key follow the input source
                // without Accessibility; asked off the main thread.
                let app = app_handle.clone();
                std::thread::spawn(move || {
                    shortcut::input_method_keys::follow_input_method(&app, None)
                });
            }

            // Populate the overlay-enabled cache from initial settings so the
            // audio path (overlay::emit_levels, called ~24 Hz during recording)
            // can do a single atomic load instead of reading the Tauri store.
            // Kept in sync by commands::app_settings::change_overlay_style_setting.
            overlay::update_overlay_enabled_cache(
                settings.overlay_style != danywhere_core::settings::OverlayStyle::None,
            );

            // DanyWhere: the speech helper lists its devices on a background
            // thread: its first start after an update opens the GPU's driver.
            // The list is kept; the log's line and `--list-devices` read it.
            let devices_app_handle = app_handle.clone();
            std::thread::spawn(move || {
                // They say whether this computer has a GPU for speech
                // (`speech_devices`).
                if let Some(speech) = devices_app_handle.try_state::<app_managers::SpeechHelper>() {
                    app_managers::report_speech_devices(&speech);
                }
            });

            // DanyWhere: the shortcuts, registered by the app itself once
            // onboarding is complete and the permissions are there, so that
            // dictating no longer depends on the main window's page getting
            // through its start script (2026-12-06: a hidden page that
            // didn't left the app without shortcuts). After the Secure
            // Input monitor, whose state registering needs.
            shortcut::register_at_start(&app_handle);

            // DanyWhere: the Dock's Quit and a log-out have the window save
            // first, as every Quit does.
            app_ports::quit::hear_the_system(&app_handle);

            // Hide tray icon if --no-tray was passed
            if cli_args.no_tray {
                tray::set_tray_visibility(&app_handle, false);
            }

            // Show main window only if not starting hidden.
            // CLI --start-hidden flag overrides the setting.
            // But if permission onboarding is required, always show the window.
            let should_hide = cli_args.starts_hidden(settings.start_hidden);
            let should_force_show = app_ports::main_window::should_force_show_permissions_window(&app_handle);

            // If start_hidden but tray is disabled, we must show the window
            // anyway. Without a tray icon, the dock is the only way back in.
            // Keep in sync with `app_ports::main_window::apply_startup_activation_policy` (macOS).
            let tray_available = app_ports::window_close::tray_icon_on(&app_handle, &settings);
            if should_force_show || !should_hide || !tray_available {
                app_ports::windows::start_shows(&app_handle);
                app_ports::main_window::show_main_window_by_app(&app_handle);
            }

            Ok(())
        })
        // DanyWhere: a window's page loaded anew (a reload, a web process
        // that ended and was loaded again) holds nothing typed.
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                app_ports::package_replaced::page_gone(webview.app_handle(), webview.label());
                app_ports::windows::page_gone(webview.app_handle(), webview.label());
            }
        })
        .on_window_event(|window, event| match event {
            // DanyWhere: closing closes the window only, whichever way it
            // was asked for; dictating goes on
            // (`danywhere_core::window_close`).
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                app_ports::window_close::closed(window.app_handle(), window.label());
            }
            // DanyWhere: which window is in front, and whether somebody works
            // in one, for the restart into a package replaced on disk.
            tauri::WindowEvent::Focused(focused)
                if danywhere_core::app_windows::is_own(window.label()) =>
            {
                app_ports::windows::focused(window.app_handle(), window.label(), *focused);
                if *focused {
                    app_ports::key_labels::look_again(window.app_handle());
                }
                app_ports::package_replaced::window_heard(
                    window.app_handle(),
                    danywhere_core::updates::replaced::WindowSignal::Focused,
                );
            }
            // DanyWhere: a window that is gone holds nothing typed.
            tauri::WindowEvent::Destroyed => {
                app_ports::package_replaced::page_gone(window.app_handle(), window.label());
            }
            tauri::WindowEvent::ThemeChanged(theme) => {
                log::info!("Theme changed to: {:?}", theme);
                if window.label() == "main" {
                    if let Some(kept) = window.app_handle().try_state::<tray::KeptTheme>() {
                        kept.keep(*theme);
                    }
                }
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
    app_ports::main_window::apply_startup_activation_policy(&mut app, headless_mode);

    app.run(|app, event| match &event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            // Fired when the already-running bundle is launched again from
            // Spotlight/Finder or the Dock icon is clicked. If no window
            // shows, the user is likely looking for a tray icon that
            // vanished (#1948): recreate it. When one is already visible
            // this is just a focus request and the tray is left alone.
            let window_visible = app_ports::main_window::own_windows(app)
                .iter()
                .any(|window| window.visible);
            if !window_visible {
                tray::recreate_tray_icon(app);
            }
            app_ports::windows::bring_back(app);
            // DanyWhere: where the click on an update's notification didn't
            // come (macOS activates the app instead), its news open now.
            app_ports::update_announce::app_opened(app);
        }
        // DanyWhere: once the app ends, a package replaced on disk restarts
        // nothing (`app_ports::package_replaced::app_ends`).
        // The restart's own end has an exit code of its own; one a restart
        // given up asked for doesn't happen.
        tauri::RunEvent::ExitRequested { code, api, .. } => {
            app_ports::package_replaced::on_exit_requested(app, *code, || api.prevent_exit());
        }
        // DanyWhere: the local model's server is a process of its own.
        tauri::RunEvent::Exit => {
            app_ports::package_replaced::app_ends(
                app,
                danywhere_core::updates::replaced::Ending::Other,
            );
            // DanyWhere: on macOS an end of the system's that wasn't put
            // off (`app_ports::quit::hear_the_system`) comes here without
            // DanyWhere's own Quit; what waits for the Quit is installed
            // first (`app_ports::update_install::at_exit`).
            app_ports::update_install::at_exit(app);
            end_of_app(app);
        }
        // No transcription teardown on exit: the speech helper's processes
        // exit by themselves as soon as this process's end of their stdin
        // closes. Waiting on an unload here could block quitting behind a hung
        // model load.
        _ => {}
    });
}
