//! DanyWhere: the dictation under way when the app ends (`RunEvent::Exit`,
//! whoever ends it: ⌘Q, the tray, the Dock's Quit, a log-out, a signal).
//!
//! - **A recording that shows** still lies in the recorder's memory only:
//!   it is ended and saved as every recording is, with the note the next
//!   start makes its History entry from
//!   (`HistoryManager::keep_recordings_without_entry`), where it waits to be
//!   transcribed. A recording cut for a spoken instruction gives two, the
//!   text's and the instruction's, so that neither is taken for the other.
//! - **A stopped recording** is saved by its flow, in the background: its
//!   audio gets as long to reach the disk as History gets for its entry.
//! - A secret recording (a hold shortcut's key that may still be a tap) and
//!   a cancelled dictation leave nothing, as they do without the app's end.

use std::time::Duration;

use super::in_progress::DictationNote;
use crate::settings::AppSettings;
use crate::transcription_coordinator::DictationPhase;

/// How often it looks.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// The app as its end needs it.
pub trait EndingApp {
    /// How far the dictation is, as the coordinator published it.
    fn phase(&self) -> DictationPhase;
    fn settings(&self) -> AppSettings;
    /// Ends the recording that runs and hands over its audio, the text
    /// before a cut first, then what was recorded since, each empty where
    /// nothing was heard. `None`: none runs, or its flow is ending it.
    fn take_recording(&self) -> Option<Vec<Vec<f32>>>;
    /// Saves `samples` with `note` beside them, before it returns; the
    /// file's name.
    fn keep(&self, samples: Vec<f32>, note: DictationNote) -> Result<String, String>;
    /// How many bytes the recording of the dictation in progress has on the
    /// disk; `None` while its flow hasn't begun to save it.
    fn saved_bytes(&self) -> Option<u64>;
    fn wait(&self, time: Duration);
}

/// Keeps the dictation under way for the next start; the recordings saved
/// here. It waits for one its flow is saving, `limit` at most.
pub fn keep_dictation(app: &impl EndingApp, limit: Duration) -> Vec<String> {
    match app.phase() {
        DictationPhase::Starting | DictationPhase::Recording { shown: true, .. } => {
            match app.take_recording() {
                Some(sections) => keep_sections(app, sections),
                // Its flow has it: the end came with the recording's own.
                None => {
                    wait_until_saved(app, limit);
                    Vec::new()
                }
            }
        }
        DictationPhase::Processing {
            cancelled: false, ..
        } => {
            wait_until_saved(app, limit);
            Vec::new()
        }
        DictationPhase::Idle
        | DictationPhase::Inserting
        | DictationPhase::Recording { shown: false, .. }
        | DictationPhase::Processing {
            cancelled: true, ..
        } => Vec::new(),
    }
}

fn keep_sections(app: &impl EndingApp, sections: Vec<Vec<f32>>) -> Vec<String> {
    let note = DictationNote::of_cut_short(&app.settings());
    let mut kept = Vec::new();
    for samples in sections.into_iter().filter(|samples| !samples.is_empty()) {
        match app.keep(samples, note.clone()) {
            Ok(name) => {
                log::info!("The app ends during a recording: kept as {name} for the next start");
                kept.push(name);
            }
            Err(e) => {
                log::error!("The app ends during a recording, which couldn't be saved: {e}");
            }
        }
    }
    kept
}

