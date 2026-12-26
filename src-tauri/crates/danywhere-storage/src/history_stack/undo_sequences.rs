//! Long random sequences of what a person does with the versions of an entry
//! (delete, "Undo" in any order, the ten seconds over, the wand, a
//! correction, another place, transcribed again, a clearing taken back, the
//! entry deleted and back), held after every step to a plain model: a list
//! that keeps a deleted version at its place, only marked as gone. The window
//! that asks for it may show the entry as it was some steps ago.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_clear::{ClearRequest, ClearScope};
use danywhere_core::history_entry::TranscribedWith;
use danywhere_core::history_versions::deleted::DeletedVersion;
use danywhere_core::history_versions::named::VersionName;
use danywhere_core::history_versions::{
    AiStepDetails, HistoryVersion, NewTranscription, PostProcessTarget, PostProcessed,
    SaveVersionMode, VersionAuthor, VersionStep,
};
use danywhere_core::settings::{RecordingStorageLimit, LOCAL_MODEL_PROVIDER_ID as LOCAL_PROVIDER};

use super::undo_tests::{entry, through_the_window, whole};
use crate::history::HistoryManager;
use crate::history_clear::clearings::Clearings;

/// xorshift64*: the same numbers on every system and every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % limit
    }
}

/// What every text here begins with, so that a file is searched once for all.
const MARK: &[u8] = b"zq";

#[derive(Clone, Debug)]
struct Item {
    key: usize,
    text: String,
    ai: bool,
    gone: bool,
}

/// What should hold, without a word of how it is stored.
#[derive(Default)]
struct Model {
    /// Bottom to top, the deleted ones at their places.
    items: Vec<Item>,
    /// Whether transcribing again post-processes.
    mark: bool,
    /// The deleting of the last post-processing took the mark.
    mark_taken: bool,
    /// The providers a request ever went to.
    sent_to: BTreeSet<String>,
}

impl Model {
    fn there(&self) -> Vec<&Item> {
        self.items.iter().filter(|item| !item.gone).collect()
    }

    fn texts(&self) -> Vec<String> {
        self.there().iter().map(|item| item.text.clone()).collect()
    }

    fn has_ai(&self) -> bool {
        self.there().iter().any(|item| item.ai)
    }

    fn add(&mut self, key: usize, text: &str, ai: bool) {
        if self.there().last().is_some_and(|top| top.text == text) {
            return;
        }
        self.items.push(Item {
            key,
            text: text.into(),
            ai,
            gone: false,
        });
    }

    fn delete(&mut self, index: usize) -> usize {
        let key = self.there()[index].key;
        let item = self.items.iter_mut().find(|item| item.key == key).unwrap();
        item.gone = true;
        if item.ai && self.mark && !self.has_ai() {
            self.mark = false;
            self.mark_taken = true;
        }
        key
    }

    fn undo(&mut self, key: usize) {
        let item = self.items.iter_mut().find(|item| item.key == key).unwrap();
        item.gone = false;
        if self.mark_taken && self.has_ai() {
            self.mark = true;
            self.mark_taken = false;
        }
    }

    fn set_mark(&mut self, mark: bool) {
        self.mark_taken &= !mark;
        self.mark = mark;
    }

    /// Version `from` at `to`; where a deleted one belongs then is anybody's
    /// guess, so its place is read from the answer from now on.
    fn move_to(&mut self, from: usize, to: usize) {
        let key = self.there()[from].key;
        let at = self.items.iter().position(|item| item.key == key).unwrap();
        let item = self.items.remove(at);
        let above = self.there().get(to).map(|item| item.key);
        let at = above.map_or(self.items.len(), |key| {
            self.items.iter().position(|item| item.key == key).unwrap()
        });
        self.items.insert(at, item);
    }

    /// The deleted `key` at `place` among those there.
    fn put(&mut self, key: usize, place: usize) {
        let at = self.items.iter().position(|item| item.key == key).unwrap();
        let item = self.items.remove(at);
        let above = self.there().get(place).map(|item| item.key);
        let at = above.map_or(self.items.len(), |key| {
            self.items.iter().position(|item| item.key == key).unwrap()
        });
        self.items.insert(at, item);
    }
}

/// The entry as a window shows it that hasn't heard of the last changes.
struct Seen {
    versions: Vec<HistoryVersion>,
    items: Vec<(usize, String)>,
}

