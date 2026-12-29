//! DanyWhere: each way DanyWhere's service (a Sharplight server) can't take
//! a dictation, against the stub server, on a computer with the dictation's
//! model and on one without: what becomes of the dictation, and which
//! reason the person reads (`server_dictation::ServerNeeded`), in the
//! dictation's notice and in the tray's and the footer's line
//! (`dictation_place`) alike.
//!
//! The states:
//!
//! 1. the sign-in has run out and can't be renewed;
//! 2. signed in, and not let in yet;
//! 3. an account that was let in and no longer is (the server refuses its
//!    token);
//! 4. the server is busy (429 or 503, with and without `Retry-After`);
//! 5. the server doesn't answer (a refused connection, a name that doesn't
//!    resolve, a connection that hangs);
//! 6. something in between answers in the server's place (an HTML page with
//!    200, a redirect to one, a block page with 403, a TLS handshake that
//!    fails);
//! 7. the server offers no model for the dictation;
//! 8. any of them after the dictation's start found the server answering.
//!
//! A computer with the model's files transcribes itself; one without keeps
//! the recording for History (`ServerNeededForModel`, which the dictation's
//! end saves with its recording). The rhythm is five times faster than the
//! app's. The model list has the app's own limit, so a test machine that
//! stalls a moment never turns a server that answers into one not reached;
//! only where nothing answers (state 5, and the TLS handshake of state 6,
//! which the stub never answers) is it a fifth of it, so the hanging
//! connection costs a second, not five.

use super::*;
use crate::sharplight_client::stub::{Answer, Stub};
use crate::sharplight_client::{
    keep_offer_in, BearerFault, BearerFuture, BearerSource, Rhythm, SharplightClient,
    SharplightTarget, MODELS_LIMIT,
};
use danywhere_core::dictation_place::{self, DictationPlace, SelectedModel};
use danywhere_core::helper_rescue::server_run_limit;
use danywhere_core::server_choice::ChosenServer;
use danywhere_core::server_dictation::{
    self, ServerCredential, ServerNeeded, ServerNeededForModel,
};
use danywhere_core::server_sign::Holder;
use danywhere_core::sharplight_server::ServerKind;
use danywhere_core::speech_server::{ServerDown, ServerLink};
use std::sync::atomic::AtomicUsize;

/// The test key; no key of a person's.
const KEY: &str = "sl_test_key";

/// The rhythm of a link whose model list may take `models_limit`.
fn rhythm(models_limit: Duration) -> Rhythm {
    Rhythm {
        models_limit,
        ..Rhythm::APP.faster(5)
    }
}

/// The model list's limit where the server doesn't answer: a fifth of the
/// app's, so a test needn't wait the app's whole limit for nothing.
const UNANSWERED_LIMIT: Duration = Duration::from_secs(1);

/// How long a dictation, and each step of its start, is waited for: far
/// longer than the asks and pauses it may wait for (a busy server's `Retry-After`,
/// the piece asked once more, the link's ask after it: seconds), however busy
/// the machine, and half of the least a run's whole limit is
/// (`server_run_limit`, a minute), which a dictation that hangs waits for.
const SOON: Duration = Duration::from_secs(30);

const LISTED: [(&str, Option<&str>); 2] = [
    ("parakeet-ultra", Some("task")),
    ("nemotron-3.5-asr-streaming-0.6b", None),
];

const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model","sharplight":{"kind":"task"}},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;

/// A list that names only the live model: nothing writes a dictation.
const LIVE_ONLY: &str = r#"{"object":"list","data":[
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;

const REFUSED: &str = r#"{"error":{"message":"invalid token","code":"invalid_api_key"}}"#;
const BUSY: &str = r#"{"error":{"message":"busy","code":"rate_limit_exceeded"}}"#;

/// A sign-in that gives `token`, or why it gives none.
struct SignIn(Result<&'static str, BearerFault>);

impl BearerSource for SignIn {
    fn identity(&self) -> String {
        "a test's sign-in".to_string()
    }

    fn bearer(&self) -> BearerFuture<'_> {
        let answer = self.0.map(str::to_string);
        Box::pin(async move { answer })
    }

    /// No renewal of its own: the next token it gives.
    fn renew_refused(&self, _token: &str) -> BearerFuture<'_> {
        self.bearer()
    }
}

/// Where the server is.
#[derive(Clone, Copy)]
enum Where {
    /// The stub, over HTTP.
    Stub,
    /// The stub's port over HTTPS: the TLS handshake fails, as with a
    /// certificate that isn't valid.
    StubOverTls,
    /// A port nobody listens on.
    Refuses,
    /// A name that doesn't resolve.
    NoSuchName,
}

