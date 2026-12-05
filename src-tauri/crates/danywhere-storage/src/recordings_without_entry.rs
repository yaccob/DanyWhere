//! DanyWhere: recordings that no History entry names. A dictation's
//! recording is saved as soon as its recording stops, and its entry only
//! once it is transcribed and post-processed
//! (`dictation_flow::finish_dictation`). A dictation cancelled in between
//! deletes its recording ([`HistoryManager::discard_recording`]); one cut
//! off by a quit, a crash or an update's restart leaves it behind.

use crate::history::{remove_recording_file, HistoryManager};

impl HistoryManager {
    /// Deletes the recording `file_name` of a dictation that was cancelled
    /// before an entry named it, if it is there; whether it is gone.
    pub fn discard_recording(&self, file_name: &str) -> bool {
        remove_recording_file(self.recordings_dir(), file_name)
    }
}
