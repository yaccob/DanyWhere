//! DanyWhere: what a dictation loses to a Sharplight server that is away,
//! measured in time, through the manager as a dictation goes: the link asks
//! at the dictation's start (`before_use`), the model is loaded at the start,
//! the recording is run at its end, and this computer's engine takes over
//! where the server isn't reached.
//!
//! What these tests guard against: a link that knows the server's offer from
//! before the app's start is connected at once, so a dictation's model goes
//! to the server before the start's ask has an answer. A server that refuses
//! the connection, or accepts it and never answers, then cost the first
//! dictation after the start up to the run's whole limit (80 s for 8 s of
//! audio, measured on macOS), where without a known offer it had cost
//! nothing. Now the model comes back to this computer as soon as the start's
//! ask finds the server unreachable, and is loaded while the person speaks;
//! a dictation that ends before that loses no more than what the ask may
//! still take (`MODELS_LIMIT` from the dictation's start). Any other hang on
//! that way (the run, the piece sent ahead, the load) shows here too.
//!
//! What the model does afterwards is here too: a server that is back after
//! a moment writes the next dictations again, and a look at the page Server
//! while the server is away loads nothing here and says nothing.
//!
//! The rhythm and the limits are five times faster than the app's, so a
//! test takes seconds; the bounds leave a busy machine a second of room.

use super::*;
use crate::sharplight_client::stub::{Answer, Stub};
use crate::sharplight_client::{
    keep_offer_in, BearerFault, BearerFuture, BearerSource, Rhythm, SharplightClient,
    SharplightTarget, MODELS_LIMIT,
};
use danywhere_core::server_choice::ChosenServer;
use danywhere_core::speech_server::{ServerDown, ServerLink};

/// The test key; no key of a person's.
const KEY: &str = "sl_test_key";

/// The app's rhythm and limits, five times faster: a model list may take
/// a second.
fn rhythm() -> Rhythm {
    Rhythm {
        models_limit: MODELS_LIMIT / 5,
        ..Rhythm::APP.faster(5)
    }
}

/// Room for a busy machine on top of each bound.
const ROOM: Duration = Duration::from_secs(1);

/// What the server lists: Parakeet Ultra, which writes the dictation's
/// text, and the live model.
const LISTED: [(&str, Option<&str>); 2] = [
    ("parakeet-ultra", Some("task")),
    ("nemotron-3.5-asr-streaming-0.6b", None),
];

const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model","sharplight":{"kind":"task"}},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;

/// How a server is away, or isn't.
#[derive(Clone, Copy, Debug)]
enum Server {
    /// Nobody listens at its address: the connection is refused.
    Refuses,
    /// It takes every connection and never answers.
    NeverAnswers,
    /// It answers, the model list and the pieces alike.
    Answers,
    /// It answers, each piece after the time given: a round trip and the
    /// server's work.
    AnswersPiecesAfter(Duration),
}

/// A sign-in whose token is due and whose renewal gets no answer: the
/// person's way to every request while the server's address takes
/// connections and says nothing. The app gives each of its two steps ten
/// seconds.
struct TokenNeverComes;

impl BearerSource for TokenNeverComes {
    fn identity(&self) -> String {
        "a test's sign-in".to_string()
    }

    fn bearer(&self) -> BearerFuture<'_> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(600)).await;
            Err(BearerFault::Unreachable)
        })
    }

    /// No renewal of its own: the next token it gives.
    fn renew_refused(&self, _token: &str) -> BearerFuture<'_> {
        self.bearer()
    }
}

/// A manager whose dictation's model is Parakeet Ultra (with its files here
/// unless `missing`), beside a link to a server that is `away`, started as
/// the app starts after a run that kept the server's offer: connected at
/// once, nothing asked. Also the stub where there is one, to count what it
/// got.
fn started_after_a_kept_offer(server: Server, missing: bool) -> (WithSharplight, Option<Stub>) {
    started_asking_with(server, missing, |address| {
        SharplightTarget::from_settings(address, KEY)
    })
}

