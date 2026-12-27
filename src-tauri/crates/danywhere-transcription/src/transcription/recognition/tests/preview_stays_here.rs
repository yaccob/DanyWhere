//! Who shows a dictation's words while it is spoken: a server only where it
//! transcribes that recording, so gets it anyway; this computer's own preview
//! for a recording this computer transcribes and, where that can't run, none,
//! as without a server. What the server is handed is counted at its streams,
//! and who transcribed the recording at its runs.

// The same over a real connection to the repository's stub of a server.
mod on_the_wire;

use super::*;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::live_preview::{PreviewEngine, PreviewUnavailable};
use danywhere_core::server_sign::Holder;
use danywhere_core::settings::OverlayStyle;
use danywhere_core::speech_engine::testing::RecordingEngine;
use danywhere_core::speech_server::{PreviewThroughServer, ServerDown};

/// The preview's model, as a server offers it.
const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
/// One frame as the recorder hands them out: 32 ms at 16 kHz.
const FRAME: usize = 512;

/// A manager with a server that can show words and transcribe, and a
/// preview of this computer's own.
struct Bench {
    with: WithServer,
    /// The server's streams: what it is handed to show words of.
    shows: RecordingEngine,
    /// This computer's own preview.
    own: RecordingPreview,
    /// The recording sessions begun.
    sessions: std::cell::Cell<u64>,
}

/// What became of one dictation.
#[derive(Debug, PartialEq, Eq)]
struct Dictated {
    /// The start planned a live overlay for the preview's words.
    planned: bool,
    /// Samples of the recording handed to the server to show its words.
    shown_by_server: usize,
    /// Samples of it this computer's own preview heard.
    shown_here: usize,
    /// The server transcribed it.
    by_server: bool,
    /// The overlay's cloud: some of its audio went to the server.
    cloud: bool,
    /// History says that some of its audio went to the server.
    noted: bool,
}

/// How many samples a dictation of these tests has.
const RECORDED: usize = 40 * FRAME;

/// A dictation this computer transcribes, previewed by its own preview.
const ALL_HERE: Dictated = Dictated {
    planned: true,
    shown_by_server: 0,
    shown_here: RECORDED,
    by_server: false,
    cloud: false,
    noted: false,
};
/// One this computer transcribes, without a preview.
const HERE_WITHOUT_WORDS: Dictated = Dictated {
    planned: false,
    shown_here: 0,
    ..ALL_HERE
};
/// One the server transcribes and shows.
const ALL_AT_SERVER: Dictated = Dictated {
    planned: true,
    shown_by_server: RECORDED,
    shown_here: 0,
    by_server: true,
    cloud: true,
    noted: true,
};

fn bench() -> Bench {
    let link = FakeLink::default();
    let shows = RecordingEngine::default();
    let own = RecordingPreview::default();
    let preview: Arc<dyn PreviewEngine> = Arc::new(PreviewThroughServer::new(
        Arc::new(shows.clone()),
        Arc::new(link.clone()),
        Arc::new(own.clone()),
    ));
    let with = with_server_linked(settings(), &[], link.clone(), Some(preview));
    *lock(&with.engine.offers_by) = Some(link);
    Bench {
        with,
        shows,
        own,
        sessions: std::cell::Cell::new(0),
    }
}

/// A dictation with `model` by a profile that shows the preview's words in
/// the live overlay.
fn dictation(model: &str) -> AppSettings {
    let mut dictation = settings();
    dictation.selected_model = id(model);
    dictation.overlay_style = OverlayStyle::Live;
    dictation.live_preview_beside_model = true;
    // Without chunks a worker with nothing to show ends its stream, which
    // says that it decided about the preview.
    dictation.long_form_chunking = false;
    dictation
}

/// Hands the router `frames` frames of a recording.
fn speak(manager: &TranscriptionManager, frames: usize) {
    let router = manager.stream_router();
    for _ in 0..frames {
        router.feed(&[0.25; FRAME]);
    }
}

impl Bench {
    fn manager(&self) -> &TranscriptionManager {
        &self.with.test.manager
    }

    /// A session is open: the server shows words and transcribes with the
    /// catalog's models `whole`.
    fn server_offers(&self, whole: &[&str]) {
        let mut offer = vec![offered(PREVIEW, true, false)];
        offer.extend(whole.iter().map(|model| offered(model, false, true)));
        self.with.link.connected(offer);
    }

