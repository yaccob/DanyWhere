//! DanyWhere: an unload nobody asked for and a recording that runs.
//!
//! Two unloads come without the person asking: the idle watcher's, once
//! the time "Unload Model" sets is over ([`TranscriptionManager::unload_if_idle`]),
//! and "Immediately" after a transcription
//! ([`TranscriptionManager::maybe_unload_immediately`]), which another
//! dictation's end, a History job's or a redo outside a dictation can ask
//! for while a recording runs. Neither lets a model go that a recording
//! uses: the dictation's model is kept as a use, and the preview's model,
//! which shows the recording's words, is never let go while it may. Such an
//! unload is owed ([`Owed`]) and made up for at the idle watcher's first
//! look after the recording has ended and its dictation is over (its text
//! is there and delivered, or it was cancelled), and after
//! [`OWED_AT_MOST_MS`] in any case, so that a recording that never ends by
//! a fault doesn't keep the models for ever.
//!
//! A History job ("Transcribe Again", a file) loads the model once, at its
//! beginning, and holds it from its queueing to its end (`job_active`):
//! neither unload lets the dictation's model or the models beside it go
//! while one is, past [`OWED_AT_MOST_MS`] too. Each decides under the lock
//! every load takes, as the unload after idle time does, so a job whose
//! start found the model loaded keeps it. The job's end asks for
//! "Immediately"'s unload itself, or the watcher's next look makes up for
//! the one owed; a job ends, since each of its pieces has its time limit.
//!
//! The lock of the owed unload is also the gate between the preview's
//! begin ([`TranscriptionManager::begin_preview`]) and its unload: the
//! check that no recording runs and the unload are one step against the
//! begin of the next preview, which waits for that unload and then loads
//! the model again. An unload the person asks for (the tray's "Unload
//! Model", a model deleted) goes on during a recording, as before.

use super::TranscriptionManager;
use log::info;
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, PoisonError};

/// How long an unload nobody asked for waits for a recording at most: an
/// hour, longer than any dictation is spoken.
pub(crate) const OWED_AT_MOST_MS: u64 = 60 * 60 * 1000;

/// An unload put off for a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owed {
    /// When it was due (the watcher's clock, in ms).
    since_ms: u64,
    /// Whether the dictation's model goes too; else only the models beside
    /// it, the dictation's having gone at once.
    whole: bool,
}

#[cfg(test)]
impl Owed {
    /// A whole unload due at `since_ms`.
    pub(crate) fn whole_since(since_ms: u64) -> Self {
        Self {
            since_ms,
            whole: true,
        }
    }
}

impl TranscriptionManager {
    /// Whether a recording runs: the microphone records, or a recording's
    /// live side is open, whose preview may show its words.
    pub(super) fn recording_under_way(&self) -> bool {
        (self.host.is_recording)() || self.router.is_open()
    }

    /// The owed unload, and the gate of the preview's begin and unload.
    pub(super) fn owed_unload(&self) -> MutexGuard<'_, Option<Owed>> {
        self.owed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes an unload put off at `now_ms`, keeping the earlier moment of
    /// one owed already.
    fn owe(owed: &mut Option<Owed>, now_ms: u64, whole: bool) {
        let earlier = *owed;
        *owed = Some(Owed {
            since_ms: earlier.map_or(now_ms, |owed| owed.since_ms),
            whole: whole || earlier.is_some_and(|owed| owed.whole),
        });
        if earlier.is_none() {
            info!(
                "A recording runs: the model is let go once its dictation is over{}",
                if whole { "" } else { " (the preview's)" }
            );
        }
    }

    /// The models beside the dictation's, the language identifier's and
    /// the preview's, after the dictation's model was let go: unless `in_use`
    /// says that a recording uses them (looked at again, under the gate,
    /// right before the preview's), then they are owed. The identifier's
    /// and the preview's helpers end before this returns. Whatever was owed
    /// is made up for once they are let go.
    pub(super) fn unload_beside_unless(&self, in_use: impl Fn() -> bool, now_ms: u64) {
        if !in_use() {
            if let Some(identifier) = &self.host.language {
                identifier.unload();
            }
        }
        let mut owed = self.owed_unload();
        if in_use() {
            Self::owe(&mut owed, now_ms, false);
            return;
        }
        // DanyWhere: the preview's model goes with the dictation's: after
        // the same time without use, at once after a dictation, or by hand
        // (`live_preview`).
        if let Some(preview) = &self.host.preview {
            preview.unload();
        }
        *owed = None;
    }

    /// "Immediately"'s unload after a transcription: at once, unless a
    /// recording runs, which keeps both models until its dictation is over.
    /// A History job holds them too: looked at again under the lock its
    /// load takes, so one that was queued meanwhile and found the model
    /// loaded keeps it; its own end asks for this unload again.
    pub(super) fn unload_unasked(&self) {
        let now_ms = Self::now_ms();
        if self.recording_under_way() {
            Self::owe(&mut self.owed_unload(), now_ms, true);
            return;
        }
        // Not waited for: this may run on the event loop.
        let (_letting_go, last) = {
            let _is_loading = self
                .is_loading
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.job_active() {
                return;
            }
            (
                self.unload_dictation_model(),
                self.last_activity.load(Ordering::Relaxed),
            )
        };
        self.tell_unloaded_unless_loaded_again();
        self.unload_beside_unless(
            || {
                self.recording_under_way()
                    || self.job_active()
                    || self.last_activity.load(Ordering::Relaxed) != last
            },
            now_ms,
        );
    }

    /// The idle watcher's look at an owed unload at `now_ms`: made up for
    /// once no recording runs, no dictation is under way and no History job
    /// is queued or running, or, past [`OWED_AT_MOST_MS`], once no History
    /// job is. A job holds the model from its queueing to its end, also
    /// past that limit, since it loads it only at its beginning; its end
    /// asks for the unload itself, or the next look makes it up.
    pub(super) fn make_up_for_owed_unload(&self, now_ms: u64) {
        let Some(owed) = *self.owed_unload() else {
            return;
        };
        let overdue = now_ms.saturating_sub(owed.since_ms) >= OWED_AT_MOST_MS;
        let busy = || {
            self.job_active()
                || !overdue
                    && (self.recording_under_way() || self.host.surface.dictation_in_progress())
        };
        if busy() {
            return;
        }
        // Decided as the unload after idle time is, under the lock every
        // load takes: a use that begins before the decision calls it off,
        // one that begins after it loads the model again, and the models
        // beside the dictation's stay where a use began meanwhile.
        let (letting_go, last) = {
            let is_loading = self
                .is_loading
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // A load under way is a use; the next look sees to it.
            if *is_loading || busy() {
                return;
            }
            info!(
                "Making up for the unload a recording put off{}",
                if overdue {
                    " (the recording didn't end in time)"
                } else {
                    ""
                }
            );
            let letting_go =
                (owed.whole && self.is_model_loaded()).then(|| self.unload_dictation_model());
            (letting_go, self.last_activity.load(Ordering::Relaxed))
        };
        if letting_go.is_some() {
            self.tell_unloaded_unless_loaded_again();
        }
        self.unload_beside_unless(
            || {
                self.job_active()
                    || !overdue
                        && (self.recording_under_way()
                            || self.last_activity.load(Ordering::Relaxed) != last)
            },
            now_ms,
        );
        if let Some(letting_go) = letting_go {
            letting_go.wait();
        }
    }
}