impl Seen {
    fn of(history: &HistoryManager, id: i64, model: &Model) -> Self {
        Self {
            versions: entry(history, id).expect("the entry").versions,
            items: (model.there().iter())
                .map(|item| (item.key, item.text.clone()))
                .collect(),
        }
    }

    fn name(&self, index: usize) -> VersionName {
        VersionName::of(&self.versions, index)
    }

    /// Where version `index` is by now, unless it was deleted or corrected.
    fn now(&self, index: usize, model: &Model) -> Option<usize> {
        let (key, text) = &self.items[index];
        let there = model.there();
        there
            .iter()
            .position(|item| item.key == *key && item.text == *text)
    }
}

fn refused<T: std::fmt::Debug>(asked: anyhow::Result<T>, code: &str) {
    assert_eq!(asked.expect_err("refused").to_string(), code);
}

fn processed(text: &str, provider: &str) -> PostProcessed {
    PostProcessed {
        text: text.into(),
        prompt: Some("Fix it".into()),
        details: AiStepDetails {
            provider: Some(provider.into()),
            model: Some("a-model".into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// How often each provider is said in `steps`, those kept included.
fn said(steps: &[VersionStep], into: &mut BTreeMap<String, usize>) {
    for step in steps {
        let mut next = Some(step);
        while let Some(step) = next {
            if step.by == VersionAuthor::Ai {
                *into
                    .entry(step.provider.clone().unwrap_or_default())
                    .or_default() += 1;
            }
            next = step.replaced.as_deref();
        }
    }
}

/// The texts of ours the files in `dir` hold.
fn on_disk(dir: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        if !file.path().is_file() {
            continue;
        }
        let bytes = std::fs::read(file.path()).unwrap();
        let mut at = 0;
        while let Some(next) = bytes[at..].iter().position(|byte| *byte == MARK[0]) {
            at += next;
            if let Some(word) = bytes.get(at..at + 7) {
                if word.starts_with(MARK) && word[2..].iter().all(u8::is_ascii_digit) {
                    found.insert(String::from_utf8_lossy(word).into_owned());
                }
            }
            at += 1;
        }
    }
    found
}

/// What the entry says, where "Undo" of several in another order may leave
/// what the dictation itself asked for said outright instead of not at all.
fn comparable(history: &HistoryManager, id: i64) -> serde_json::Value {
    let mut whole = whole(history, id);
    if whole["own_post_process_requested"].is_null() {
        whole["own_post_process_requested"] = whole["post_process_requested"].clone();
    }
    whole
}

/// `whole` without where the requests of deleted versions are kept: those of
/// one gone for good may move to another version, said once all the same.
fn without_kept(mut whole: serde_json::Value) -> serde_json::Value {
    for version in whole["versions"].as_array_mut().unwrap() {
        for step in version["steps"].as_array_mut().unwrap() {
            step.as_object_mut().unwrap().remove("replaced");
        }
    }
    whole
}

struct Notice {
    key: usize,
    deleted: DeletedVersion,
}

/// While its entry is hidden no version comes back.
fn away(history: &HistoryManager, id: i64, notices: &[Notice]) {
    assert!(entry(history, id).is_none());
    for notice in notices {
        let back = history
            .restore_version(id, &notice.deleted, notices.last().map(|n| &n.deleted))
            .unwrap();
        assert!(back.is_none());
    }
}

#[test]
fn any_sequence_leaves_what_a_plain_list_says() {
    (1..=16).for_each(run);
}

#[test]
#[ignore = "takes a minute: for a change to the versions' Undo"]
fn many_more_sequences_do_too() {
    (17..=400).for_each(run);
}

fn run(seed: u64) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(
        HistoryManager::open_without_flushes(
            dir.path(),
            Arc::new(RecordingSink::default()),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .expect("open history"),
    );
    let bin = Clearings::with_undo_for(
        history.clone(),
        Duration::from_secs(600),
        Arc::new(|| true),
        Arc::new(|_: &[i64]| {}),
    );
    let mut words = 0;
    let mut word = || {
        words += 1;
        format!("zq{words:05}")
    };
    let mut model = Model::default();
    let (raw, first) = (word(), word());
    let post_processed = dice.below(4) > 0;
    model.mark = dice.below(3) > 0;
    let own_ask = model.mark;
    model.add(0, &raw, false);
    if post_processed {
        model.add(1, &first, true);
        model.sent_to.insert("provider-1".into());
    }
    let id = history
        .save_entry(
            "danywhere-1.opus".into(),
            raw,
            model.mark,
            post_processed.then(|| processed(&first, "provider-1")),
            TranscribedWith::default(),
        )
        .expect("save")
        .id;
    let mut notices: Vec<Notice> = Vec::new();
    let mut moved = false;
    // The entry before the first version deleted, while nothing else came.
    let mut before = Some(comparable(&history, id));
    let mut log: Vec<String> = Vec::new();
    let mut seen = Seen::of(&history, id, &model);

    for step in 2..34 {
        // The window hears of a change sooner or later.
        if dice.below(3) > 0 {
            seen = Seen::of(&history, id, &model);
        }
        let there = model.texts();
        let mut other = true;
        match dice.below(13) {
            0..=3 => {
                let index = dice.below(seen.versions.len());
                let now = seen.now(index, &model);
                log.push(format!("delete {index}, now {now:?}"));
                let done = history.delete_version(
                    id,
                    seen.name(index),
                    notices.last().map(|n| &n.deleted),
                );
                let index = match now {
                    None => {
                        refused(done, "no_such_version");
                        continue;
                    }
                    Some(_) if there.len() == 1 => {
                        refused(done, "last_version");
                        continue;
                    }
                    Some(index) => index,
                };
                let done = done.expect("delete");
                let key = model.delete(index);
                notices.push(Notice {
                    key,
                    deleted: through_the_window(done.deleted),
                });
                other = false;
            }
            4..=6 if !notices.is_empty() => {
                let latest = notices.last().unwrap().deleted.clone();
                let notice = notices.remove(dice.below(notices.len()));
                log.push(format!("undo of {}", notice.key));
                let rest = model.texts();
                let done = history
                    .restore_version(id, &notice.deleted, Some(&latest))
                    .expect("restore")
                    .expect("there");
                if moved {
                    model.put(notice.key, done.place as usize);
                }
                model.undo(notice.key);
                let mut now = model.texts();
                let back = now.remove(done.place as usize);
                assert_eq!(now, rest, "seed {seed}: {log:?}");
                assert_eq!(
                    back,
                    notice.deleted.stack[notice.deleted.index as usize].text
                );
                other = false;
            }
            7 if !notices.is_empty() => {
                log.push("ten seconds over".into());
                notices.remove(0);
            }
            8 => {
                // Now and then what the top reads already, also from the
                // model on this computer, whose request isn't kept then.
                let kind = dice.below(6);
                let text = match kind {
                    0 | 1 => there.last().unwrap().clone(),
                    _ => word(),
                };
                let provider = match kind {
                    0 => LOCAL_PROVIDER.to_string(),
                    _ => format!("provider-{step}"),
                };
                log.push(format!("wand {provider} {text}"));
                history
                    .store_post_processing(
                        id,
                        PostProcessTarget::OnTop,
                        processed(&text, &provider),
                    )
                    .expect("wand");
                model.add(step, &text, true);
                model.set_mark(true);
                if kind > 0 {
                    model.sent_to.insert(provider);
                }
            }
            9 => {
                let text = word();
                let replace = dice.below(2) == 0;
                log.push(format!("corrected {replace} {text}"));
                let mode = match replace {
                    true => SaveVersionMode::Replace,
                    false => SaveVersionMode::New,
                };
                // Of any version seen: a new one needs none of them.
                let base = dice.below(seen.versions.len());
                let saved = history.save_version(id, seen.name(base), &text, mode);
                match seen.now(base, &model) {
                    None if replace => {
                        refused(saved, "no_such_version");
                        continue;
                    }
                    Some(at) if replace && at + 1 < there.len() => {
                        refused(saved, "not_top");
                        continue;
                    }
                    _ => saved.expect("save"),
                };
                if replace {
                    let top = model.there().last().unwrap().key;
                    let top = model.items.iter_mut().find(|item| item.key == top);
                    top.unwrap().text = text;
                } else {
                    model.add(step, &text, false);
                }
            }
            10 if seed.is_multiple_of(2) => {
                let shown = seen.versions.len();
                let (from, to) = (dice.below(shown), dice.below(shown));
                log.push(format!("move {from} to {to}"));
                let done = history.move_version(id, seen.name(from), seen.name(to));
                let (Some(at), Some(past)) = (seen.now(from, &model), seen.now(to, &model)) else {
                    refused(done, "no_such_version");
                    continue;
                };
                done.expect("move");
                // Next to the one it was moved past, on its other side.
                let mut order: Vec<usize> = (0..there.len()).filter(|one| *one != at).collect();
                if from != to {
                    let beside = order.iter().position(|one| *one == past).unwrap();
                    order.insert(beside + usize::from(from < to), at);
                    let place = order.iter().position(|one| *one == at).unwrap();
                    if place != at {
                        model.move_to(at, place);
                        moved = true;
                    }
                }
            }
            11 if dice.below(2) == 0 => {
                let text = word();
                log.push(format!("transcribed again {text}"));
                history
                    .add_transcription(
                        id,
                        NewTranscription {
                            text: text.clone(),
                            post_process_requested: model.mark,
                            ..Default::default()
                        },
                    )
                    .expect("transcribe");
                model.add(step, &text, false);
            }
            11 => {
                log.push("cleared and back".into());
                let cleared = history
                    .hide_for_clearing(&ClearRequest {
                        scope: ClearScope::Entries { ids: vec![id] },
                        include_saved: true,
                        recordings_only: false,
                        counted_up_to: None,
                    })
                    .unwrap()
                    .expect("hidden");
                away(&history, id, &notices);
                history.undo_clearing(cleared.batch).unwrap();
                other = false;
            }
            // The entry's own trash can: what was deleted in it before can
            // still come back in it, for the time it has left.
            12 => {
                let deleted = bin.delete_entry(id).unwrap().expect("deleted");
                away(&history, id, &notices);
                let over = dice.below(notices.len() + 1).min(2);
                log.push(format!("entry deleted and back, {over} over"));
                notices.drain(..over);
                assert_eq!(bin.undo(deleted.batch).unwrap(), 1);
                other = over > 0;
            }
            _ => continue,
        }

        let now = entry(&history, id).expect("the entry");
        let texts: Vec<String> = now.versions.iter().map(|v| v.text.clone()).collect();
        assert_eq!(texts, model.texts(), "seed {seed}: {log:?}");
        let made: Vec<bool> = now
            .versions
            .iter()
            .map(|version| version.steps[0].by == VersionAuthor::Ai)
            .collect();
        let made_so: Vec<bool> = model.there().iter().map(|item| item.ai).collect();
        assert_eq!(made, made_so, "seed {seed}: {log:?}");
        assert_eq!(
            now.post_process_requested, model.mark,
            "whether it counts as post-processed, seed {seed}: {log:?}"
        );
        assert_eq!(
            now.own_post_process_requested
                .unwrap_or(now.post_process_requested),
            own_ask,
            "what the dictation itself asked for, seed {seed}: {log:?}"
        );
        // Handy's columns name nothing that isn't there.
        assert!(texts.contains(&now.transcription_text));
        assert!(
            now.post_processed_text
                .as_ref()
                .is_none_or(|text| texts.contains(text)),
            "a deleted text as the latest post-processing, seed {seed}: {log:?}"
        );
        // Whom each request went to stays said, and once.
        let mut names = BTreeMap::new();
        now.versions.iter().for_each(|v| said(&v.steps, &mut names));
        let once: BTreeMap<String, usize> =
            model.sent_to.iter().map(|name| (name.clone(), 1)).collect();
        assert_eq!(names, once, "seed {seed}: {log:?}");
        if dice.below(3) == 0 {
            let there: BTreeSet<String> = texts.into_iter().collect();
            assert_eq!(on_disk(dir.path()), there, "seed {seed}: {log:?}");
        }
        if other {
            before = None;
        }
        if notices.is_empty() {
            let now = comparable(&history, id);
            if let Some(before) = &before {
                if model.items.iter().any(|item| item.gone) {
                    let (now, before) = (without_kept(now.clone()), without_kept(before.clone()));
                    assert_eq!(now, before, "seed {seed}: {log:?}");
                } else {
                    assert_eq!(&now, before, "seed {seed}: {log:?}");
                }
            }
            before = Some(now);
        }
    }

    // The entry deleted: nothing of it comes back, and nothing is left.
    danywhere_core::runtime::block_on(history.delete_entry(id)).unwrap();
    for notice in &notices {
        assert!(history
            .restore_version(id, &notice.deleted, None)
            .unwrap()
            .is_none());
    }
    assert!(entry(&history, id).is_none());
    assert_eq!(on_disk(dir.path()), BTreeSet::new(), "seed {seed}: {log:?}");
}
