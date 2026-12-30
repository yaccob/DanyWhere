//! DanyWhere's core: the domain model and the logic of the app, without Tauri,
//! the operating system, the network or a speech engine.
//!
//! The backend has three layers. The core (this crate) depends on nothing of
//! the others; the adapters (platform, audio, models, LLMs, storage) depend on
//! the core; the app (commands, windows, tray, wiring) depends on everything
//! below it. The core reaches the outside world only through ports (traits)
//! that the layers above implement: it starts no process and opens no file
//! or socket itself (the user's transcription hook runs in
//! `danywhere-platform`, a profile's file is read in `danywhere-storage`).
//!
//! Test helpers of this crate (fakes, `testing` modules) are compiled with
//! `cfg(any(test, feature = "test-support"))`; other crates' tests turn the
//! feature on through their dev-dependency.

pub mod accessibility_choice;
pub mod answer_limits;
pub mod app_keys;
pub mod app_paths;
pub mod app_profiles;
pub mod app_windows;
pub mod append_text;
pub mod audio_stream;
// DanyWhere: launch at login, the entry brought in line with the setting
// and logged only when it changed or failed (2026-12-16).
pub mod autostart;
pub mod back_in_place;
pub mod cancellation;
pub mod catalog;
pub mod chinese_script;
// DanyWhere: which state the workflow is in, for the overlay and the tray.
pub mod circle_sign;
pub mod claude_at_openrouter;
pub mod collected_context;
pub mod collected_pill;
pub mod context_collection;
// DanyWhere: the shortcuts of the collected context, their notices and the
// tray's number.
pub mod context_keys;
pub mod decode_policy;
pub mod delivery;
pub mod dictation_context;
// DanyWhere: the end of a dictation, from the stopped recording to its text.
pub mod dictation_flow;
pub mod dictation_key_inserts;
pub mod dictation_microphone;
// DanyWhere: where a dictation with the selected model is transcribed now,
// for the tray's line and the main window (298 b, point 3).
pub mod dictation_place;
pub mod dictation_snapshot;
// DanyWhere: what the end of a dictation runs with, read once.
pub mod dictation_start;
pub mod dictation_state;
pub mod editor_sheet;
pub mod end_keys;
// DanyWhere: what follows an end or hold shortcut, as steps (stage 1 of
// the workflows), and its prompt in a post-processing.
pub mod end_run;
pub mod end_steps;
pub mod entry_app_profile;
pub mod env_vars;
pub mod events;
// DanyWhere: the factory prompt's translations, as data.
pub mod factory_prompts;
// DanyWhere: where the request of a failed post-processing went.
pub mod failed_request;
// DanyWhere: the last post-processing of an entry that gave no text, as History shows it.
pub mod failed_step;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_app;
// DanyWhere: what a dictation's History entry keeps of its making and delivery (V6).
pub mod dictation_record;
pub mod field_dictation;
// DanyWhere: the names and terms the first setup asks for (2026-12-16).
pub mod first_terms;
// DanyWhere: the height of History's text boxes.
pub mod helper_rescue;
pub mod history_box;
// DanyWhere: an entry heard again in the parts its text pieces cut it into.
pub mod heard_again;
pub mod history_entry;
// DanyWhere: searching History.
pub mod history_places;
pub mod history_search;
// DanyWhere: versions of History entries.
pub mod history_clear;
pub mod history_keep;
pub mod history_versions;
pub mod input_method_catch;
pub mod insert_now;
pub mod insertion;
pub mod insertion_place;
pub mod instruction_keys;
// DanyWhere: History as the background jobs need it, its ports.
pub mod job_history;
pub(crate) mod json_conversion;
pub mod key_choice;
pub mod key_combo;
pub mod key_hints;
pub mod key_lock;
// DanyWhere: from what the system reports of the keys to a press, a hold time
// passed and a release, for the workflow.
pub mod key_reports;
pub mod key_sides;
pub mod key_test;
// DanyWhere: which of the word lists' terms a post-processing request
// carries.
pub mod known_terms_choice;
pub mod language_decision;
pub mod language_guess;
pub mod languages;
// DanyWhere: where a recording's live preview comes from.
pub mod live_preview;
// DanyWhere: the live overlay once a dictation's text is complete: it
// stays a moment for its last words, and nothing waits for it.
pub mod live_text_end;
pub mod llm_request;
#[cfg(any(test, feature = "test-support"))]
pub mod llm_test_server;
pub mod llm_timeouts;
// The one logger of the core's tests, and of other crates' tests that
// say what their log never holds.
#[cfg(any(test, feature = "test-support"))]
pub mod log_capture;
// DanyWhere: what a log line says of a text from outside or of a person's:
// its length and a known code, never its words (2026-12-16).
pub mod log_without_words;
// DanyWhere: the local models for post-processing as data (catalog file,
// measurements) and the rule that ranks them (2026-12-04).
pub mod local_models;
// DanyWhere: which log records the log file takes, by their origin
// (2026-12-05).
pub mod log_origin;
pub mod machinery;
// DanyWhere: a combination ends when its main key goes up (2026-12-16).
pub mod main_key;
// DanyWhere: the local model's helper's words for missing memory.
pub mod memory_shortage;
/// macOS's menu bar as values.
pub mod menu_bar;
pub mod model_choice;
pub mod model_families;
pub mod model_note;
pub mod model_places;
pub mod model_removal;
pub mod model_selection;
pub mod model_spec;
// DanyWhere: a helper an environment variable names, and which builds take it.
pub mod named_helper;
// DanyWhere: the port through which the adapters raise notices (step 1e-a).
pub mod not_set_up_notice;
pub mod notice_board;
pub mod notices;
pub mod offered_recording;
pub mod own_app;
pub mod own_keys;
pub mod package_fit;
// DanyWhere: the way a request to OpenRouter takes by what its key's
// sign-in was for, and the fields it adds to a request (2026-12-08).
pub mod openrouter_way;
pub mod overlay_follow;
pub mod overlay_look;
pub mod panic_log;
// DanyWhere: where a recording is cut for the text pieces collected while
// it ran.
pub mod piece_cuts;
// DanyWhere: how loud History's player plays a quiet recording.
pub mod places;
pub mod playback_gain;
pub mod post_process_effort;
pub mod post_process_failure;
pub mod post_process_job;
pub mod post_process_mode;
pub mod post_process_place;
pub mod post_process_providers;
pub mod post_process_setup;
pub mod post_process_stored;
pub mod post_processing;
pub mod preview_hint;
pub mod problem_report;
pub mod profile_effects;
pub mod profile_export;
pub mod profile_import_steps;
pub mod profile_import_trust;
pub mod profile_layers;
pub mod profile_redo;
pub mod profile_transfer;
pub mod profiles;
pub mod prompt_along;
pub mod prompt_frame;
pub mod prompt_library;
pub mod proxy_bypass;
/// DanyWhere's own Quit, whoever asks for it.
pub mod quit;
// DanyWhere: which engine recognizes a recording's speech, and the port for
// whole recordings.
pub mod recognition;
pub mod redaction;
pub mod reply_check;
pub mod runtime;
pub mod selected_model;
pub mod selection_request;
pub mod send_context;
// DanyWhere: a failed transcription's error with what a server got of its
// recording.
pub mod sent_recording;
// DanyWhere: the server the settings choose, a DanyWhere or a Sharplight
// server, behind the ports that ask a server.
pub mod server_choice;
// DanyWhere: a dictation whose speech model has no files on this computer,
// through the server in use alone.
pub mod server_dictation;
pub mod server_let_in;
pub mod server_model_choice;
pub mod server_offer;
pub mod server_post_process_choice;
pub mod server_protocol;
// DanyWhere: the overlay's sign that a dictation's audio goes to a server.
pub mod server_sign;
pub mod setting_choices;
pub mod setting_classes;
pub mod settings;
pub mod settings_access;
// DanyWhere: a Sharplight server as the app uses it, the second kind of
// server beside a DanyWhere server.
pub mod sharplight_server;
// DanyWhere: which of a Sharplight server's models writes or shows each
// language, from a file beside its API (the user's 242 a).
pub mod shortcut_startup;
pub mod sound_queue;
pub mod sound_type;
// DanyWhere: what a loaded speech model can do.
pub mod speech_capabilities;
pub mod speech_model_map;
// DanyWhere: a speech engine in a process of its own, as a port.
pub mod speech_engine;
// DanyWhere: why a dictation got no text from this computer's speech helper, in
// what the person can do about it.
pub mod speech_failure;
// DanyWhere: a transcript longer than anybody can say in its recording's
// time counts as nothing said.
pub mod speech_pace;
// DanyWhere: the sentence a model makes up for the quiet moment at a
// recording's end falls away.
pub mod made_up_ending;
// DanyWhere: whether this computer recognizes speech itself or only on a
// server (Intel Macs, x86_64 without AVX2; the user's 172 a).
pub mod speech_here;
// DanyWhere: a DanyWhere server as the app uses it, and the way back from
// it to this computer.
pub mod speech_server;
pub mod start_keys;
pub mod start_page;
// DanyWhere: the speech models the steps of a workflow name (2026-12-27).
pub mod step_models;
pub mod surface;
// DanyWhere: a key typed as such leaves no line in the log (2026-12-18).
pub mod tapped_key_log;
pub mod test_audio;
// DanyWhere: how a test writes a program that it starts right after, for
// the tests of every crate.
#[cfg(any(test, feature = "test-support"))]
pub mod test_program;
// DanyWhere: an address where every connection is refused and that no
// other test's server gets, for the tests of every crate.
#[cfg(any(test, feature = "test-support"))]
pub mod test_ports;
pub mod text_selection;
pub mod transcript_text;
pub mod transcription_coordinator;
pub mod transcription_result;
pub mod tray_i18n;
pub mod tray_menu;
pub mod tray_state;
pub mod typed_keys;
pub mod update_notes;
pub mod updates;
pub mod variant;
// DanyWhere: closing a window closes the window only; the Dock and the hint.
pub mod window_close;
pub mod window_fit;
// DanyWhere: how large each window shows its page (⌘+, ⌘− and ⌘0).
pub mod window_zoom;
pub mod word_check_failure;
pub mod word_list_check;
pub mod word_list_recognition;
pub mod word_lists;
pub mod words_go;
pub mod workflow;