/// [`started_after_a_kept_offer`], asking the server with what `target`
/// makes of its address: a key or a sign-in.
fn started_asking_with(
    server: Server,
    missing: bool,
    target: impl Fn(&str) -> Option<SharplightTarget>,
) -> (WithSharplight, Option<Stub>) {
    started_in(rhythm(), server, missing, target)
}

/// [`started_asking_with`], with a link in `rhythm`.
fn started_in(
    rhythm: Rhythm,
    server: Server,
    missing: bool,
    target: impl Fn(&str) -> Option<SharplightTarget>,
) -> (WithSharplight, Option<Stub>) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sharplight-offer.json");
    let (address, stub) = match server {
        Server::Refuses => (
            // A port nobody listens on.
            format!("{}/v1", danywhere_core::test_ports::refused_url()),
            None,
        ),
        Server::NeverAnswers => {
            let stub = Stub::start();
            let never = Duration::from_secs(600);
            stub.answer("/v1/models", vec![Answer::json(200, MODELS).after(never)]);
            stub.answer(
                "/v1/audio/transcriptions",
                vec![Answer::json(200, r#"{"text":"late"}"#).after(never)],
            );
            (stub.base(), Some(stub))
        }
        Server::AnswersPiecesAfter(after) => {
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            stub.answer(
                "/v1/audio/transcriptions",
                vec![Answer::json(200, &format!(r#"{{"text":"{SERVER_TEXT}"}}"#)).after(after)],
            );
            (stub.base(), Some(stub))
        }
        Server::Answers => {
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            stub.answer(
                "/v1/audio/transcriptions",
                vec![Answer::json(200, &format!(r#"{{"text":"{SERVER_TEXT}"}}"#))],
            );
            (stub.base(), Some(stub))
        }
    };
    let target = target(&address).unwrap();
    keep_offer_in(&file, &target, &LISTED);
    let client = SharplightClient::start_keeping_with(rhythm, &file);
    client.set_target(Some(target));
    assert!(
        wait_until(|| client.offer().is_some()),
        "the link is connected with its kept offer"
    );
    let chosen = ChosenServer::new(vec![(
        Arc::new(client.runs()) as Arc<dyn RunEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
    )]);
    let missing: &[&str] = if missing { &[ULTRA] } else { &[] };
    let (test, fakes) = setup_on_missing(
        settings(),
        Some(Arc::new(chosen.recognition())),
        Journal::default(),
        missing,
    );
    let with = WithSharplight {
        test,
        client,
        notices: fakes.notices,
        _dir: dir,
    };
    (with, stub)
}

struct WithSharplight {
    test: Setup,
    client: SharplightClient,
    notices: Arc<RecordingNotices>,
    _dir: tempfile::TempDir,
}

/// What a dictation of `speaking` gave, and how long after its recording
/// ended it gave it.
struct Dictated {
    text: Result<String, String>,
    lost: Duration,
    /// The engine that held the model when the recording ended.
    held_at_end: Option<Engine>,
}

impl WithSharplight {
    /// A dictation of `speaking`, as the app runs one: its start tells the
    /// link and loads the model, its end runs the recording. Gives up once
    /// it has lost `bound` and some room after the recording's end.
    fn dictate(&self, speaking: Duration, bound: Duration) -> Dictated {
        let started = Instant::now();
        // `StartModel::before_checks`, then the start's load as the app
        // starts it, which leaves a model that is loaded where it is.
        self.client.before_use();
        self.test.manager.initiate_model_load(&id(ULTRA), false);
        std::thread::sleep(speaking.saturating_sub(started.elapsed()));
        let ended = Instant::now();
        let held_at_end = self.test.manager.holding_engine();
        let (done, text) = std::sync::mpsc::channel();
        let manager = self.test.manager.clone();
        let settings = self.test.settings.clone();
        let seconds = (speaking.as_secs_f64() * SECOND as f64) as usize;
        std::thread::spawn(move || {
            let text = manager
                .transcribe(vec![0.0; seconds], &settings)
                .map_err(|error| error.to_string());
            let _ = done.send(text);
        });
        let text = text
            .recv_timeout(bound + ROOM)
            .unwrap_or_else(|_| panic!("the dictation lost more than {bound:?} and {ROOM:?}"));
        let lost = ended.elapsed();
        // The measurement, for whoever runs the test with `--nocapture`.
        eprintln!("speaking {speaking:?}: lost {lost:?} after the recording's end");
        Dictated {
            text,
            lost,
            held_at_end,
        }
    }

    fn said_so(&self) -> bool {
        self.notices.take().iter().any(|call| {
            matches!(call, NoticeCall::Raise(notice) | NoticeCall::RaiseWithoutOverlay(notice)
                if notice.code == NoticeCode::ServerDidNotTranscribe)
        })
    }
}

/// The server accepts the connection and never answers, and the first
/// dictation after the start is longer than the start's ask may take: the
/// ask finds the server unreachable while the person speaks, this computer
/// takes the model back and loads it then, and the text comes at once.
#[test]
fn a_server_that_never_answers_costs_the_first_dictation_after_the_start_nothing() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, false);
    let speaking = rhythm().models_limit * 2;

    let dictated = with.dictate(speaking, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(
        dictated.held_at_end,
        Some(Engine::Sharplight),
        "this computer holds the model when the recording ends"
    );
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert!(
        with.said_so(),
        "a notice says that the server didn't transcribe"
    );
}

/// The same server, and a dictation that ends before the start's ask has an
/// answer: it loses no more than what the ask may still take.
#[test]
fn a_short_dictation_loses_no_more_than_the_starts_ask_may_still_take() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, false);
    let speaking = rhythm().models_limit / 4;
    let bound = rhythm().models_limit - speaking;

    let dictated = with.dictate(speaking, bound);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert!(dictated.lost <= bound + ROOM, "lost {:?}", dictated.lost);
    assert!(with.said_so());
}

/// A server that refuses the connection: the start's ask knows it at once,
/// on Windows after about two seconds or once the ask's limit is over, and
/// this computer holds the model before the recording ends.
#[test]
fn a_server_that_refuses_costs_the_first_dictation_after_the_start_nothing() {
    let (with, _stub) = started_after_a_kept_offer(Server::Refuses, false);

    let dictated = with.dictate(rhythm().models_limit * 2, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Sharplight));
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert!(with.said_so());
}

/// A model without files here stays with the server, which alone runs it;
/// its dictation doesn't wait for the run's whole limit once the link knows
/// that the server isn't reached, and fails as one the server must write.
#[test]
fn a_model_without_files_here_fails_soon_once_the_server_is_known_away() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, true);
    let speaking = rhythm().models_limit / 4;
    let bound = rhythm().models_limit - speaking;

    let dictated = with.dictate(speaking, bound);

    assert!(dictated.text.is_err(), "{:?}", dictated.text);
    assert_eq!(dictated.held_at_end, Some(Engine::Server));
    assert!(dictated.lost <= bound + ROOM, "lost {:?}", dictated.lost);
    assert!(with.test.runs.loads().is_empty(), "nothing loads it here");
}

/// A server that answers: the dictation goes to it, with one ask at its
/// start and no wait.
#[test]
fn a_server_that_answers_writes_the_text_without_a_wait_or_another_request() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
    let stub = stub.unwrap();

    let dictated = with.dictate(rhythm().models_limit, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(SERVER_TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Server));
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert_eq!(stub.seen_at("/v1/models").len(), 1, "one ask at the start");
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 1);
    assert!(!with.said_so());
}