    /// The dictation begins as the app begins one: its load, its plan, its
    /// stream. Whether its plan has the preview's words in the overlay.
    fn start(&self, dictation: &AppSettings) -> bool {
        let manager = self.manager();
        // The stream of the one before ends a moment after its text.
        assert!(wait_until(|| manager
            .active_stream_worker
            .load(Ordering::SeqCst)
            == 0));
        manager.dictation_begins();
        manager.initiate_model_load(&dictation.selected_model, false);
        self.sessions.set(self.sessions.get() + 1);
        manager.dictation_named(self.sessions.get());
        let planned = manager.previews_beside_model(dictation);
        manager.start_stream(dictation.clone());
        planned
    }

    /// Waits until the stream's worker decided about the preview.
    fn decided(&self) {
        let router = self.manager().stream_router();
        assert!(
            wait_until(|| router.previews() || !router.is_open()),
            "a preview begins, or the stream has nothing to show"
        );
    }

    /// Stops the dictation begun with [`start`](Self::start) and
    /// transcribes it; what became of it, with `planned` as the start said.
    /// `before`: what had been shown and run before it.
    fn stop(
        &self,
        dictation: &AppSettings,
        planned: bool,
        before: (usize, usize, usize),
    ) -> Dictated {
        let manager = self.manager();
        let _runs = manager.runs_of_dictation(self.sessions.get());
        let transcription = manager
            .transcribe_recording(vec![0.25; RECORDED], dictation)
            .expect("a text");
        let by_server = self.with.remote.runs().len() > before.2;
        assert_eq!(transcription.text == SERVER_TEXT, by_server);
        Dictated {
            planned,
            shown_by_server: self.shows.samples() - before.0,
            shown_here: self.own.samples() - before.1,
            by_server,
            cloud: manager.audio_sent().is_some(),
            noted: transcription.server.is_some_and(|server| server.sent),
        }
    }

    /// What was shown by the server and here, and run by the server, so
    /// far.
    fn so_far(&self) -> (usize, usize, usize) {
        (
            self.shows.samples(),
            self.own.samples(),
            self.with.remote.runs().len(),
        )
    }

    /// One whole dictation.
    fn dictate(&self, dictation: &AppSettings) -> Dictated {
        let before = self.so_far();
        let planned = self.start(dictation);
        self.decided();
        speak(self.manager(), RECORDED / FRAME);
        self.stop(dictation, planned, before)
    }

    /// The link lost the server, which the app tells the manager: a model
    /// the server held is loaded here at once.
    fn server_goes_away(&self) {
        self.with.link.down_for(ServerDown::Unreachable);
        self.manager().server_away();
        assert!(wait_until(|| !matches!(
            self.manager().holder(),
            Holder::Server { .. }
        )));
    }
}

#[test]
fn a_recording_this_computer_transcribes_is_not_handed_to_the_server_for_its_words() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    // The server shows words, and doesn't offer the chosen model.
    for _ in 0..2 {
        assert_eq!(bench.dictate(&dictation(CANARY)), ALL_HERE);
    }
    assert!(bench.shows.requests().is_empty(), "no stream is asked for");
}

#[test]
fn where_the_own_preview_cannot_run_such_a_recording_shows_no_words() {
    for reason in [
        PreviewUnavailable::NotThisComputer,
        PreviewUnavailable::NoHelper,
        PreviewUnavailable::NoModel,
        PreviewUnavailable::NotPrepared,
        PreviewUnavailable::Failing,
    ] {
        let bench = bench();
        bench.server_offers(&["parakeet-ultra"]);
        bench.own.make_unavailable(reason);
        assert_eq!(
            bench.dictate(&dictation(CANARY)),
            HERE_WITHOUT_WORDS,
            "{reason:?}"
        );
        assert!(bench.shows.requests().is_empty(), "{reason:?}");
    }
}

#[test]
fn a_file_of_the_persons_own_is_never_previewed_by_the_server() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    let mut own_file = dictation(CANARY);
    own_file.selected_model = "a-file-of-mine".to_string();
    assert!(bench.manager().previews_beside_model(&own_file));
    bench.own.make_unavailable(PreviewUnavailable::NoModel);
    assert!(!bench.manager().previews_beside_model(&own_file));
}

#[test]
fn a_recording_the_server_transcribes_keeps_its_preview_there() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    // The first one loads the model as it starts, the second finds it with
    // the server.
    for _ in 0..2 {
        assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_AT_SERVER);
    }
    // Also without a preview here.
    bench.own.make_unavailable(PreviewUnavailable::NoModel);
    assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_AT_SERVER);
}