/// One state: the server, what the app asks with, and what the person is
/// to read.
struct State {
    name: &'static str,
    at: Where,
    /// The model list's answers in order, the last one again after them.
    models: Vec<Answer>,
    /// The pieces' answers.
    pieces: Vec<Answer>,
    /// Other paths' answers (a redirect's target).
    others: Vec<(&'static str, Answer)>,
    /// A sign-in, else the pasted key.
    sign_in: Option<Result<&'static str, BearerFault>>,
    /// What the app's sign-in says of itself then (`credential_of`).
    credential: ServerCredential,
    /// The reason the person reads.
    reason: ServerNeeded,
    /// Only the dictation's pieces are refused, the model list answers:
    /// the reason is that dictation's alone, and the line and the next
    /// dictation's start follow the server, which the next one asks first.
    pieces_alone: bool,
    /// How long the link's model list may take: the app's limit, unless
    /// the server doesn't answer ([`State::unanswered`]).
    models_limit: Duration,
}

impl State {
    fn new(name: &'static str, models: Vec<Answer>, reason: ServerNeeded) -> Self {
        Self {
            name,
            at: Where::Stub,
            models,
            pieces: vec![Answer::json(200, r#"{"text":"from the server"}"#)],
            others: Vec::new(),
            sign_in: None,
            credential: ServerCredential::PastedKey,
            reason,
            pieces_alone: false,
            models_limit: MODELS_LIMIT,
        }
    }

    /// The server doesn't answer: the model list gives up after
    /// [`UNANSWERED_LIMIT`], which is all a test of it waits for.
    fn unanswered(mut self) -> Self {
        self.models_limit = UNANSWERED_LIMIT;
        self
    }

    fn pieces_alone(mut self) -> Self {
        self.pieces_alone = true;
        self
    }

    fn signed_in(
        mut self,
        token: Result<&'static str, BearerFault>,
        credential: ServerCredential,
    ) -> Self {
        self.sign_in = Some(token);
        self.credential = credential;
        self
    }

    fn pieces(mut self, pieces: Vec<Answer>) -> Self {
        self.pieces = pieces;
        self
    }

    fn at(mut self, at: Where) -> Self {
        self.at = at;
        self
    }

    fn other(mut self, path: &'static str, answer: Answer) -> Self {
        self.others.push((path, answer));
        self
    }
}

/// A link that kept the server's offer from the run before (connected at
/// once, nothing asked) beside a manager whose dictation's model is
/// Parakeet Ultra, its files here unless `missing`.
struct Rig {
    test: Setup,
    client: SharplightClient,
    /// The link's rhythm.
    rhythm: Rhythm,
    notices: Arc<RecordingNotices>,
    /// What [`Rig::server_did_not_transcribe`] took from `notices`.
    seen: std::sync::Mutex<Vec<Option<String>>>,
    _stub: Option<Stub>,
    _dir: tempfile::TempDir,
}

fn rig(state: &State, missing: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sharplight-offer.json");
    let stub = Stub::start();
    stub.answer("/v1/models", state.models.clone());
    stub.answer("/v1/audio/transcriptions", state.pieces.clone());
    for (path, answer) in &state.others {
        stub.answer(path, vec![answer.clone()]);
    }
    let address = match state.at {
        Where::Stub => stub.base(),
        Where::StubOverTls => stub.base().replacen("http://", "https://", 1),
        Where::Refuses => format!("{}/v1", danywhere_core::test_ports::refused_url()),
        Where::NoSuchName => "http://server.invalid/v1".to_string(),
    };
    let target = match state.sign_in {
        Some(token) => SharplightTarget::signed_in(&address, Arc::new(SignIn(token))),
        None => SharplightTarget::from_settings(&address, KEY),
    }
    .unwrap();
    keep_offer_in(&file, &target, &LISTED);
    let rhythm = rhythm(state.models_limit);
    let client = SharplightClient::start_keeping_with(rhythm, &file);
    client.set_target(Some(target));
    assert!(wait_until(|| client.offer().is_some()), "the kept offer");
    let chosen = ChosenServer::new(vec![(
        Arc::new(client.runs()) as Arc<dyn RunEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
    )]);
    let missing: &[&str] = if missing { &[ULTRA] } else { &[] };
    let credential = state.credential;
    let recognition = chosen
        .recognition()
        .with_credential(Arc::new(move || credential));
    let (test, fakes) = setup_on_missing(
        settings(),
        Some(Arc::new(recognition)),
        Journal::default(),
        missing,
    );
    Rig {
        test,
        client,
        rhythm,
        notices: fakes.notices,
        seen: std::sync::Mutex::default(),
        _stub: Some(stub),
        _dir: dir,
    }
}

impl Rig {
    /// The stub server.
    fn stub(&self) -> &Stub {
        self._stub.as_ref().expect("a stub")
    }

    /// A dictation as the app runs one, whose recording ends once the
    /// start's ask has answered ([`Speaking::PastTheStartsAsk`]) or after a
    /// time; fails where its text takes longer than [`SOON`] after that.
    fn dictate(&self, model: &str, speaking: Speaking) -> anyhow::Result<String> {
        self.dictate_measured(model, speaking).text
    }

    /// [`dictate`](Self::dictate), with who held the model when the
    /// recording ended and how long the dictation took after that.
    fn dictate_measured(&self, model: &str, speaking: Speaking) -> Dictated {
        let started = Instant::now();
        self.client.before_use();
        self.test.manager.initiate_model_load(model, false);
        let length = match speaking {
            Speaking::PastTheStartsAsk | Speaking::PastTheStartsAskAndItsTakeBack => {
                // The start's ask runs its whole limit at most, on the
                // computer's clock, as in the app; nothing else is waited for.
                let limit = self.rhythm.models_limit + SOON;
                assert!(
                    within(limit, || self.client.quiet()),
                    "the start's ask never answered"
                );
                self.client.others_had_their_turn();
                // And the start's load, and what the ask's answer started
                // (a model taken back from a server found away is loaded
                // here while the person still speaks), for the 300 ms these
                // tests spoke past the ask's limit at most: a load that
                // reached the server after the ask found it away leaves the
                // model there until the dictation's run hands it back.
                assert!(
                    within(limit, || self.test.manager.holder() != Holder::Loading),
                    "the start's load never ended"
                );
                match speaking {
                    Speaking::PastTheStartsAskAndItsTakeBack => {
                        // A model taken back leaves the server's slot before
                        // its load here begins; meanwhile nobody holds it.
                        within(limit, || {
                            self.start_settled() && self.test.manager.holder() != Holder::Nobody
                        });
                    }
                    _ => {
                        within(Duration::from_millis(300), || self.start_settled());
                    }
                }
                speaking_length()
            }
            Speaking::For(length) => {
                std::thread::sleep(length.saturating_sub(started.elapsed()));
                length
            }
        };
        let ended = Instant::now();
        let held_at_the_end = self.test.manager.holder();
        let (done, text) = std::sync::mpsc::channel();
        let manager = self.test.manager.clone();
        let mut settings = self.test.settings.clone();
        settings.selected_model = model.to_string();
        let samples = (length.as_secs_f64() * SECOND as f64) as usize;
        assert!(
            SOON < server_run_limit(samples),
            "a run's whole limit is told apart"
        );
        std::thread::spawn(move || {
            let _ = done.send(manager.transcribe(vec![0.0; samples], &settings));
        });
        let result = text
            .recv_timeout(SOON)
            .unwrap_or_else(|_| panic!("the dictation lost more than {SOON:?}"));
        Dictated {
            text: result,
            held_at_the_end,
            lost: ended.elapsed(),
        }
    }

    /// The dictation's start has done what it usually does while the
    /// person speaks: no load is under way, and a model whose files are here
    /// isn't left with a server the link found away or busy, which
    /// `TranscriptionManager::server_away` takes it back from.
    fn start_settled(&self) -> bool {
        match self.test.manager.holder() {
            Holder::Loading => false,
            Holder::Server {
                runs_here: true, ..
            } => !matches!(
                self.client.last_down(),
                Some(ServerDown::Unreachable | ServerDown::Busy)
            ),
            _ => true,
        }
    }

    /// The settings as the app has them: DanyWhere's service in use.
    fn app_settings(&self) -> AppSettings {
        let mut settings = self.test.settings.clone();
        settings.server_kind = ServerKind::Sharplight;
        settings
    }

    /// The tray's and the footer's line for `model`, with or without its
    /// files here.
    fn place(&self, state: &State, model: &str, files_here: bool) -> Option<DictationPlace> {
        dictation_place::of_kept(
            &self.app_settings(),
            Some(&self.client),
            &SelectedModel {
                id: model,
                name: "Parakeet Ultra",
                files_here,
                files_idle: false,
            },
            state.credential,
            self.test.manager.kept_back(),
        )
    }

    /// The details of every notice that the server didn't transcribe,
    /// raised so far, in order.
    fn server_did_not_transcribe(&self) -> Vec<Option<String>> {
        let mut seen = self.seen.lock().unwrap();
        seen.extend(
            self.notices
                .take()
                .into_iter()
                .filter_map(|call| match call {
                    NoticeCall::Raise(notice) | NoticeCall::RaiseWithoutOverlay(notice)
                        if notice.code == NoticeCode::ServerDidNotTranscribe =>
                    {
                        Some(notice.detail)
                    }
                    _ => None,
                }),
        );
        seen.clone()
    }
}

/// What [`Rig::dictate_measured`] saw of a dictation.
struct Dictated {
    /// Its text.
    text: anyhow::Result<String>,
    /// Who held its model when its recording ended.
    held_at_the_end: Holder,
    /// How long it took after its recording's end.
    lost: Duration,
}

/// How long a dictation speaks.
#[derive(Clone, Copy)]
enum Speaking {
    /// Until the start's ask answered, which a hanging server lets run its
    /// whole limit: the recording holds [`speaking_length`] of audio.
    PastTheStartsAsk,
    /// As [`PastTheStartsAsk`](Self::PastTheStartsAsk), and on until the
    /// start settled ([`Rig::start_settled`]) and somebody holds the model,
    /// however long a busy machine lets its threads wait: a person speaks
    /// for seconds, the tests for as long as their machine needs.
    PastTheStartsAskAndItsTakeBack,
    /// This long, whatever the start's ask does meanwhile.
    For(Duration),
}

/// How much audio a dictation past the start's ask holds: the length it
/// spoke for when the tests waited for the ask's whole limit, then
/// [`UNANSWERED_LIMIT`], on the computer's clock.
fn speaking_length() -> Duration {
    UNANSWERED_LIMIT + Duration::from_millis(300)
}

/// `state` on a computer without the model's files: the dictation keeps
/// its recording for History, and both the notice and the line say the
/// state's reason.
fn without_files(state: State) {
    let rig = rig(&state, true);
    let model = id(ULTRA);

    let result = rig.dictate(&model, Speaking::PastTheStartsAsk);

    let error = result.expect_err(state.name);
    assert!(
        error.downcast_ref::<ServerNeededForModel>().is_some(),
        "{}: the recording waits for History, not '{error}'",
        state.name
    );
    // The dictation's end: its notice and History.
    assert_eq!(
        server_dictation::why_not_written(Some(&rig.client), state.credential, &model),
        state.reason,
        "{}: the notice's reason",
        state.name
    );
    if state.pieces_alone {
        // The next dictation's start, and the line: the server, which the
        // next dictation asks first.
        assert_eq!(
            server_dictation::without_files(Some(&rig.client), state.credential, &model),
            Some(Ok(())),
            "{}: the next dictation's start",
            state.name
        );
        assert_eq!(
            rig.place(&state, &model, false),
            Some(DictationPlace::DanywhereServer),
            "{}: the tray's and the footer's line",
            state.name
        );
        return;
    }
    assert_eq!(
        server_dictation::without_files(Some(&rig.client), state.credential, &model),
        Some(Err(state.reason)),
        "{}: the next dictation's start",
        state.name
    );
    assert_eq!(
        rig.place(&state, &model, false),
        Some(DictationPlace::WaitsInHistory {
            reason: state.reason
        }),
        "{}: the tray's and the footer's line",
        state.name
    );
}

/// `state` on a computer with the model's files: this computer writes the
/// text, says so, and the line says the state's reason.
fn with_files(state: State) {
    let rig = rig(&state, false);
    let model = id(ULTRA);

    let result = rig.dictate(&model, Speaking::PastTheStartsAsk);

    assert_eq!(
        result.map_err(|error| error.to_string()).as_deref(),
        Ok(RecordingRuns::TEXT),
        "{}: this computer writes the text",
        state.name
    );
    // The notice names the state's reason, as the line does: it is raised
    // once the link's ask after a failed piece has answered.
    let reason = Some(state.reason.id().to_string());
    wait_until(|| rig.server_did_not_transcribe().last() == Some(&reason));
    let raised = rig.server_did_not_transcribe();
    assert!(
        !raised.is_empty(),
        "{}: a notice says that the server didn't",
        state.name
    );
    assert_eq!(
        raised.last(),
        Some(&reason),
        "{}: the notice's reason, of {raised:?}; pieces at the server: {}",
        state.name,
        rig.stub().seen_at("/v1/audio/transcriptions").len()
    );
    // The line follows the link, whose ask after a failed piece may still
    // be under way when the text is there. Where only the pieces were
    // refused, this computer keeps the model back for a while before it
    // goes back to the server, and the line says so meanwhile, with the
    // piece's reason.
    let expected = Some(DictationPlace::LocalServerDown {
        model: "Parakeet Ultra".to_string(),
        reason: state.reason,
    });
    wait_until(|| rig.place(&state, &model, true) == expected);
    assert_eq!(
        rig.place(&state, &model, true),
        expected,
        "{}: the tray's and the footer's line",
        state.name
    );
}

fn both(state: impl Fn() -> State) {
    without_files(state());
    with_files(state());
}

// 1. The sign-in has run out and can't be renewed.

fn sign_in_ended() -> State {
    State::new(
        "sign-in ended",
        vec![Answer::json(200, MODELS)],
        ServerNeeded::SignInExpired,
    )
    .signed_in(Err(BearerFault::Expired), ServerCredential::Expired)
}

#[test]
fn state_1_a_sign_in_that_ended_says_sign_in_again() {
    both(sign_in_ended);
}

// 2. Signed in, not let in yet.

fn not_let_in_yet() -> State {
    State::new(
        "not let in",
        vec![Answer::json(200, MODELS)],
        ServerNeeded::NotUnlocked,
    )
    .signed_in(Err(BearerFault::NotUnlocked), ServerCredential::NotUnlocked)
}

#[test]
fn state_2_a_person_not_let_in_yet_hears_so() {
    both(not_let_in_yet);
}

// 3. Let in once, and no longer: the server refuses the token.

fn no_longer_let_in() -> State {
    State::new(
        "no longer let in",
        vec![Answer::json(401, REFUSED)],
        ServerNeeded::NotUnlocked,
    )
    .signed_in(Ok("token"), ServerCredential::SignedIn)
    .pieces(vec![Answer::json(401, REFUSED)])
}

#[test]
fn state_3_an_account_no_longer_let_in_is_not_told_of_an_access_key() {
    both(no_longer_let_in);
}

// 4. Busy.

fn busy(status: u16, retry_after: Option<&str>) -> State {
    let answer = |status| {
        let answer = Answer::json(status, BUSY);
        match retry_after {
            Some(seconds) => answer.with_header("Retry-After", seconds),
            None => answer,
        }
    };
    State::new("busy", vec![answer(status)], ServerNeeded::Busy).pieces(vec![answer(status)])
}

#[test]
fn state_4_a_busy_server_says_busy_with_429_and_503() {
    for (status, retry_after) in [(429, None), (429, Some("1")), (503, None), (503, Some("1"))] {
        both(|| busy(status, retry_after));
    }
}

/// A busy server whose answer comes late, later than a fifth of the start's
/// ask's limit and well within it, is still busy: a test machine that
/// stalls a moment (GitHub's Windows runners do) never turns it into one
/// that isn't reached.
#[test]
fn state_4_a_busy_server_that_answers_late_within_the_limit_says_busy() {
    let late = UNANSWERED_LIMIT + Duration::from_millis(250);
    both(|| {
        State::new(
            "busy and late",
            vec![Answer::json(503, BUSY).after(late)],
            ServerNeeded::Busy,
        )
        .pieces(vec![Answer::json(503, BUSY)])
    });
}

// 5. The server doesn't answer.

#[test]
fn state_5_a_server_that_isnt_reached_says_so() {
    let unreachable = |at| {
        State::new(
            "unreachable",
            vec![Answer::json(200, MODELS)],
            ServerNeeded::Unreachable,
        )
        .at(at)
        .unanswered()
    };
    both(|| unreachable(Where::Refuses));
    both(|| unreachable(Where::NoSuchName));
    // A connection that hangs: the start's ask gives up after its limit.
    let never = Duration::from_secs(600);
    both(|| {
        State::new(
            "hangs",
            vec![Answer::json(200, MODELS).after(never)],
            ServerNeeded::Unreachable,
        )
        .pieces(vec![Answer::json(200, r#"{"text":"late"}"#).after(never)])
        .unanswered()
    });
}

// 6. Something in between answers in the server's place.

#[test]
fn state_6_something_in_between_is_neither_an_empty_list_nor_a_sign_out() {
    let between = |name, models: Answer| {
        State::new(name, vec![models], ServerNeeded::Unreachable)
            .pieces(vec![Answer::html(200)])
            .signed_in(Ok("token"), ServerCredential::SignedIn)
    };
    both(|| between("a sign-in page", Answer::html(200)));
    both(|| between("a block page", Answer::html(403)));
    both(|| between("network sign-in required", Answer::html(511)));
    // A page in HTML is something in between whatever its status says:
    // the model list, a piece and the sign-in follow one rule.
    both(|| between("a page that says busy", Answer::html(503)));
    both(|| between("a page that says too many", Answer::html(429)));
    both(|| {
        between(
            "a redirect",
            Answer::json(302, "").with_header("Location", "/portal"),
        )
        .other("/portal", Answer::html(200))
    });
    both(|| {
        State::new(
            "TLS",
            vec![Answer::json(200, MODELS)],
            ServerNeeded::Unreachable,
        )
        .at(Where::StubOverTls)
        // The stub reads a request's head and never answers the client's
        // hello: the handshake fails at the model list's limit.
        .unanswered()
    });
}

// 7. No model for the dictation.

#[test]
fn state_7_a_server_without_a_model_for_the_dictation_says_so() {
    // The model chosen isn't offered: the recording waits.
    let state = State::new(
        "not offered",
        vec![Answer::json(200, LIVE_ONLY)],
        ServerNeeded::NotOffered,
    )
    .pieces(vec![Answer::json(
        404,
        r#"{"error":{"message":"no such model","code":"model_not_found"}}"#,
    )]);
    let rig = rig(&state, true);
    let model = id(ULTRA);
    let error = rig
        .dictate(&model, Speaking::PastTheStartsAsk)
        .expect_err("nothing writes it");
    assert!(error.downcast_ref::<ServerNeededForModel>().is_some());
    assert_eq!(
        server_dictation::without_files(Some(&rig.client), state.credential, &model),
        Some(Err(ServerNeeded::NotOffered))
    );
    // On the server's way no model is chosen while the server writes none
    // of the person's languages: the line says so, as the notice does.
    assert_eq!(
        server_dictation::without_files(Some(&rig.client), state.credential, ""),
        Some(Err(ServerNeeded::NoModelForLanguages))
    );
    assert_eq!(
        rig.place(&state, "", false),
        Some(DictationPlace::WaitsInHistory {
            reason: ServerNeeded::NoModelForLanguages
        })
    );
    // With the files here, this computer writes it, and nothing warns.
    let rig = rig_with_files(&state);
    assert_eq!(
        rig.dictate(&model, Speaking::PastTheStartsAsk)
            .map_err(|error| error.to_string())
            .as_deref(),
        Ok(RecordingRuns::TEXT)
    );
    assert!(matches!(
        rig.place(&state, &model, true),
        Some(DictationPlace::Local { .. })
    ));
}

fn rig_with_files(state: &State) -> Rig {
    rig(state, false)
}

// 8. Any of them once the dictation's start found the server answering:
// the start's ask gets the list, the pieces and every ask after them don't.

#[test]
fn state_8_a_failure_after_the_start_says_the_same_as_before_it() {
    let after_start = |name, later: Answer, piece: Answer, reason| {
        State::new(name, vec![Answer::json(200, MODELS), later], reason).pieces(vec![piece])
    };
    both(|| {
        after_start(
            "refused after the start",
            Answer::json(401, REFUSED),
            Answer::json(401, REFUSED),
            ServerNeeded::NotUnlocked,
        )
        .signed_in(Ok("token"), ServerCredential::SignedIn)
    });
    both(|| {
        after_start(
            "busy after the start",
            Answer::json(503, BUSY),
            Answer::json(503, BUSY),
            ServerNeeded::Busy,
        )
    });
    both(|| {
        after_start(
            "something in between after the start",
            Answer::html(200),
            Answer::html(200),
            ServerNeeded::Unreachable,
        )
    });
}

// 4 and 6 in the pieces alone: the model list answers, and only the
// dictation's pieces are refused (a limit on transcriptions, a full queue,
// a page in between for the uploads). The link's ask after the piece finds
// the server answering; the reason is the piece's all the same.

#[test]
fn state_4_a_server_busy_with_pieces_alone_says_busy() {
    for (status, retry_after) in [(429, None), (429, Some("1")), (503, None)] {
        both(|| {
            let answer = Answer::json(status, BUSY);
            let answer = match retry_after {
                Some(seconds) => answer.with_header("Retry-After", seconds),
                None => answer,
            };
            State::new(
                "busy with pieces alone",
                vec![Answer::json(200, MODELS)],
                ServerNeeded::Busy,
            )
            .pieces(vec![answer])
            .pieces_alone()
        });
    }
}

/// What the server's model list does once the dictation's piece was
/// refused, although the server runs: no answer at all, a front that has
/// lost it, and none within the limit.
fn no_list_any_more() -> [(&'static str, Answer); 3] {
    [
        ("the list's connection ends", Answer::hang_up()),
        ("the list answers 502", Answer::json(502, "{}")),
        (
            "the list never answers",
            Answer::json(200, MODELS).after(Duration::from_secs(600)),
        ),
    ]
}

/// A dictation whose start's ask found the server answering, whose piece
/// gets `pieces`, and whose link's ask after it finds `later`: both on a
/// computer without the model's files and on one with them the person reads
/// `reason`, while the next dictation's start and the line without the
/// files follow the link, which doesn't reach the server.
fn the_piece_says(what: &str, pieces: &[Answer], later: &Answer, reason: ServerNeeded) {
    let state = || {
        State::new(
            "the server is lost after the piece",
            vec![Answer::json(200, MODELS), later.clone()],
            reason,
        )
        .pieces(pieces.to_vec())
        .signed_in(Ok("token"), ServerCredential::SignedIn)
        .unanswered()
    };
    let model = id(ULTRA);

    let without = rig(&state(), true);
    assert!(without.dictate(&model, Speaking::PastTheStartsAsk).is_err());
    if reason == ServerNeeded::Unreachable {
        // Nothing but the link's ask can say so, and no dictation waits for
        // the one after a lost piece.
        wait_until(|| without.client.last_down().is_some());
    }
    assert_eq!(
        server_dictation::why_not_written(
            Some(&without.client),
            ServerCredential::SignedIn,
            &model
        ),
        reason,
        "{what}: the dictation's end"
    );
    assert!(
        wait_until(|| without.client.last_down() == Some(ServerDown::Unreachable)),
        "{what}: the link's ask after the piece"
    );
    assert_eq!(
        server_dictation::without_files(Some(&without.client), ServerCredential::SignedIn, &model),
        Some(Err(ServerNeeded::Unreachable)),
        "{what}: the next dictation's start"
    );

    let with = rig(&state(), false);
    assert_eq!(
        with.dictate(&model, Speaking::PastTheStartsAsk)
            .map_err(|error| error.to_string())
            .as_deref(),
        Ok(RecordingRuns::TEXT),
        "{what}: this computer writes the text"
    );
    wait_until(|| !with.server_did_not_transcribe().is_empty());
    assert_eq!(
        with.server_did_not_transcribe(),
        vec![Some(reason.id().to_string())],
        "{what}: the notice's reason"
    );
}

/// The server itself refused the piece, and the link's ask right after it
/// gets no answer: the person reads why the server refused, not that it
/// wasn't reached.
#[test]
fn state_4_a_busy_server_whose_list_fails_after_the_piece_still_says_busy() {
    for (what, later) in no_list_any_more() {
        for status in [429, 503] {
            the_piece_says(
                &format!("{status}, then {what}"),
                &[Answer::json(status, BUSY)],
                &later,
                ServerNeeded::Busy,
            );
        }
        the_piece_says(
            &format!("401, then {what}"),
            &[Answer::json(401, REFUSED)],
            &later,
            ServerNeeded::NotUnlocked,
        );
    }
}

/// The server said that it is busy, and the piece sent once more after the
/// wait gets no answer: busy is the last the server said.
#[test]
fn state_4_a_busy_server_that_drops_the_piece_sent_again_still_says_busy() {
    for (what, later) in no_list_any_more() {
        the_piece_says(
            &format!("429, no answer, then {what}"),
            &[Answer::json(429, BUSY), Answer::hang_up()],
            &later,
            ServerNeeded::Busy,
        );
    }
}

/// A piece without any answer stays one that didn't reach the server.
#[test]
fn state_5_a_piece_without_an_answer_says_not_reached() {
    for (what, later) in no_list_any_more() {
        the_piece_says(
            &format!("no answer, then {what}"),
            &[Answer::hang_up()],
            &later,
            ServerNeeded::Unreachable,
        );
    }
}

#[test]
fn state_6_a_page_in_between_for_pieces_alone_says_not_reached() {
    for status in [200, 500] {
        both(|| {
            State::new(
                "a page in between for pieces alone",
                vec![Answer::json(200, MODELS)],
                ServerNeeded::Unreachable,
            )
            .pieces(vec![Answer::html(status)])
            .pieces_alone()
        });
    }
}

#[test]
fn state_3_a_token_refused_for_pieces_alone_says_not_let_in() {
    both(|| {
        State::new(
            "a token refused for pieces alone",
            vec![Answer::json(200, MODELS)],
            ServerNeeded::NotUnlocked,
        )
        .signed_in(Ok("token"), ServerCredential::SignedIn)
        .pieces(vec![Answer::json(401, REFUSED)])
        .pieces_alone()
    });
}

// 4 once more: a busy server is away as one not reached is. Found busy at
// the dictation's start, it hands a model whose files are here back to
// this computer while the person still speaks, so nothing waits for the
// busy server after the recording's end; and once the link reaches it
// again, the next dictation goes there.

#[test]
fn state_4_a_server_busy_at_the_start_hands_the_model_back_at_once_and_takes_it_again() {
    busy_at_the_start(Duration::ZERO);
}

/// On a busy machine the run on this computer takes long, as everything
/// does there: that is no wait for the busy server. (Measured under load:
/// the recording's end took up to 870 ms, of which its threads were on the
/// processor for 15 to 20 ms and waited for it the rest.)
#[test]
fn state_4_on_a_busy_machine_a_slow_run_here_is_no_wait_for_the_busy_server() {
    busy_at_the_start(Duration::from_millis(500));
}

/// Nothing waited for the busy server after the recording's end: no piece
/// went to it, and the model was back here when the recording ended, taken
/// back while the person spoke, so the end neither loads it nor asks the
/// server. (These two are what the end's time showed; the time itself
/// isn't held to a limit, since on a busy machine the end's threads wait
/// for the processor far longer than they work: measured, 15 to 20 ms on
/// it in an end of 560 to 990 ms. It is printed.)
fn nothing_waited_for_the_busy_server(rig: &Rig, status: u16, dictated: &Dictated, model: &str) {
    assert_eq!(
        rig.stub().seen_at("/v1/audio/transcriptions").len(),
        0,
        "{status}: no piece waits for the busy server"
    );
    assert_eq!(
        dictated.held_at_the_end,
        Holder::Here {
            model_id: model.to_string()
        },
        "{status}: the model is back here while the person speaks"
    );
    println!("{status}: the recording's end took {:?}", dictated.lost);
}

/// [`state_4_a_server_busy_at_the_start_hands_the_model_back_at_once_and_takes_it_again`],
/// each run on this computer taking `run_here_takes`.
fn busy_at_the_start(run_here_takes: Duration) {
    for status in [429, 503] {
        let state = State::new(
            "busy at the start",
            vec![Answer::json(status, BUSY)],
            ServerNeeded::Busy,
        );
        let rig = rig(&state, false);
        *lock(&rig.test.helper.during_run) =
            Some(Box::new(move || std::thread::sleep(run_here_takes)));
        // The pause after a busy server, on a clock the test moves.
        let pause = Duration::from_secs(1);
        let clock = rig.test.manager.pause_after_refusal_moved(pause);
        let model = id(ULTRA);
        let dictated = rig.dictate_measured(&model, Speaking::PastTheStartsAskAndItsTakeBack);
        assert_eq!(
            dictated
                .text
                .as_ref()
                .map_err(|error| error.to_string())
                .map(String::as_str),
            Ok(RecordingRuns::TEXT),
            "{status}: this computer writes the text"
        );
        nothing_waited_for_the_busy_server(&rig, status, &dictated, &model);
        // The server is there again only now, so that no ask of the link's
        // finds it before the recording ended, however slow the machine.
        rig.stub()
            .answer("/v1/models", vec![Answer::json(200, MODELS)]);
        // The link asks again by itself after the dictation and finds the
        // server answering: the next dictation is the server's.
        assert!(
            wait_until(|| rig.client.last_down().is_none()),
            "{status}: reached again"
        );
        // The pause after a busy server ends. (Whether the model stayed here
        // during it depends on whether the start's load came before or after
        // the start's ask found the server busy; the tests below hold it
        // where that is settled.)
        clock.pass(pause);
        // Once the pause after a busy server is over, the model goes back.
        assert!(
            wait_until(|| rig.test.manager.holder() == danywhere_core::server_sign::Holder::Loading),
            "{status}: the model goes back to the server"
        );
        assert_eq!(
            rig.dictate(&model, Speaking::PastTheStartsAsk)
                .map_err(|error| error.to_string())
                .as_deref(),
            Ok("from the server"),
            "{status}: the next dictation"
        );
    }
}

/// Only the pieces were busy: this computer wrote the text, and the model
/// goes back to the server after the pause, and it writes the next
/// dictation.
#[test]
fn state_4_after_pieces_found_the_server_busy_the_next_dictation_goes_to_it() {
    for status in [429, 503] {
        let state = State::new(
            "busy with pieces alone",
            vec![Answer::json(200, MODELS)],
            ServerNeeded::Busy,
        )
        .pieces(vec![
            Answer::json(status, BUSY),
            Answer::json(status, BUSY),
            Answer::json(200, r#"{"text":"from the server"}"#),
        ]);
        let rig = rig(&state, false);
        // The pause after a refused piece, on a clock the test moves.
        let pause = Duration::from_secs(1);
        let clock = rig.test.manager.pause_after_refusal_moved(pause);
        let model = id(ULTRA);
        assert_eq!(
            rig.dictate(&model, Speaking::PastTheStartsAsk)
                .map_err(|error| error.to_string())
                .as_deref(),
            Ok(RecordingRuns::TEXT),
            "{status}: this computer writes the first text"
        );
        assert_eq!(
            rig.test.manager.kept_back(),
            Some(ServerDown::Busy),
            "{status}: held back during the pause"
        );
        clock.pass(pause);
        // Once the link's ask after the busy piece found the server
        // answering, the model goes back to it at its next use.
        assert!(
            wait_until(|| rig.test.manager.holder() == danywhere_core::server_sign::Holder::Loading),
            "{status}: the model goes back to the server"
        );
        assert_eq!(
            rig.dictate(&model, Speaking::PastTheStartsAsk)
                .map_err(|error| error.to_string())
                .as_deref(),
            Ok("from the server"),
            "{status}: the next dictation"
        );
    }
}

/// Whether `done` holds within `limit`.
fn within(limit: Duration, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    while !done() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// The start's ask finds the server busy while the dictation's piece is on
/// its way, and the piece is refused as busy too: the model this computer
/// took back goes back to the server once it is reached again and the
/// pause after a refusal is over, as after a piece refused while the list
/// answered.
#[test]
fn state_4_a_server_found_busy_while_the_piece_was_on_its_way_gets_the_model_back() {
    let state = State::new(
        "busy while the piece is on its way",
        Vec::new(),
        ServerNeeded::Busy,
    );
    let rig = rig(&state, false);
    // In this order, however slow the machine: the piece reaches the server,
    // the start's ask is answered as busy, the piece is refused as busy.
    let at_the_server = Arc::new(AtomicBool::new(false));
    let piece_there = Arc::clone(&at_the_server);
    let asks = AtomicUsize::new(0);
    rig.stub().handle(
        "/v1/models",
        Arc::new(move |_| {
            if asks.fetch_add(1, Ordering::SeqCst) > 0 {
                return Answer::json(200, MODELS);
            }
            within(MODELS_LIMIT, || piece_there.load(Ordering::SeqCst));
            Answer::json(503, BUSY)
        }),
    );
    let client = rig.client.clone();
    rig.stub().handle(
        "/v1/audio/transcriptions",
        Arc::new(move |_| {
            at_the_server.store(true, Ordering::SeqCst);
            within(SOON / 2, || client.last_down().is_some());
            Answer::json(429, BUSY)
        }),
    );
    let pause = Duration::from_millis(1500);
    let clock = rig.test.manager.pause_after_refusal_moved(pause);
    let model = id(ULTRA);

    let text = rig.dictate(&model, Speaking::For(Duration::from_millis(100)));

    assert_eq!(
        text.map_err(|error| error.to_string()).as_deref(),
        Ok(RecordingRuns::TEXT),
        "this computer writes the text"
    );
    assert_eq!(
        rig.test.manager.kept_back(),
        Some(ServerDown::Busy),
        "held back during the pause"
    );
    clock.pass(pause);
    assert!(
        within(SOON, || rig.test.manager.holder()
            == danywhere_core::server_sign::Holder::Loading),
        "the model goes back to the server, held by {:?}",
        rig.test.manager.holder()
    );
}

/// The list answers while every piece is refused as busy (a server under
/// load): the model taken back stays here for the pause after a refusal,
/// so the next dictation neither waits for the busy server nor sends its
/// audio again, and the line says so meanwhile; after the pause it goes
/// back to the server.
#[test]
fn state_4_under_load_the_model_stays_here_for_a_while() {
    for status in [429, 503] {
        let state = State::new(
            "busy under load",
            vec![Answer::json(200, MODELS)],
            ServerNeeded::Busy,
        )
        .pieces(vec![Answer::json(status, BUSY)]);
        let rig = rig(&state, false);
        let pause = Duration::from_secs(4);
        let clock = rig.test.manager.pause_after_refusal_moved(pause);
        let model = id(ULTRA);

        let first = rig.dictate(&model, Speaking::PastTheStartsAsk);
        assert_eq!(
            first.map_err(|error| error.to_string()).as_deref(),
            Ok(RecordingRuns::TEXT),
            "{status}: this computer writes the first text"
        );
        let refused = rig.stub().seen_at("/v1/audio/transcriptions").len();
        // The link's ask after the refused piece has answered.
        let asked = rig.stub().seen_at("/v1/models").len();
        assert!(
            within(SOON, || rig.stub().seen_at("/v1/models").len() > asked
                || rig.client.refused_piece().is_some()),
            "{status}: the link asked after the piece"
        );
        std::thread::sleep(Duration::from_millis(200));
        let busy_here = Some(DictationPlace::LocalServerDown {
            model: "Parakeet Ultra".to_string(),
            reason: ServerNeeded::Busy,
        });
        assert_eq!(
            dictation_place::of_kept(
                &rig.app_settings(),
                Some(&rig.client),
                &SelectedModel {
                    id: &model,
                    name: "Parakeet Ultra",
                    files_here: true,
                    files_idle: false,
                },
                state.credential,
                rig.test.manager.kept_back(),
            ),
            busy_here,
            "{status}: the line says this computer, and why"
        );

        let second = rig.dictate(&model, Speaking::PastTheStartsAsk);

        assert_eq!(
            second.map_err(|error| error.to_string()).as_deref(),
            Ok(RecordingRuns::TEXT),
            "{status}: this computer writes the next text"
        );
        assert_eq!(
            rig.stub().seen_at("/v1/audio/transcriptions").len(),
            refused,
            "{status}: the next dictation sent nothing to the busy server"
        );
        assert_ne!(
            rig.test.manager.holder(),
            danywhere_core::server_sign::Holder::Loading,
            "{status}: not back before the pause is over"
        );
        clock.pass(pause);
        assert!(
            within(SOON, || rig.test.manager.holder()
                == danywhere_core::server_sign::Holder::Loading),
            "{status}: after the pause the model goes back to the server"
        );
    }
}

/// A piece refused as busy names why for its own dictation only: the next
/// one, whose piece the server takes and fails, doesn't read "busy".
#[test]
fn state_4_a_busy_piece_says_nothing_of_the_next_dictation() {
    let state = State::new(
        "busy, then a failed run",
        vec![Answer::json(200, MODELS)],
        ServerNeeded::Busy,
    )
    .pieces(vec![
        Answer::json(429, BUSY),
        Answer::json(429, BUSY),
        Answer::json(500, r#"{"error":{"code":"server_error"}}"#),
    ]);
    let rig = rig(&state, true);
    let model = id(ULTRA);

    assert!(rig.dictate(&model, Speaking::PastTheStartsAsk).is_err());
    assert_eq!(
        server_dictation::why_not_written(Some(&rig.client), state.credential, &model),
        ServerNeeded::Busy,
        "the first dictation"
    );
    assert!(rig.dictate(&model, Speaking::PastTheStartsAsk).is_err());

    assert_eq!(
        server_dictation::why_not_written(Some(&rig.client), state.credential, &model),
        ServerNeeded::Unknown,
        "the second dictation, whose piece the server failed"
    );
}