/// The server is away for a moment at a dictation's start (a notebook that
/// just woke up) and back while the person still speaks: this computer
/// writes that text, and the server the next ones, started as the app
/// starts them.
#[test]
fn a_server_back_after_a_moment_writes_the_next_dictations() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
    let stub = stub.unwrap();
    stub.answer(
        "/v1/models",
        vec![Answer::json(502, "{}"), Answer::json(200, MODELS)],
    );

    let first = with.dictate(rhythm().models_limit * 2, Duration::ZERO);
    assert_eq!(first.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert!(with.said_so());
    assert!(
        wait_until(|| with.client.down().is_none()),
        "the link reaches the server again by itself"
    );

    for next in 0..3 {
        let dictated = with.dictate(rhythm().models_limit, Duration::ZERO);
        assert_eq!(
            dictated.text.as_deref(),
            Ok(SERVER_TEXT),
            "dictation {} after the first",
            next + 1
        );
        assert_eq!(dictated.held_at_end, Some(Engine::Server));
    }
}

/// Somebody opens the page Server while the server is away, and nobody
/// dictates: no model is loaded here for it, and no notice says that the
/// server didn't transcribe. The asks in the ten minutes after a dictation
/// take nothing back either.
#[test]
fn a_look_without_a_dictation_loads_nothing_and_says_nothing() {
    let (with, _stub) = started_after_a_kept_offer(Server::Refuses, false);
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

    with.client.look(true);
    assert!(
        wait_until(|| with.client.down().is_some()),
        "the look found the server away"
    );
    std::thread::sleep(Duration::from_millis(500));

    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert!(with.test.runs.loads().is_empty(), "nothing loaded here");
    assert!(!with.said_so(), "no notice");
}