#[test]
fn a_server_that_transcribes_and_shows_no_words_leaves_them_to_this_computer() {
    let bench = bench();
    bench
        .with
        .link
        .connected(vec![offered("parakeet-ultra", false, true)]);
    assert_eq!(
        bench.dictate(&dictation(ULTRA)),
        Dictated {
            shown_by_server: 0,
            shown_here: RECORDED,
            ..ALL_AT_SERVER
        }
    );
}

/// Two profiles, one with a model the server transcribes with and one with
/// a model that runs here only: the model the dictation before left loaded
/// says nothing of the next one's.
#[test]
fn each_profiles_model_decides_for_its_own_dictations() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    for _ in 0..2 {
        assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_AT_SERVER);
        assert_eq!(bench.dictate(&dictation(CANARY)), ALL_HERE);
    }
}

/// A dictation that began with a model of this computer's and ends with one
/// the server has (another profile applies at its end): its preview stays
/// here, and the server gets it at its end alone.
#[test]
fn a_dictation_that_ends_in_the_servers_model_was_previewed_here() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    let before = bench.so_far();
    let planned = bench.start(&dictation(CANARY));
    bench.decided();
    speak(bench.manager(), RECORDED / FRAME);
    assert_eq!(bench.manager().audio_sent(), None, "until it stops");
    let ends_with = dictation(ULTRA);
    bench
        .manager()
        .load_wanted_model_after_current(&ends_with.selected_model, false);
    assert_eq!(
        bench.stop(&ends_with, planned, before),
        Dictated {
            shown_by_server: 0,
            shown_here: RECORDED,
            ..ALL_AT_SERVER
        }
    );
}

/// The other way round the server has shown the words already: the overlay
/// and History go on saying so.
#[test]
fn a_dictation_that_ends_in_a_model_of_this_computers_says_what_went_out() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    let before = bench.so_far();
    let planned = bench.start(&dictation(ULTRA));
    bench.decided();
    speak(bench.manager(), RECORDED / FRAME);
    let ends_with = dictation(CANARY);
    bench
        .manager()
        .load_wanted_model_after_current(&ends_with.selected_model, false);
    assert_eq!(
        bench.stop(&ends_with, planned, before),
        Dictated {
            by_server: false,
            ..ALL_AT_SERVER
        }
    );
}

#[test]
fn a_server_reached_after_the_dictations_load_shows_nothing_of_it() {
    let bench = bench();
    bench.with.link.set();
    let before = bench.so_far();
    // The dictation's start finds no session: this computer loads the model.
    bench.manager().load_model(&id(ULTRA)).unwrap();
    bench.manager().dictation_begins();
    bench.manager().dictation_named(1);
    bench.sessions.set(1);
    bench.server_offers(&["parakeet-ultra"]);
    bench.manager().give_back_to_server();
    assert_eq!(
        bench.manager().holder(),
        Holder::Loading,
        "for the next one"
    );
    assert_eq!(
        bench.manager().dictation_holder(),
        Holder::Here {
            model_id: id(ULTRA)
        }
    );
    let dictated = dictation(ULTRA);
    let planned = bench.manager().previews_beside_model(&dictated);
    bench.manager().start_stream(dictated.clone());
    bench.decided();
    speak(bench.manager(), RECORDED / FRAME);
    assert_eq!(bench.shows.samples(), 0);
    assert_eq!(bench.manager().audio_sent(), None);
    assert_eq!(bench.stop(&dictated, planned, before), ALL_HERE);

    // The next one's load takes the model to the server.
    assert_eq!(bench.dictate(&dictated), ALL_AT_SERVER);
}

