//! A version is known again by its text and its steps' times
//! (`history_versions::named`), so every entry a window is told of or reads
//! has to carry them exactly as the database gives them later: else ✨ would
//! find a version gone that is there.

use std::sync::Arc;

use danywhere_core::events::{testing::RecordingSink, CoreEvent, HistoryChange};
use danywhere_core::history_entry::{HistoryEntry, TranscribedWith};
use danywhere_core::history_versions::named::{VersionAt, VersionName};
use danywhere_core::history_versions::{
    NewTranscription, PostProcessTarget, PostProcessed, SaveVersionMode, StepServer,
};
use danywhere_core::settings::RecordingStorageLimit;

use super::undo_tests::entry;
use crate::history::HistoryManager;

struct Window {
    history: HistoryManager,
    events: Arc<RecordingSink>,
    _dir: tempfile::TempDir,
}

impl Window {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(RecordingSink::default());
        let history = HistoryManager::open_without_flushes(
            dir.path(),
            events.clone(),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .expect("open history");
        Self {
            history,
            events,
            _dir: dir,
        }
    }

    /// Every version of `shown`, as the window has it, is where it shows it.
    fn finds(&self, shown: &HistoryEntry, what: &str) {
        let now = entry(&self.history, shown.id).expect("the entry").versions;
        assert_eq!(shown.versions.len(), now.len(), "{what}");
        for index in 0..now.len() {
            // Through the window and back.
            let name = serde_json::to_string(&VersionName::of(&shown.versions, index)).unwrap();
            let name: VersionName = serde_json::from_str(&name).unwrap();
            assert_eq!(name.place_in(&now), Ok(index as u32), "{what}, {index}");
        }
    }

    /// The same of what the window was told last, and of what it was
    /// answered.
    fn told(&self, answered: &HistoryEntry, what: &str) {
        self.finds(answered, what);
        let told = self.events.take().into_iter().rev().find_map(|e| match e {
            CoreEvent::History(
                HistoryChange::Added { entry } | HistoryChange::Updated { entry },
            ) if entry.id == answered.id => Some(entry),
            _ => None,
        });
        self.finds(&told.expect("told"), what);
    }
}

fn processed(text: &str) -> PostProcessed {
    PostProcessed {
        text: text.into(),
        prompt: Some("Fix it".into()),
        prompt_name: Some("Grammar".into()),
        spoken_instruction: true,
        ..Default::default()
    }
}

#[test]
fn what_a_window_is_told_names_what_the_database_has() {
    let window = Window::new();
    let history = &window.history;
    for (round, server) in [None, Some(StepServer::ran(Some("home".into())))]
        .into_iter()
        .enumerate()
    {
        for own in [None, Some(" Written.\r\n"), Some("  ")] {
            let what = |step: &str| format!("{step}, round {round}, {own:?}");
            let made_with = || TranscribedWith {
                model: Some("a-model".into()),
                server: server.clone(),
                ..Default::default()
            };
            let made = history
                .save_entry(
                    "a.opus".into(),
                    " spoken  words\n".into(),
                    own.is_some(),
                    own.map(processed),
                    made_with(),
                )
                .expect("save");
            let id = made.id;
            window.told(&made, &what("made"));
            for target in [PostProcessTarget::InPlaceOfAiTop, PostProcessTarget::OnTop] {
                let done = history
                    .store_post_processing(id, target, processed(" Redone. "))
                    .expect("wand");
                window.told(&done.entry, &what("wand"));
            }
            let counted = history.count_text_pieces_on_top(id, 2).expect("count");
            window.told(&counted, &what("pieces counted"));
            for mode in [SaveVersionMode::New, SaveVersionMode::Replace] {
                let shown = entry(history, id).unwrap().versions;
                let top = VersionName::of(&shown, shown.len() - 1);
                let text = format!("  mine {mode:?} ");
                let saved = history.save_version(id, top, &text, mode).expect("save");
                window.told(&saved, &what("corrected"));
            }
            let again = history
                .add_transcription(
                    id,
                    NewTranscription {
                        text: " heard again ".into(),
                        model: Some("another".into()),
                        server: server.clone(),
                        ..Default::default()
                    },
                )
                .expect("again");
            window.told(&again, &what("transcribed again"));
            let anew = history
                .update_transcription(
                    id,
                    "anew ".into(),
                    own.map(Into::into),
                    None,
                    made_with(),
                    true,
                )
                .expect("anew");
            window.told(&anew, &what("anew"));
        }
    }
    let file = history
        .save_file_entry("f.opus".into(), "talk.mp3".into())
        .expect("file");
    window.told(&file, "a file");
    // A page reads the same as one entry does.
    let page = danywhere_core::runtime::block_on(history.get_history_entries(None, None))
        .expect("the page");
    assert_eq!(page.entries.len(), 7);
    page.entries
        .iter()
        .for_each(|one| window.finds(one, "read"));
}