/// A dictation that starts while a look's ask is still under way keeps
/// what the start's ask would give it: the model comes back here once that
/// ask finds the server unreachable, and the dictation loses no more.
#[test]
fn a_dictation_that_starts_while_a_looks_ask_is_under_way_loses_nothing_more() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, false);
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.client.look(true);
    std::thread::sleep(rhythm().models_limit / 4);

    let dictated = with.dictate(rhythm().models_limit * 2, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Sharplight));
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert!(with.said_so());
}

/// A person signed in from the app, whose token is due at the dictation's
/// start and whose renewal gets no answer: the start's ask says so within
/// the same limit as for a pasted key, and the dictation loses nothing.
#[test]
fn a_sign_in_whose_token_never_comes_costs_a_dictation_nothing() {
    let (with, _stub) = started_asking_with(Server::NeverAnswers, false, |address| {
        SharplightTarget::signed_in(address, Arc::new(TokenNeverComes))
    });

    let dictated = with.dictate(rhythm().models_limit * 2, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Sharplight));
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert!(with.said_so());
}

/// The same sign-in, and a dictation that ends before the start's ask has an
/// answer: no more than what that ask may still take, token and all.
#[test]
fn a_short_dictation_loses_no_more_to_a_sign_in_whose_token_never_comes() {
    let (with, _stub) = started_asking_with(Server::NeverAnswers, false, |address| {
        SharplightTarget::signed_in(address, Arc::new(TokenNeverComes))
    });
    let speaking = rhythm().models_limit / 4;
    let bound = rhythm().models_limit - speaking;

    let dictated = with.dictate(speaking, bound);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert!(dictated.lost <= bound + ROOM, "lost {:?}", dictated.lost);
}

/// A model without files here, and a server that isn't reached when the
/// dictation starts (a notebook that just woke up and has its network a
/// moment later) but answers once the recording ended, before the link asked
/// again by itself: nothing else runs the model, so the run asks once more
/// instead of leaving the recording in History.
#[test]
fn a_model_without_files_here_is_run_by_a_server_back_before_the_recording_ended() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, true);
    let stub = stub.unwrap();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    stub.answer(
        "/v1/models",
        vec![Answer::json(502, "{}"), Answer::json(200, MODELS)],
    );

    let dictated = with.dictate(rhythm().retry_first / 4, rhythm().models_limit);

    assert_eq!(dictated.text.as_deref(), Ok(SERVER_TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Server));
}

/// The same model, and a server that stays away: that one more ask is all
/// the dictation waits for.
#[test]
fn a_model_without_files_here_waits_for_one_more_ask_at_most() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, true);
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    let bound = rhythm().models_limit;

    let dictated = with.dictate(rhythm().models_limit * 3 / 2, bound);

    assert!(dictated.text.is_err(), "{:?}", dictated.text);
    assert!(dictated.lost <= bound + ROOM, "lost {:?}", dictated.lost);
}