/// The server comes back while this computer loads the model for the
/// dictation: only the end of that load says who transcribes it, so its
/// frames wait in memory until then, and none is lost.
#[test]
fn a_server_reached_during_the_dictations_load_shows_nothing_of_it() {
    let bench = bench();
    bench.with.link.set();
    let (loads, loading) = std::sync::mpsc::channel();
    let (goes_on, may_go_on) = std::sync::mpsc::channel::<()>();
    let link = bench.with.link.clone();
    *lock(&bench.with.test.helper.during_load) = Some(Box::new(move || {
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered("parakeet-ultra", false, true),
        ]);
        let _ = loads.send(());
        let _ = may_go_on.recv_timeout(WAIT);
    }));
    let dictated = dictation(ULTRA);
    let before = bench.so_far();
    let manager = bench.manager();
    manager.dictation_begins();
    assert!(manager.initiate_model_load(&dictated.selected_model, false));
    loading.recv_timeout(WAIT).expect("this computer loads it");
    manager.dictation_named(1);
    bench.sessions.set(1);
    let planned = manager.previews_beside_model(&dictated);
    manager.start_stream(dictated.clone());
    let router = manager.stream_router();
    assert!(wait_until(|| router.holds_back() || router.previews()));
    speak(manager, RECORDED / FRAME / 2);
    assert_eq!(bench.shows.samples(), 0, "while the model loads");

    goes_on.send(()).unwrap();
    bench.decided();
    speak(manager, RECORDED / FRAME / 2);
    assert_eq!(bench.stop(&dictated, planned, before), ALL_HERE);
    assert!(bench.shows.requests().is_empty());
}

/// The server goes away and comes back: the model this computer took back
/// is previewed here until it is the server's again.
#[test]
fn a_model_taken_back_from_the_server_is_previewed_here() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_AT_SERVER);
    bench.server_goes_away();
    assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_HERE);
    bench.server_offers(&["parakeet-ultra"]);
    bench.manager().give_back_to_server();
    assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_AT_SERVER);
    // It offers the model no more, and the words still.
    bench.server_goes_away();
    bench.server_offers(&[]);
    assert_eq!(bench.dictate(&dictation(ULTRA)), ALL_HERE);
}

/// A server that fails the run of a recording it showed: this computer
/// transcribes it, and what went out stays said.
#[test]
fn a_recording_the_server_showed_and_failed_says_that_it_went_out() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    bench
        .with
        .remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
    let dictated = dictation(ULTRA);
    bench.start(&dictated);
    bench.decided();
    speak(bench.manager(), RECORDED / FRAME);
    let _runs = bench.manager().runs_of_dictation(1);
    let transcription = bench
        .manager()
        .transcribe_recording(vec![0.25; RECORDED], &dictated)
        .expect("this computer's text");
    assert_eq!(transcription.text, RecordingRuns::TEXT);
    assert_eq!(bench.shows.samples(), RECORDED);
    assert!(bench.manager().audio_sent().is_some());
    assert!(transcription.server.is_some_and(|server| server.sent));
}

/// A hold shortcut alone's press holds back only what would go to a server:
/// a recording of this computer's is previewed from the press on.
#[test]
fn a_held_back_recording_of_this_computers_is_previewed_at_once() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    bench.manager().load_model(&id(CANARY)).unwrap();
    bench.manager().hold_back_server_audio(true);
    let dictated = dictation(CANARY);
    let before = bench.so_far();
    let planned = bench.start(&dictated);
    bench.decided();
    speak(bench.manager(), RECORDED / FRAME);
    assert_eq!(bench.own.samples(), RECORDED, "before the hold time");
    bench.manager().let_server_audio_go();
    assert_eq!(bench.stop(&dictated, planned, before), ALL_HERE);
}

/// Why no words show, as the setup asks it before it downloads the
/// preview's model: the server's words count only for a model the server
/// transcribes with.
#[test]
fn the_previews_model_is_missing_where_only_the_server_has_it() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    bench.own.make_unavailable(PreviewUnavailable::NoModel);
    let why = |dictation: &AppSettings| bench.manager().preview_unavailable(dictation, "de", &[]);
    assert_eq!(why(&dictation(CANARY)), Some(PreviewUnavailable::NoModel));
    assert_eq!(why(&dictation(ULTRA)), None);
    // No model is chosen yet: nothing goes to the server.
    let mut none = dictation(ULTRA);
    none.selected_model = String::new();
    assert_eq!(why(&none), Some(PreviewUnavailable::NoModel));
    bench.with.link.off();
    assert_eq!(why(&dictation(ULTRA)), Some(PreviewUnavailable::NoModel));
}

/// Numbers from a seed, the same in every run (splitmix64).
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
}

