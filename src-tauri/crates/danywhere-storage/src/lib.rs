//! DanyWhere's storage adapter: the History database (entries, their
//! versions, the window and selection they were dictated in, search), the
//! recording files it keeps (Ogg Opus, older WAV), the settings file
//! (`settings_disk`), the collected context's file (`context_file`), the
//! lists of common words beside the program (`common_words`) and
//! reading a profile's file to import (`profile_file`).
//!
//! An adapter of the backend's layers (core < adapters < app): it builds on
//! danywhere-core and implements the core's History ports
//! (`dictation_context::EarlierDictations`, and `job_history::JobHistory`
//! for the background jobs) on [`history::HistoryManager`].
//! Nothing here knows Tauri, the operating system or the app.

pub mod common_words;
pub mod context_file;
pub mod context_piece_history;
pub mod dictation_history;
pub mod dictation_record_history;
mod earlier_run;
pub mod editor_file;
pub mod failed_step_history;
pub mod history;
pub mod history_clear;
pub mod history_context;
pub mod history_open;
pub mod history_places;
pub mod history_query;
pub mod history_stack;
pub mod job_history;
pub mod latest_dictation;
#[cfg(test)]
mod log_capture;
mod private_file;
pub mod profile_file;
pub mod recording;
pub mod recordings_limit;
pub mod recordings_without_entry;
pub mod reset_backup;
pub mod save_queue;
pub mod selection_history;
pub mod sent_recording_history;
pub mod settings_disk;
pub mod text_piece_history;
pub mod workflows_file;