/// A look found the server away a moment before a dictation starts, so the
/// start asks nothing: with the model's files here the dictation doesn't
/// wait for the server again.
#[test]
fn a_dictation_right_after_a_look_found_the_server_away_waits_for_nothing() {
    let (with, _stub) = started_after_a_kept_offer(Server::NeverAnswers, false);
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.client.look(true);
    assert!(
        wait_until(|| with.client.down().is_some()),
        "the look found the server away"
    );

    let dictated = with.dictate(rhythm().models_limit / 4, Duration::ZERO);

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert!(dictated.lost <= ROOM, "lost {:?}", dictated.lost);
    assert!(with.said_so());
}

/// A server that was away for a dictation and for the ten minutes after it,
/// and is back later, which nothing asked about: the link forgets the
/// failure then, and the next dictation is the server's from its start, as
/// the first one after the app's start is.
#[test]
fn a_server_back_after_the_link_fell_silent_writes_the_next_dictation() {
    let rhythm = Rhythm {
        after_use: rhythm().retry_first * 3 / 2,
        ..rhythm()
    };
    let (with, stub) = started_in(rhythm, Server::Answers, false, |address| {
        SharplightTarget::from_settings(address, KEY)
    });
    let stub = stub.unwrap();
    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);

    let away = with.dictate(rhythm.models_limit, Duration::ZERO);
    assert_eq!(away.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert!(with.said_so());
    assert!(
        wait_until(|| with.client.last_down().is_none()),
        "the link forgets the failure"
    );
    let asked = stub.seen_at("/v1/models").len();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    // The manager hears of it on a thread of its own.
    assert!(
        wait_until(|| with
            .test
            .manager
            .reload_model_on_next_use
            .load(Ordering::Acquire)),
        "the model goes back to the server at its next use"
    );

    let next = with.dictate(rhythm.models_limit, Duration::ZERO);

    assert_eq!(next.text.as_deref(), Ok(SERVER_TEXT));
    assert_eq!(next.held_at_end, Some(Engine::Server));
    assert_eq!(
        stub.seen_at("/v1/models").len(),
        asked + 1,
        "only the dictation's start asks"
    );
}

