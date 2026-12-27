//! ✨ works on the version the person saw, or on none: whatever is deleted,
//! comes back or is corrected in the entry between the press and the job's
//! turn, and whatever the window had heard of by then.

use super::*;
use danywhere_core::history_versions::deleted::DeletedVersion;
use danywhere_core::history_versions::named::VersionName;
use danywhere_core::history_versions::{HistoryVersion, SaveVersionMode};
use std::sync::atomic::AtomicUsize;
use TranscriptionJobStatus::VersionGone;

/// The text of the entry whose job holds the job thread.
const HOLD: &str = "hold";

/// Holds a job for [`HOLD`] until `go` is open, answers every other text
/// with a new one and keeps what it was given.
struct Holding {
    answers: Arc<FakePostProcessing>,
    round: Mutex<(Arc<Latch>, Arc<Latch>)>,
    given: Mutex<Vec<String>>,
    count: AtomicUsize,
}

impl Holding {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            answers: FakePostProcessing::answering(Some(HOLD)),
            round: Mutex::default(),
            given: Mutex::default(),
            count: AtomicUsize::new(0),
        })
    }

    fn given(&self) -> Vec<String> {
        std::mem::take(&mut *self.given.lock().unwrap())
    }
}

impl danywhere_core::word_list_check::CheckNames for Holding {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a danywhere_core::word_list_check::Asker,
        text: &'a str,
        candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> danywhere_core::word_list_check::CheckAnswer<'a> {
        self.answers.check_names(settings, asker, text, candidates)
    }
}

impl JobPostProcessing for Holding {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        let mut done = self.answers.post_process(
            settings,
            transcription,
            post_process,
            context,
            prompt_ids,
            spoken_instruction,
        );
        if transcription == HOLD {
            let (began, go) = self.round.lock().unwrap().clone();
            began.open();
            go.wait(Duration::from_secs(10));
        } else {
            self.given.lock().unwrap().push(transcription.to_string());
            let answer = format!("answer {}", self.count.fetch_add(1, Ordering::Relaxed));
            done.final_text = answer.clone();
            done.post_processed_text = Some(answer);
        }
        done
    }
}

/// The jobs over an entry "hello world", and another one that holds the
/// job thread.
struct Scene {
    built: Jobs,
    post: Arc<Holding>,
    holder: i64,
    _dir: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let post = Holding::new();
        let events = Arc::new(RecordingSink::default());
        let built = jobs_telling(dir.path(), post.clone(), events.clone(), events);
        let holder = built
            .history
            .save_entry(
                "b.opus".into(),
                HOLD.into(),
                false,
                None,
                Default::default(),
            )
            .expect("save")
            .id;
        Self {
            built,
            post,
            holder,
            _dir: dir,
        }
    }

    fn versions(&self) -> Vec<HistoryVersion> {
        let id = self.built.entry_id;
        danywhere_core::runtime::block_on(self.built.history.get_entry_by_id(id))
            .expect("read")
            .expect("the entry")
            .versions
    }

    fn texts(&self) -> Vec<String> {
        self.versions().into_iter().map(|v| v.text).collect()
    }

    /// A version of the person's own on top.
    fn write(&self, text: &str, mode: SaveVersionMode) {
        let versions = self.versions();
        let top = VersionName::of(&versions, versions.len() - 1);
        self.built
            .history
            .save_version(self.built.entry_id, top, text, mode)
            .expect("save");
    }

    fn delete(&self, index: usize, earlier: Option<&DeletedVersion>) -> DeletedVersion {
        let name = VersionName::of(&self.versions(), index);
        self.built
            .history
            .delete_version(self.built.entry_id, name, earlier)
            .expect("delete")
            .deleted
    }

    fn undo(&self, deleted: &DeletedVersion, latest: &DeletedVersion) {
        self.built
            .history
            .restore_version(self.built.entry_id, deleted, Some(latest))
            .expect("undo")
            .expect("there");
    }

    /// ✨ on `name` while another job is at work, `meanwhile` before its
    /// turn; how it ended.
    fn wand(&self, name: VersionName, meanwhile: impl FnOnce()) -> TranscriptionJobStatus {
        let (began, go) = <(Arc<Latch>, Arc<Latch>)>::default();
        *self.post.round.lock().unwrap() = (began.clone(), go.clone());
        let jobs = &self.built.jobs;
        jobs.reprocess(self.holder, ReprocessMode::PostProcess, None);
        assert!(
            began.wait(Duration::from_secs(10)),
            "the other job is at work"
        );
        jobs.reprocess(self.built.entry_id, ReprocessMode::PostProcess, Some(name));
        meanwhile();
        go.open();
        let states = states_until_done(&self.built.events, self.built.entry_id);
        states.last().expect("an end").clone()
    }
}

#[test]
fn a_version_back_beneath_changes_nothing_about_which_one_goes_out() {
    let scene = Scene::new();
    scene.write("mine", SaveVersionMode::New);
    let raw = scene.delete(0, None);
    let seen = VersionName::of(&scene.versions(), 0);
    // Also where it came back before the press and the window hadn't heard.
    for late in [false, true] {
        let end = scene.wand(seen.clone(), || {
            if !late {
                scene.undo(&raw, &raw);
            }
        });
        assert_eq!(end, Finished);
        assert_eq!(scene.post.given(), ["mine"]);
    }
}