/// Until the recording its flow saves in the background is on the disk: its
/// file, empty from the start, no longer grows. `limit` at most.
fn wait_until_saved(app: &impl EndingApp, limit: Duration) {
    let mut before = None;
    let mut waited = Duration::ZERO;
    loop {
        let now = app.saved_bytes().filter(|bytes| *bytes > 0);
        if now.is_some() && now == before {
            return;
        }
        if waited >= limit {
            log::warn!("The recording that ended last wasn't seen on the disk within {limit:?}; the app ends");
            return;
        }
        before = now;
        app.wait(LOOK_EVERY);
        waited += LOOK_EVERY;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;
    use crate::transcription_coordinator::FlowStep;
    use std::cell::{Cell, RefCell};

    const LIMIT: Duration = Duration::from_secs(1);

    const RECORDING: DictationPhase = DictationPhase::Recording {
        locked: true,
        shown: true,
    };
    const PROCESSING: DictationPhase = DictationPhase::Processing {
        step: FlowStep::Transcribing,
        cancelled: false,
    };

    #[derive(Default)]
    struct Fake {
        phase: Cell<DictationPhase>,
        /// `None`: the flow has the recording.
        sections: RefCell<Option<Vec<Vec<f32>>>>,
        kept: RefCell<Vec<(Vec<f32>, DictationNote)>>,
        /// What each look at the disk finds, the last one for good.
        on_disk: RefCell<Vec<Option<u64>>>,
        waited: Cell<Duration>,
        full_disk: bool,
        server: bool,
    }

    impl EndingApp for Fake {
        fn phase(&self) -> DictationPhase {
            self.phase.get()
        }
        fn settings(&self) -> AppSettings {
            let mut settings = get_default_settings();
            if self.server {
                settings.server_address = "wss://dictation.example".into();
            }
            settings.server_enabled = self.server;
            settings
        }
        fn take_recording(&self) -> Option<Vec<Vec<f32>>> {
            self.sections.take()
        }
        fn keep(&self, samples: Vec<f32>, note: DictationNote) -> Result<String, String> {
            if self.full_disk {
                return Err("no space left".into());
            }
            self.kept.borrow_mut().push((samples, note));
            Ok(format!("handy-{}.opus", self.kept.borrow().len()))
        }
        fn saved_bytes(&self) -> Option<u64> {
            let mut looks = self.on_disk.borrow_mut();
            if looks.len() > 1 {
                looks.remove(0)
            } else {
                looks.first().copied().flatten()
            }
        }
        fn wait(&self, time: Duration) {
            self.waited.set(self.waited.get() + time);
        }
    }

    fn in_phase(phase: DictationPhase, sections: &[&[f32]]) -> Fake {
        Fake {
            phase: Cell::new(phase),
            sections: RefCell::new(Some(sections.iter().map(|s| s.to_vec()).collect())),
            ..Fake::default()
        }
    }

    #[test]
    fn a_running_recording_is_kept_for_the_next_start() {
        for phase in [
            DictationPhase::Starting,
            RECORDING,
            DictationPhase::Recording {
                locked: false,
                shown: true,
            },
        ] {
            let app = in_phase(phase, &[&[0.1, 0.2]]);
            assert_eq!(keep_dictation(&app, LIMIT), ["handy-1.opus"], "{phase:?}");
            let kept = app.kept.take();
            assert_eq!(kept[0].0, [0.1, 0.2]);
            assert_eq!(kept[0].1.text, None);
            assert_eq!(app.waited.get(), Duration::ZERO, "nothing to wait for");
        }
    }

    #[test]
    fn the_text_and_the_spoken_instruction_are_kept_apart() {
        let app = in_phase(RECORDING, &[&[0.1], &[0.2, 0.3]]);
        assert_eq!(keep_dictation(&app, LIMIT).len(), 2);
        let kept: Vec<_> = app.kept.take().into_iter().map(|(s, _)| s).collect();
        assert_eq!(kept, [vec![0.1], vec![0.2, 0.3]]);
    }

    #[test]
    fn a_section_without_audio_leaves_no_recording() {
        let app = in_phase(RECORDING, &[&[], &[0.2]]);
        assert_eq!(keep_dictation(&app, LIMIT).len(), 1);
        assert_eq!(app.kept.take()[0].0, [0.2]);
        // Nobody spoke yet: nothing to keep, and nothing to wait for.
        let app = in_phase(RECORDING, &[&[]]);
        assert!(keep_dictation(&app, LIMIT).is_empty());
        assert_eq!(app.waited.get(), Duration::ZERO);
    }

    /// History's line "Sent" may not say "nothing" where the live words
    /// came from a server.
    #[test]
    fn the_note_says_whether_a_server_was_in_use() {
        for server in [true, false] {
            let app = Fake {
                server,
                ..in_phase(RECORDING, &[&[0.1]])
            };
            keep_dictation(&app, LIMIT);
            assert_eq!(app.kept.take()[0].1.server_in_use, Some(server));
        }
    }

    #[test]
    fn the_note_says_that_nothing_was_transcribed_of_either_section() {
        let app = in_phase(RECORDING, &[&[0.1], &[0.2]]);
        keep_dictation(&app, LIMIT);
        let kept: Vec<_> = app.kept.take();
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|(_, note)| note.not_transcribed));
    }

    #[test]
    fn a_secret_recording_a_cancelled_dictation_and_none_leave_nothing() {
        for phase in [
            DictationPhase::Idle,
            DictationPhase::Inserting,
            DictationPhase::Recording {
                locked: false,
                shown: false,
            },
            DictationPhase::Processing {
                step: FlowStep::Transcribing,
                cancelled: true,
            },
        ] {
            let app = in_phase(phase, &[&[0.1]]);
            assert!(keep_dictation(&app, LIMIT).is_empty(), "{phase:?}");
            assert!(app.kept.take().is_empty());
            assert!(app.sections.take().is_some(), "left alone in {phase:?}");
            assert_eq!(app.waited.get(), Duration::ZERO);
        }
    }

    /// Its flow writes it in the background: begun, part of it, all of it.
    #[test]
    fn a_stopped_recording_gets_the_time_to_reach_the_disk() {
        let app = Fake {
            on_disk: RefCell::new(vec![None, Some(0), Some(400), Some(900), Some(900)]),
            ..in_phase(PROCESSING, &[])
        };
        assert!(keep_dictation(&app, LIMIT).is_empty(), "its flow saves it");
        assert_eq!(app.waited.get(), LOOK_EVERY * 4);
    }

    #[test]
    fn a_save_that_never_ends_holds_the_app_s_end_up_for_its_limit_only() {
        for on_disk in [None, Some(0)] {
            let app = Fake {
                on_disk: RefCell::new(vec![on_disk]),
                ..in_phase(PROCESSING, &[])
            };
            keep_dictation(&app, LIMIT);
            assert_eq!(app.waited.get(), LIMIT);
        }
    }

    /// The end shortcut's press and the app's end in the same moment: the
    /// flow has the recording already.
    #[test]
    fn a_recording_its_flow_took_first_is_waited_for() {
        let app = Fake {
            on_disk: RefCell::new(vec![None, Some(900)]),
            sections: RefCell::new(None),
            ..in_phase(RECORDING, &[])
        };
        assert!(keep_dictation(&app, LIMIT).is_empty());
        assert_eq!(app.waited.get(), LOOK_EVERY * 2);
    }

    #[test]
    fn a_full_disk_doesnt_keep_the_app_from_ending() {
        let app = Fake {
            full_disk: true,
            ..in_phase(RECORDING, &[&[0.1], &[0.2]])
        };
        assert!(keep_dictation(&app, LIMIT).is_empty());
        assert_eq!(app.waited.get(), Duration::ZERO);
    }
}