/// A look found the server busy (503, 429) or refusing the key (401, 403)
/// while the server holds the model, whose files are here, and a dictation
/// starts before the link asks again: what the overlay's sign and the tray's
/// line say is what the run does. They say "this computer", and no piece
/// reaches the server.
#[test]
fn a_look_that_found_the_server_busy_or_refusing_sends_no_piece_and_says_so() {
    use danywhere_core::dictation_place::{self, DictationPlace, SelectedModel};
    use danywhere_core::server_dictation::ServerCredential;
    use danywhere_core::sharplight_server::ServerKind;
    for status in [503, 429, 401, 403] {
        let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
        let stub = stub.unwrap();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
        stub.answer(
            "/v1/models",
            vec![Answer::json(status, r#"{"error":{"code":"x"}}"#)],
        );
        with.client.look(true);
        assert!(
            wait_until(|| with.client.last_down().is_some()),
            "{status}: the look found the server away"
        );
        let mut settings = with.test.settings.clone();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = stub.base();
        let model = id(ULTRA);
        let selected = SelectedModel {
            id: &model,
            name: "Parakeet Ultra",
            files_here: true,
            files_idle: false,
        };
        let sign = danywhere_core::server_sign::of(
            &settings,
            Some(&with.client),
            &selected,
            ServerCredential::AccessKey,
            &with.test.manager.holder(),
            None,
        );
        let place = dictation_place::of_kept(
            &settings,
            Some(&with.client),
            &selected,
            ServerCredential::AccessKey,
            with.test.manager.kept_back(),
        );

        let dictated = with.dictate(rhythm().models_limit / 2, Duration::ZERO);

        let pieces = stub.seen_at("/v1/audio/transcriptions").len();
        assert_eq!(sign, None, "{status}: the overlay shows no cloud");
        assert!(
            matches!(place, Some(DictationPlace::LocalServerDown { .. })),
            "{status}: the line says this computer, not {place:?}"
        );
        assert_eq!(pieces, 0, "{status}: no piece reached the server");
        assert_eq!(
            dictated.text.as_deref(),
            Ok(RecordingRuns::TEXT),
            "{status}: this computer writes the text"
        );
        assert!(dictated.lost <= ROOM, "{status}: lost {:?}", dictated.lost);
    }
}

/// A minute's recording cut twice for text pieces (`piece_cuts`): its
/// three parts go to the server one after the other, the whole minute in
/// two pieces of 30 s; the parts may take one round trip more at most.
/// Measured with a server that answers each piece after 300 ms (on Linux:
/// whole 1.80 s, three parts 1.06 s, the faster of two runs each).
#[test]
fn a_minute_in_three_parts_takes_at_most_one_round_trip_more_than_the_whole() {
    let round_trip = Duration::from_millis(300);
    let (with, stub) = started_after_a_kept_offer(Server::AnswersPiecesAfter(round_trip), false);
    let stub = stub.unwrap();
    with.client.before_use();
    with.test.manager.initiate_model_load(&id(ULTRA), false);
    assert!(wait_until(
        || with.test.manager.holding_engine() == Some(Engine::Server)
    ));
    let minute = vec![0.0f32; 60 * SECOND];
    let seen = || stub.seen_at("/v1/audio/transcriptions").len();
    // Each way twice, one after the other: the first may open a connection.
    let mut whole_took = Duration::MAX;
    let mut parts_took = Duration::MAX;
    let (mut whole_pieces, mut part_pieces) = (0, 0);
    for _ in 0..2 {
        let before = seen();
        let started = Instant::now();
        let whole = with
            .test
            .manager
            .transcribe_recording(minute.clone(), &with.test.settings)
            .expect("the whole minute");
        whole_took = whole_took.min(started.elapsed());
        whole_pieces = seen() - before;
        assert!(whole.text.contains(SERVER_TEXT));

        let before = seen();
        let started = Instant::now();
        let parts = with
            .test
            .manager
            .transcribe_parts(
                minute.chunks(20 * SECOND).map(<[f32]>::to_vec).collect(),
                &with.test.settings,
            )
            .expect("the three parts");
        parts_took = parts_took.min(started.elapsed());
        part_pieces = seen() - before;
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|part| part.text == SERVER_TEXT));
    }
    eprintln!(
        "60 s over the server, the faster of two: whole {whole_took:?} in {whole_pieces} \
         pieces, three parts {parts_took:?} in {part_pieces} pieces"
    );
    assert_eq!(part_pieces, 3);
    assert!(
        parts_took <= whole_took + round_trip + ROOM,
        "whole {whole_took:?}, parts {parts_took:?}"
    );
}

/// The same minute, cut twice, where the server refuses the connection or
/// takes it and never answers, as the first dictation after the start: the
/// three parts lose no more than the whole minute does (the bound of this
/// file), since the first part that finds the server away takes the model
/// back to this computer for the others.
#[test]
fn a_minute_in_three_parts_loses_no_more_than_the_whole_to_a_server_away() {
    for server in [Server::Refuses, Server::NeverAnswers] {
        let minute = vec![0.0f32; 60 * SECOND];
        let mut took = Vec::new();
        for in_parts in [false, true] {
            let (with, _stub) = started_after_a_kept_offer(server, false);
            with.client.before_use();
            with.test.manager.initiate_model_load(&id(ULTRA), false);
            let started = Instant::now();
            let heard = if in_parts {
                with.test
                    .manager
                    .transcribe_parts(
                        minute.chunks(20 * SECOND).map(<[f32]>::to_vec).collect(),
                        &with.test.settings,
                    )
                    .map(|parts| parts.len())
            } else {
                with.test
                    .manager
                    .transcribe_recording(minute.clone(), &with.test.settings)
                    .map(|_| 1)
            };
            took.push(started.elapsed());
            assert!(heard.is_ok(), "{server:?} {in_parts}: {heard:?}");
        }
        eprintln!(
            "60 s, {server:?}, first dictation: whole {:?}, three parts {:?}",
            took[0], took[1]
        );
        assert!(
            took[1] <= took[0] + ROOM,
            "{server:?}: whole {:?}, parts {:?}",
            took[0],
            took[1]
        );
    }
}