#[test]
fn a_version_gone_sends_nothing_and_says_so() {
    let scene = Scene::new();
    scene.write("mine", SaveVersionMode::New);
    scene.write("mine, too", SaveVersionMode::New);
    let seen = scene.versions();
    let gone = VersionName::of(&seen, 1);
    let end = scene.wand(gone.clone(), || {
        scene.delete(1, None);
        scene.built.fakes.notices.take();
    });
    assert_eq!(end, VersionGone);
    assert_eq!(scene.post.given(), Vec::<String>::new());
    assert_eq!(scene.texts(), ["hello world", "mine, too"]);
    let id = scene.built.entry_id;
    assert!(failed_requests_of(&scene.built.history, id).is_empty());
    assert!(
        !(scene.built.fakes.notices.take().iter()).any(|call| matches!(call, NoticeCall::Raise(_)))
    );

    // Corrected: what the person saw is no more.
    let end = scene.wand(VersionName::of(&seen, 2), || {
        scene.write("theirs", SaveVersionMode::Replace)
    });
    assert_eq!(end, VersionGone);
    assert_eq!(scene.post.given(), Vec::<String>::new());

    // Nothing hangs: the next one works.
    let end = scene.wand(VersionName::of(&scene.versions(), 1), || {});
    assert_eq!(end, Finished);
    assert_eq!(scene.post.given(), ["theirs"]);
}

#[test]
fn the_top_unnamed_is_the_top_by_its_turn() {
    let scene = Scene::new();
    let jobs = &scene.built.jobs;
    scene.write("mine", SaveVersionMode::New);
    jobs.reprocess(scene.built.entry_id, ReprocessMode::PostProcess, None);
    states_until_done(&scene.built.events, scene.built.entry_id);
    assert_eq!(scene.post.given(), ["mine"]);
}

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

/// Deleting, "Undo", corrections and ✨ in any order, before the press
/// unheard of by the window and after it: no text is ever twice in the
/// entry, so what went out says which version it was.
#[test]
fn any_sequence_sends_the_version_seen_or_nothing() {
    let mut ends = [0, 0];
    for seed in 1..=12u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let scene = Scene::new();
        let mut words = 0;
        let mut notices: Vec<DeletedVersion> = Vec::new();
        let mut log: Vec<String> = Vec::new();
        let mut change = |dice: &mut Dice, log: &mut Vec<String>| {
            let count = scene.versions().len();
            match dice.below(5) {
                0 | 1 if count > 1 => {
                    let index = dice.below(count);
                    log.push(format!("delete {index}"));
                    let deleted = scene.delete(index, notices.last());
                    notices.push(deleted);
                }
                2 | 3 if !notices.is_empty() => {
                    let latest = notices.last().unwrap().clone();
                    let deleted = notices.remove(dice.below(notices.len()));
                    log.push("undo".into());
                    scene.undo(&deleted, &latest);
                }
                _ => {
                    words += 1;
                    let mode = match dice.below(3) {
                        0 => SaveVersionMode::Replace,
                        _ => SaveVersionMode::New,
                    };
                    log.push(format!("{mode:?} own {words}"));
                    scene.write(&format!("own {words}"), mode);
                }
            }
        };
        (0..3).for_each(|_| change(&mut dice, &mut log));
        for _ in 0..8 {
            let seen = scene.versions();
            (0..dice.below(3)).for_each(|_| change(&mut dice, &mut log));
            let index = dice.below(seen.len());
            let text = seen[index].text.clone();
            log.push(format!("wand {index} ({text})"));
            let mut before = Vec::new();
            let end = scene.wand(VersionName::of(&seen, index), || {
                (0..dice.below(3)).for_each(|_| change(&mut dice, &mut log));
                before = scene.texts();
            });
            let there = before.contains(&text);
            ends[usize::from(there)] += 1;
            let given = scene.post.given();
            let now = scene.texts();
            if there {
                assert_eq!((given, end), (vec![text], Finished), "seed {seed}: {log:?}");
                assert_eq!(now[..now.len() - 1], before, "seed {seed}: {log:?}");
            } else {
                assert_eq!((given, end), (vec![], VersionGone), "seed {seed}: {log:?}");
                assert_eq!(now, before, "seed {seed}: {log:?}");
            }
        }
    }
    // Both happened often enough to mean something.
    assert!(ends[0] >= 10 && ends[1] >= 10, "{ends:?}");
}

/// Truly at once: another thread deletes and brings back the version
/// beneath while ✨ runs on the one above it.
#[test]
fn a_version_beneath_that_comes_and_goes_is_never_sent() {
    let scene = Scene::new();
    scene.write("mine", SaveVersionMode::New);
    let seen = VersionName::of(&scene.versions(), 1);
    let id = scene.built.entry_id;
    let history = scene.built.history.clone();
    let raw = VersionName::of(&scene.versions(), 0);
    let over = Arc::new(AtomicBool::new(false));
    let other = thread::spawn({
        let over = over.clone();
        move || {
            let mut times = 0;
            while !over.load(Ordering::Acquire) {
                let began = Instant::now();
                let deleted = history.delete_version(id, &raw, None).unwrap().deleted;
                history.restore_version(id, &deleted, None).unwrap();
                times += 1;
                // The database is free as long as it was taken: writing
                // without a pause kept the job waiting for more than 10 s on
                // a slow disk (Windows at GitHub).
                thread::sleep(began.elapsed());
            }
            times
        }
    });
    for _ in 0..25 {
        scene
            .built
            .jobs
            .reprocess(id, ReprocessMode::PostProcess, Some(seen.clone()));
        let states = states_until_done(&scene.built.events, id);
        assert_eq!(states.last(), Some(&Finished));
    }
    over.store(true, Ordering::Release);
    assert!(other.join().unwrap() > 0);
    assert_eq!(scene.post.given(), vec!["mine"; 25]);
}