/// Dictations of three models in any order, with a server that comes, goes
/// and changes what it offers between them. Told by who transcribed the
/// recording, not by how it was decided: a server that didn't transcribe it
/// got none of it, and said so nowhere; one that did shows its words
/// wherever it can; and everyone else's words are this computer's, wherever
/// it can show them.
#[test]
fn whatever_happens_before_a_server_gets_only_what_it_transcribes() {
    let (mut here, mut there) = (0, 0);
    for seed in 0..40 {
        let mut numbers = Numbers(seed);
        let bench = bench();
        let mut shows_words = false;
        let mut own_can = true;
        let mut told = Vec::new();
        for _ in 0..12 {
            match numbers.below(8) {
                0..=2 => {
                    let offers: Vec<&str> = ["parakeet-ultra", "whisper-large-v3-turbo"]
                        .into_iter()
                        .filter(|_| numbers.below(4) > 0)
                        .collect();
                    shows_words = numbers.below(4) > 0;
                    if shows_words {
                        bench.server_offers(&offers);
                    } else {
                        bench.with.link.connected(
                            offers
                                .iter()
                                .map(|model| offered(model, false, true))
                                .collect(),
                        );
                    }
                    if numbers.below(2) == 0 {
                        bench.manager().server_session_opened();
                    } else {
                        bench.manager().give_back_to_server();
                    }
                    told.push(format!("offers {offers:?}, words {shows_words}"));
                }
                3 => {
                    shows_words = false;
                    if numbers.below(2) == 0 {
                        bench.server_goes_away();
                        told.push("away".to_string());
                    } else {
                        bench.with.link.off();
                        // The app loads the model again where the server
                        // was switched off.
                        bench.manager().reload_model_on_next_use();
                        told.push("off".to_string());
                    }
                }
                4 if own_can && numbers.below(3) == 0 => {
                    own_can = false;
                    bench.own.make_unavailable(PreviewUnavailable::NoModel);
                    told.push("no preview here".to_string());
                }
                _ => {
                    let model = [ULTRA, TURBO, CANARY][numbers.below(3)];
                    told.push(format!("dictates with {model}"));
                    let dictated = bench.dictate(&dictation(model));
                    let by_server = dictated.by_server;
                    if by_server {
                        there += 1;
                    } else {
                        here += 1;
                    }
                    let shown_there = by_server && shows_words;
                    let shown_here = !shown_there && own_can;
                    assert_eq!(
                        dictated,
                        Dictated {
                            planned: shown_there || shown_here,
                            shown_by_server: if shown_there { RECORDED } else { 0 },
                            shown_here: if shown_here { RECORDED } else { 0 },
                            by_server,
                            cloud: by_server,
                            noted: by_server,
                        },
                        "seed {seed}: {told:?}"
                    );
                }
            }
        }
    }
    assert!(
        here > 50 && there > 50,
        "both happen: {here} here, {there} there"
    );
}

#[test]
fn only_a_recording_transcribed_here_says_that_the_previews_model_is_missing() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    let said = |model| {
        let hint = bench.manager().preview_hint(&dictation(model));
        hint.map(|hint| hint.model)
    };
    assert_eq!(said(CANARY), None, "the preview runs");
    bench.own.make_unavailable(PreviewUnavailable::NoModel);
    assert_eq!(said(CANARY).as_deref(), Some("Nemotron Streaming 3.5"));
    assert_eq!(said(ULTRA), None, "the server transcribes it");
}

#[test]
fn a_profile_that_takes_over_while_one_speaks_changes_neither_the_words_nor_what_is_said_of_them() {
    let bench = bench();
    bench.server_offers(&["parakeet-ultra"]);
    let says = |settings: &AppSettings| bench.manager().preview_hint(settings).is_some();
    let words = || bench.manager().stream_router().previews();
    let mut switched_off = dictation(CANARY);
    switched_off.live_preview_beside_model = false;
    let others = [switched_off, dictation(ULTRA)];

    // The model is missing: the recording gets no words whichever profile
    // the application in front brings, so its own settings go on saying why.
    bench.own.make_unavailable(PreviewUnavailable::NoModel);
    let began = dictation(CANARY);
    assert!(!bench.start(&began));
    for other in &others {
        assert!(!says(other), "asked with the other profile it would go");
        speak(bench.manager(), 3);
        assert!(!words());
        assert!(says(&began));
    }
    assert_eq!(bench.so_far().0, 0, "no server is handed any of it");
    bench.manager().cancel_stream();

    // The other way round: a recording begun with the preview off gets none
    // from the profile that has it on, and says nothing of a model.
    let began = &others[0];
    assert!(!bench.start(began));
    speak(bench.manager(), 3);
    assert!(!words());
    assert!(!says(began));
    assert!(says(&dictation(CANARY)));
    bench.manager().cancel_stream();
}