/// How long what was sent of a second while it was spoken is waited for
/// alone before it goes out whole as well: 3.3 s, the app's own.
fn wait_ahead() -> Duration {
    super::super::super::ahead::answer_within(SECOND)
}

/// A dictation of a second whose piece goes out while it is spoken, beside
/// a preview in the server, started as the app starts one: the link asks
/// at its start and the server answers, then `meanwhile` happens before
/// its end. What it gave, and how long after its recording ended.
fn dictate_ahead(with: &WithSharplight, stub: &Stub, meanwhile: impl FnOnce()) -> Dictated {
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.client.before_use();
    assert!(
        wait_until(|| matches!(
            with.client.state(),
            crate::server_client::LinkState::Connected(_)
        ) && !stub.seen_at("/v1/models").is_empty()),
        "the start's ask is answered"
    );
    // The answer has reached the link.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    let mut session = with
        .test
        .manager
        .begin_live_decode(&id(ULTRA), with.test.settings.clone(), true)
        .expect("a live decode");
    session.feed(vec![0.0; SECOND]);
    meanwhile();
    let ended = Instant::now();
    let held_at_end = with.test.manager.holding_engine();
    let text = session
        .finish(SECOND)
        .map_err(|error| error.to_string())
        .map(|result| result.map(|done| done.text).unwrap_or_default());
    let lost = ended.elapsed();
    eprintln!("a second sent while spoken: lost {lost:?} after the recording's end");
    Dictated {
        text,
        lost,
        held_at_end,
    }
}

/// The line dies while the person speaks: the server took the connection of
/// the piece sent while it was spoken, and from then on answers nothing, the
/// model list neither. Once the wait for that piece is over, the link asks
/// for the dictation, finds the server away, and both requests end then:
/// this computer writes the text after the wait and an ask's limit, as it
/// did before the first answer of the two counted, and not after a run's
/// whole limit (a minute).
#[test]
fn a_line_that_dies_while_spoken_costs_the_wait_and_one_ask() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
    let stub = stub.unwrap();
    let never = Duration::from_secs(600);

    let dictated = dictate_ahead(&with, &stub, || {
        stub.answer("/v1/models", vec![Answer::json(200, MODELS).after(never)]);
        stub.answer(
            "/v1/audio/transcriptions",
            vec![Answer::json(200, r#"{"text":"late"}"#).after(never)],
        );
    });

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Server));
    let bound = wait_ahead() + rhythm().models_limit + ROOM;
    assert!(dictated.lost <= bound, "lost {:?}", dictated.lost);
    assert!(
        with.said_so(),
        "a notice says that the server didn't write it"
    );
    assert!(
        stub.seen_at("/v1/audio/transcriptions").len() <= 2,
        "the piece went out twice at most"
    );
}

/// A line that is slow but alive: the model list answers, the piece takes
/// five seconds. The link's ask after the wait finds the server there,
/// nothing ends, and the late text counts as soon as it comes.
#[test]
fn a_slow_line_that_lives_gives_its_late_text() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
    let stub = stub.unwrap();
    let slow = Duration::from_secs(5);

    let dictated = dictate_ahead(&with, &stub, || {
        stub.answer(
            "/v1/audio/transcriptions",
            vec![Answer::json(200, &format!(r#"{{"text":"{SERVER_TEXT}"}}"#)).after(slow)],
        );
    });

    assert_eq!(dictated.text.as_deref(), Ok(SERVER_TEXT));
    assert!(dictated.lost <= slow + ROOM, "lost {:?}", dictated.lost);
    assert!(!with.said_so(), "nobody is told");
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert!(stub.seen_at("/v1/audio/transcriptions").len() <= 2);
    assert_eq!(
        stub.seen_at("/v1/models").len(),
        2,
        "the dictation's start asked, and the link once more after the wait"
    );
}

/// The server is busy while the person speaks: the model list answers 503
/// once the dictation's start was answered, and the piece sent while it was
/// spoken gets no answer. Once the wait for that piece is over, the link
/// asks for the dictation and finds the server busy: for this dictation
/// that counts as a server away, both requests end, and this computer
/// writes the text after the wait and that ask, as for a line that died,
/// not after a run's whole limit (a minute). The notice says that the
/// server was busy, and the model stays here for the pause after a busy
/// server, as it did when the run gave up after its limit.
#[test]
fn a_busy_server_whose_piece_gets_no_answer_costs_the_wait_and_one_ask() {
    let (with, stub) = started_after_a_kept_offer(Server::Answers, false);
    let stub = stub.unwrap();
    let never = Duration::from_secs(600);

    let dictated = dictate_ahead(&with, &stub, || {
        stub.answer(
            "/v1/models",
            vec![Answer::json(503, r#"{"error":{"code":"busy"}}"#)],
        );
        stub.answer(
            "/v1/audio/transcriptions",
            vec![Answer::json(200, r#"{"text":"late"}"#).after(never)],
        );
    });

    assert_eq!(dictated.text.as_deref(), Ok(RecordingRuns::TEXT));
    assert_eq!(dictated.held_at_end, Some(Engine::Server));
    let bound = wait_ahead() + rhythm().models_limit + ROOM;
    assert!(dictated.lost <= bound, "lost {:?}", dictated.lost);
    let told: Vec<Option<String>> = with
        .notices
        .take()
        .into_iter()
        .filter_map(|call| match call {
            NoticeCall::Raise(notice) | NoticeCall::RaiseWithoutOverlay(notice)
                if notice.code == NoticeCode::ServerDidNotTranscribe =>
            {
                Some(notice.detail)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        vec![Some("busy".to_string())],
        "the notice names a busy server"
    );
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(
        with.test.manager.kept_back(),
        Some(ServerDown::Busy),
        "the model stays here for the pause after a busy server, as before"
    );
    assert!(
        stub.seen_at("/v1/audio/transcriptions").len() <= 2,
        "the piece went out twice at most"
    );
    // The link's answer to the ends of both runs, if any, is in.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        stub.seen_at("/v1/models").len(),
        2,
        "the dictation's start asked, and the link once more after the wait"
    );
}

/// The server answers its model list with 503 to a look while the piece
/// sent while it was spoken is on its way, and the piece's text comes
/// within its wait: nothing ends, since no piece went unanswered, and the
/// server's text counts.
#[test]
fn a_busy_list_ends_no_piece_that_answers_within_its_wait() {
    // The look asks however recently the start's ask did.
    let (with, stub) = started_in(
        Rhythm {
            gap: Duration::ZERO,
            ..rhythm()
        },
        Server::Answers,
        false,
        |address| SharplightTarget::from_settings(address, KEY),
    );
    let stub = stub.unwrap();
    let within = wait_ahead() / 2;

    let dictated = dictate_ahead(&with, &stub, || {
        stub.answer(
            "/v1/models",
            vec![Answer::json(503, r#"{"error":{"code":"busy"}}"#)],
        );
        stub.answer(
            "/v1/audio/transcriptions",
            vec![Answer::json(200, &format!(r#"{{"text":"{SERVER_TEXT}"}}"#)).after(within)],
        );
        with.client.look(true);
        assert!(
            wait_until(|| with.client.last_down() == Some(ServerDown::Busy)),
            "the look found the server busy"
        );
    });

    assert_eq!(dictated.text.as_deref(), Ok(SERVER_TEXT));
    assert!(dictated.lost <= within + ROOM, "lost {:?}", dictated.lost);
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 1);
}
