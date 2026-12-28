//! DanyWhere: the start of a dictation as a whole (`dictation_start`), with
//! the real `AudioRecordingManager` over a fake microphone and fakes for
//! the rest of the app. Moved here from `dictation_start`'s tests in step
//! 1g of the backend rework, unchanged but for their paths.

use std::sync::{Arc, Mutex};

use handy_recorder::testing::{FakeError, FakeMic};

use danywhere_audio::recorder::fake_microphone::FakeLevel;
use danywhere_audio::recorder::{fake_microphone, AudioRecordingManager};
use danywhere_core::app_profiles::OverlayProfile;
use danywhere_core::app_profiles::StartChoice;
use danywhere_core::delivery::InputSourceHold;
use danywhere_core::dictation_start::*;
use danywhere_core::insertion::testing::{inserted, FakeInputMethod, ImCall};
use danywhere_core::insertion::InputMethod;
use danywhere_core::notices::NoticeCode;
use danywhere_core::preview_hint::{HintTeller, PreviewHint};
use danywhere_core::profiles::ProfileValues;
use danywhere_core::server_dictation::ServerNeeded;
use danywhere_core::settings::{AppSettings, OverlayStyle};

const MODEL: &str = "parakeet-tdt-0.6b-v3";
/// The factory start shortcut and hold shortcuts (`start_keys`).
const START: &str = "start_key:start";
const HOLD_NO_SPACE: &str = "hold_key:hold_no_space";

/// What the start did to the app, in order.
#[derive(Debug, Clone, PartialEq)]
enum Did {
    ProfileBegun,
    ProfileEnded,
    LoadAsked,
    StreamStarted,
    StreamCancelled,
    SessionBegun,
    TitleQueryPrimed,
    WarmUp {
        post_process: bool,
    },
    PillProfile,
    ContextBubble(bool),
    /// Why the recording shows no words, or that nothing is said of it any
    /// more.
    PreviewHint(Option<PreviewHint>),
    Overlay(StartOverlay),
    Ready,
    StartSound,
    /// The system's sound muted; whether the microphone was open then.
    Mute {
        mic_open: bool,
    },
    Unmute,
    /// The mute lifted for the start sound, and put back after it.
    LiftMute,
    PutMuteBack,
    Notice(StartNotice),
    InputMethod(ImCall),
}

type Log = Arc<Mutex<Vec<Did>>>;

fn note(log: &Log, did: Did) {
    log.lock().unwrap().push(did);
}

/// The profile, the model and the session of a test.
struct FakeApp {
    log: Log,
    /// The stored settings.
    settings: AppSettings,
    /// The values of the dictation's own profile, if the application in
    /// front has one.
    own: Option<ProfileValues>,
    /// The model of the settings each step got, by step: what the start
    /// passed on.
    got: Arc<Mutex<Vec<(&'static str, String)>>>,
    loaded: Option<String>,
    files: Result<(), String>,
    /// DanyWhere: whether the server in use takes the model when its files
    /// are missing (`server_dictation`); `None`: no server knows it.
    server: Option<Result<(), ServerNeeded>>,
    streams: bool,
    /// The preview's model shows the dictation's words beside its model
    /// (`live_preview`).
    previews: bool,
    /// Its model is missing, and nothing else (`preview_hint`).
    hint: Option<PreviewHint>,
    /// The user has added DanyWhere's input source.
    input_method_added: bool,
    /// The holds on its source the start kept for the recording.
    kept: Mutex<Vec<InputSourceHold>>,
    /// A cancel stops the recording through this manager while the
    /// microphone opens, as one on another thread can.
    cancel_while_opening: Option<Arc<AudioRecordingManager>>,
}

impl FakeApp {
    fn got(&self, step: &'static str, model: &str) {
        self.got.lock().unwrap().push((step, model.to_string()));
    }
}

impl StartProfile for FakeApp {
    fn begin(&self) -> ProfileStart {
        note(&self.log, Did::ProfileBegun);
        ProfileStart::new(
            &self.settings,
            StartChoice {
                own: self.own.clone().map(|values| {
                    danywhere_core::app_profiles::DictationProfile {
                        id: "mail".to_string(),
                        values,
                    }
                }),
                shown: None,
            },
        )
    }
    fn end(&self) {
        note(&self.log, Did::ProfileEnded);
    }
}

impl StartModel for FakeApp {
    fn initiate_load(&self, model: &str) -> bool {
        note(&self.log, Did::LoadAsked);
        self.got("load", model);
        false
    }
    fn loaded(&self) -> Option<String> {
        self.loaded.clone()
    }
    fn files(&self, _model: &str) -> Result<(), String> {
        self.files.clone()
    }
    fn through_server(&self, model: &str) -> Option<Result<(), ServerNeeded>> {
        self.got("server", model);
        self.server
    }
    fn streams(&self, _model: &str) -> bool {
        self.streams
    }
    fn previews_beside_model(&self, _settings: &AppSettings) -> bool {
        self.previews
    }
    fn preview_hint(&self, settings: &AppSettings) -> Option<PreviewHint> {
        if self.hint.is_some() {
            self.got("hint", &settings.selected_model);
        }
        self.hint.clone()
    }
    fn start_stream(&self, settings: &AppSettings) {
        note(&self.log, Did::StreamStarted);
        self.got("stream", &settings.selected_model);
    }
    fn cancel_stream(&self) {
        note(&self.log, Did::StreamCancelled);
    }
}

impl StartSession for FakeApp {
    fn begin(&self) {
        note(&self.log, Did::SessionBegun);
    }
    fn prime_title_query(&self, settings: &AppSettings) {
        note(&self.log, Did::TitleQueryPrimed);
        self.got("title", &settings.selected_model);
        // Right after the microphone opened: where the recorder may stop.
        if let Some(rm) = &self.cancel_while_opening {
            rm.cancel_recording();
        }
    }
    fn warm_up(&self, settings: &AppSettings, post_process: bool) {
        note(&self.log, Did::WarmUp { post_process });
        self.got("warm_up", &settings.selected_model);
    }
    fn input_method(&self) -> Arc<dyn InputMethod> {
        let log = Arc::clone(&self.log);
        Arc::new(FakeInputMethod::new(
            self.input_method_added,
            inserted(),
            move |call| note(&log, Did::InputMethod(call)),
        ))
    }
    fn keep_input_source(&self, hold: InputSourceHold) {
        self.kept.lock().unwrap().push(hold);
    }
}

/// The overlay's sign of a server as a test sees it: notes the model of the
/// settings each sign is asked with, as `("sign", model)`.
struct AskedSign(Arc<Mutex<Vec<(&'static str, String)>>>);

impl danywhere_core::server_sign::SignPort for AskedSign {
    fn sign_for(
        &self,
        settings: &AppSettings,
        _dictation: bool,
    ) -> Option<danywhere_core::server_sign::ServerSign> {
        self.0
            .lock()
            .unwrap()
            .push(("sign", settings.selected_model.clone()));
        None
    }
    fn text_for(
        &self,
        settings: &AppSettings,
        _post_process: bool,
        _audio: Option<&danywhere_core::server_sign::ServerSign>,
        _without_word_lists: bool,
    ) -> danywhere_core::words_go::TextGoes {
        self.0
            .lock()
            .unwrap()
            .push(("text", settings.selected_model.clone()));
        // Whether the names are checked, where there are any.
        if !settings.custom_words.is_empty() {
            let checks = settings.word_list_llm_check.to_string();
            self.0.lock().unwrap().push(("names", checks));
        }
        danywhere_core::words_go::TextGoes::default()
    }
    fn tell(&self, _signs: &danywhere_core::server_sign::Signs) -> bool {
        true
    }
    fn show_profile(&self, _profile: Option<&danywhere_core::app_profiles::OverlayProfile>) {}
}

/// The reporter of a test: notes what the user would see and hear, and
/// the model of the settings the pills and the start sound got.
struct FakeReport(
    Log,
    Arc<Mutex<Vec<(&'static str, String)>>>,
    FakeMic,
    HintTeller,
);

impl StartReport for FakeReport {
    fn profile(
        &self,
        settings: &AppSettings,
        _shown: Option<OverlayProfile>,
        run: danywhere_core::server_sign::SignRun<'_>,
    ) {
        note(&self.0, Did::PillProfile);
        self.1
            .lock()
            .unwrap()
            .push(("pills", settings.selected_model.clone()));
        // As the app's report does (`overlay::set_dictation_profile`): the
        // overlay's sign of a server is asked about `run` through the
        // dictation state, with the model of the settings the run has.
        danywhere_core::dictation_state::DictationState::default().dictation_profile(
            settings,
            None,
            Some(run),
            &AskedSign(Arc::clone(&self.1)),
        );
    }
    fn context_bubble(&self, sends: bool) {
        note(&self.0, Did::ContextBubble(sends));
    }
    // The paperclip's start is `collected_pill`'s, tested there.
    fn collected_context(&self, _goes: danywhere_core::collected_pill::Goes) {}
    fn preview_hint(&self, settings: &AppSettings, hint: Option<PreviewHint>) {
        if hint.is_some() {
            let told = ("hint_told", settings.selected_model.clone());
            self.1.lock().unwrap().push(told);
        }
        // As the app hands it on (`app_ports::preview_hint`).
        self.3
            .begin(hint, |hint| note(&self.0, Did::PreviewHint(hint)));
    }
    fn overlay(&self, overlay: StartOverlay) {
        note(&self.0, Did::Overlay(overlay));
    }
    fn ready(&self) {
        note(&self.0, Did::Ready);
    }
    fn start_sound(&self, settings: &AppSettings) -> bool {
        note(&self.0, Did::StartSound);
        self.1
            .lock()
            .unwrap()
            .push(("start_sound", settings.selected_model.clone()));
        settings.audio_feedback
    }
    fn mute(&self) {
        note(
            &self.0,
            Did::Mute {
                mic_open: self.2.is_streaming(),
            },
        );
    }
    fn unmute(&self) {
        note(&self.0, Did::Unmute);
    }
    fn lift_mute(&self) {
        note(&self.0, Did::LiftMute);
    }
    fn put_mute_back(&self) {
        note(&self.0, Did::PutMuteBack);
    }
    fn notice(&self, notice: StartNotice) {
        note(&self.0, Did::Notice(notice));
    }
}

/// A dictation's start over `mic`: the model is loaded, VAD off (so the
/// recording keeps every sample) and the overlay is the pill.
struct Bench {
    log: Log,
    mic: FakeMic,
    rm: Arc<AudioRecordingManager>,
    app: FakeApp,
    report: Arc<FakeReport>,
}

/// The stored settings of a bench.
fn bench_settings() -> AppSettings {
    // The two built-in ends these tests are written against.
    let mut settings = danywhere_core::end_keys::with_builtin_ends(fake_microphone::settings());
    settings.selected_model = MODEL.to_string();
    settings.vad_enabled = false;
    settings.overlay_style = OverlayStyle::Minimal;
    settings.long_form_chunking = false;
    settings
}

impl Bench {
    fn new(mic: FakeMic) -> Self {
        let settings = bench_settings();
        let rm = fake_microphone::manager(&mic, settings.clone());
        Self::with(mic, rm, settings)
    }

    /// A bench recording through `rm`, whose microphone delivers from
    /// `mic`, with the stored `settings`.
    fn with(mic: FakeMic, rm: AudioRecordingManager, settings: AppSettings) -> Self {
        let log = Log::default();
        let got = Arc::new(Mutex::new(Vec::new()));
        Self {
            rm: Arc::new(rm),
            mic: mic.clone(),
            app: FakeApp {
                log: Arc::clone(&log),
                settings,
                own: None,
                got: Arc::clone(&got),
                loaded: Some(MODEL.to_string()),
                files: Ok(()),
                server: None,
                streams: false,
                previews: false,
                hint: None,
                input_method_added: false,
                kept: Mutex::default(),
                cancel_while_opening: None,
            },
            report: Arc::new(FakeReport(
                Arc::clone(&log),
                got,
                mic.clone(),
                HintTeller::default(),
            )),
            log,
        }
    }

    /// The model of the settings each step got, in order.
    fn got(&self) -> Vec<(&'static str, String)> {
        self.app.got.lock().unwrap().clone()
    }

    fn start(&self, binding: &str) -> StartOutcome {
        start_dictation(
            binding,
            &StartPorts {
                profile: &self.app,
                model: &self.app,
                microphone: Arc::clone(&self.rm) as Arc<dyn Microphone>,
                report: Arc::clone(&self.report) as Arc<dyn StartReport>,
                session: &self.app,
            },
        )
    }

    fn log(&self) -> Vec<Did> {
        self.log.lock().unwrap().clone()
    }

    fn ports(&self) -> StartPorts<'_> {
        StartPorts {
            profile: &self.app,
            model: &self.app,
            microphone: Arc::clone(&self.rm) as Arc<dyn Microphone>,
            report: Arc::clone(&self.report) as Arc<dyn StartReport>,
            session: &self.app,
        }
    }
}

/// Waits for the thread that waits for the microphone.
fn cues_given(outcome: StartOutcome) {
    match outcome {
        StartOutcome::Recording(cues) => cues.join().expect("the cues' thread"),
        other => panic!("expected a recording, got {other:?}"),
    }
}

#[test]
fn a_dictation_records_gives_its_cues_in_order_and_stops_with_the_microphones_samples() {
    let bench = Bench::new(fake_microphone::mic());
    let outcome = bench.start(START);
    assert!(bench.mic.is_streaming(), "the microphone is open");
    assert!(bench.rm.is_recording());
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&bench.mic, &speech);
    cues_given(outcome);

    assert_eq!(
        bench.log(),
        vec![
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::SessionBegun,
            Did::PillProfile,
            Did::ContextBubble(false),
            Did::Overlay(StartOverlay::Recording),
            Did::TitleQueryPrimed,
            Did::WarmUp {
                post_process: false
            },
            // When the microphone delivers, in this order.
            Did::Ready,
            Did::StartSound,
        ]
    );
    assert_eq!(
        fake_microphone::stop(&bench.rm, &bench.mic, START),
        Some(speech)
    );
}

/// Where a person changed the workflow, the signs say whether the end the
/// recording is expected to take checks the names, once the microphone runs:
/// nothing is worked out before it. In the lists' workflow the switch says
/// it from the first moment, and the signs are asked once.
#[test]
fn the_signs_ask_for_the_check_of_the_end_only_once_the_microphone_runs() {
    use danywhere_core::workflow::stored::check_names::testing::checking_at;
    for switch in [false, true] {
        let mut lists = danywhere_core::end_keys::with_two_ends(bench_settings());
        lists.word_list_llm_check = switch;
        lists.custom_words = vec!["DanyWhere".to_string()];
        let mut changed = lists.clone();
        let ends = if switch { vec![] } else { vec!["plain"] };
        checking_at(&mut changed, "default", &ends);
        for (settings, asked) in [(lists, vec![switch]), (changed, vec![switch, !switch])] {
            let mic = fake_microphone::mic();
            let rm = fake_microphone::manager(&mic, settings.clone());
            let bench = Bench::with(mic, rm, settings);
            let outcome = bench.start(START);
            fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
            cues_given(outcome);
            let names: Vec<String> = bench
                .got()
                .into_iter()
                .filter(|(step, _)| *step == "names")
                .map(|(_, checks)| checks)
                .collect();
            let asked: Vec<String> = asked.iter().map(bool::to_string).collect();
            assert_eq!(names, asked, "{switch}");
            let pills = |log: &[Did]| log.iter().filter(|did| **did == Did::PillProfile).count();
            let log = bench.log();
            let shown = log
                .iter()
                .position(|did| *did == Did::Overlay(StartOverlay::Recording))
                .unwrap();
            assert_eq!(pills(&log[..shown]), 1);
            assert_eq!(pills(&log[shown..]), asked.len() - 1);
            fake_microphone::stop(&bench.rm, &bench.mic, START);
        }
    }
}

#[test]
fn a_microphone_that_does_not_start_takes_the_start_back_with_its_notice() {
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let bench = Bench::new(mic);
    let outcome = bench.start(START);
    assert!(matches!(outcome, StartOutcome::RecordingFailed));
    assert!(!bench.rm.is_recording());

    let log = bench.log();
    let (start, taken_back) = log.split_at(6);
    assert_eq!(start.last(), Some(&Did::Overlay(StartOverlay::Recording)));
    assert!(
        matches!(
            taken_back,
            [
                Did::StreamCancelled,
                Did::ProfileEnded,
                Did::Notice(StartNotice::RecordingFailed {
                    code: NoticeCode::MicPermissionDenied,
                    ..
                }),
            ]
        ),
        "taken back: {taken_back:?}"
    );
}

#[test]
fn a_stop_before_the_microphone_delivers_gives_no_cues() {
    let bench = Bench::new(fake_microphone::mic());
    let outcome = bench.start(START);
    assert_eq!(
        fake_microphone::stop(&bench.rm, &bench.mic, START),
        Some(Vec::new())
    );
    cues_given(outcome);
    let log = bench.log();
    assert!(
        !log.iter()
            .any(|did| matches!(did, Did::Ready | Did::StartSound | Did::Mute { .. })),
        "no cues: {log:?}"
    );
}

#[test]
fn without_a_model_the_microphone_stays_closed() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.selected_model = String::new();
    bench.app.loaded = None;
    let outcome = bench.start(START);
    assert!(matches!(outcome, StartOutcome::NoModel));
    assert!(!bench.mic.is_streaming());
    assert!(!bench.rm.is_recording());
    // An empty selection has nothing to load.
    assert_eq!(
        bench.log(),
        vec![
            Did::ProfileBegun,
            Did::ProfileEnded,
            Did::Notice(StartNotice::NoModelSelected),
        ]
    );
}

#[test]
fn a_streaming_model_starts_its_worker_and_the_live_overlay_before_the_microphone() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.streams = true;
    bench.app.settings.overlay_style = OverlayStyle::Live;
    bench.app.settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
    let outcome = bench.start(HOLD_NO_SPACE);
    assert!(matches!(outcome, StartOutcome::Recording(_)));
    assert_eq!(
        bench.log()[..8],
        [
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::SessionBegun,
            Did::StreamStarted,
            Did::PillProfile,
            Did::ContextBubble(false),
            Did::Overlay(StartOverlay::Streaming),
            Did::TitleQueryPrimed,
        ]
    );
    // A profile that always post-processes: its model warms up.
    assert!(bench.log().contains(&Did::WarmUp { post_process: true }));
    fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE);
}

// DanyWhere: a dictation into an application with a profile of its own
// (step 1b of the backend rework): every step of its start gets that
// profile's settings, and its recording opens that profile's microphone.

#[test]
fn a_start_with_its_own_profile_runs_every_step_with_that_profile() {
    const OWN_MODEL: &str = "whisper-small";
    let microphones =
        fake_microphone::Microphones::with_default("built-in", "MacBook Pro Microphone");
    let usb = microphones.plug("usb-7", "USB Mic", 1);
    let settings = bench_settings();
    let rm = microphones.manager(settings.clone());
    let mut bench = Bench::with(usb.clone(), rm, settings.clone());
    bench.app.streams = true;
    bench.app.loaded = Some(OWN_MODEL.to_string());
    let mut own = settings.clone();
    own.selected_model = OWN_MODEL.to_string();
    own.selected_microphone = Some("USB Mic".to_string());
    bench.app.own = Some(ProfileValues::from_settings(&own));

    let outcome = bench.start(START);
    assert_eq!(microphones.opened(), vec![Some("usb-7".to_string())]);
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&usb, &speech);
    cues_given(outcome);
    let own = |step: &'static str| (step, OWN_MODEL.to_string());
    assert_eq!(
        bench.got(),
        vec![
            own("load"),
            own("stream"),
            own("pills"),
            own("sign"),
            own("text"),
            own("title"),
            own("warm_up"),
            own("start_sound"),
        ]
    );
    assert_eq!(
        fake_microphone::stop(&bench.rm, &usb, START),
        Some(speech),
        "the profile's microphone recorded"
    );
}

#[test]
fn a_start_in_the_profile_in_use_runs_with_the_stored_settings() {
    let bench = Bench::new(fake_microphone::mic());
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
    cues_given(outcome);
    assert!(
        bench.got().iter().all(|(_, model)| model == MODEL),
        "{:?}",
        bench.got()
    );
    fake_microphone::stop(&bench.rm, &bench.mic, START);
}

// DanyWhere: a dictation and a spoken instruction no longer look at what is
// selected (user, 2026-12-16): "Add to Context" and "Add to Text" are the ways a
// selection goes along. "Send Context" changes nothing on the start's way but
// the speech bubble, whatever the other settings say: the start asks the app
// for nothing it didn't ask for without it.

/// The start's `log` without the speech bubble, the one thing "Send
/// Context" changes there.
fn without_bubble(log: Vec<Did>) -> Vec<Did> {
    log.into_iter()
        .filter(|did| !matches!(did, Did::ContextBubble(_)))
        .collect()
}

/// A bench whose every end, hold and instruction shortcut sends context if
/// `sends`, post-processing as `mode` says, without Accessibility if
/// `skipped`: with `sends`, the settings under which a start read the
/// selection before.
fn sending_context(
    mode: danywhere_core::settings::PostProcessMode,
    skipped: bool,
    sends: bool,
) -> Bench {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.post_process_mode = mode;
    if skipped {
        danywhere_core::accessibility_choice::apply_no_accessibility_mode(&mut bench.app.settings);
    }
    for end in bench
        .app
        .settings
        .end_keys
        .iter_mut()
        .chain(bench.app.settings.hold_keys.iter_mut())
        .chain(bench.app.settings.instruction_keys.iter_mut())
    {
        end.send_context = sends;
    }
    bench
}

/// The start's log of a tapped and of a held start with `sends`.
fn tapped_and_held(
    mode: danywhere_core::settings::PostProcessMode,
    skipped: bool,
    sends: bool,
) -> [Vec<Did>; 2] {
    // Tapped: the start shortcut.
    let tapped = sending_context(mode, skipped, sends);
    let outcome = tapped.start(START);
    fake_microphone::play(&tapped.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    fake_microphone::stop(&tapped.rm, &tapped.mic, START);
    // Held: the hold shortcut's secret start, revealed.
    let held = sending_context(mode, skipped, sends);
    let secret = start_secretly(HOLD_NO_SPACE, &held.ports(), true);
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &held.ports());
    fake_microphone::play(&held.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    fake_microphone::stop(&held.rm, &held.mic, HOLD_NO_SPACE);
    [tapped.log(), held.log()]
}

#[test]
fn send_context_changes_no_start_but_its_bubble_tapped_or_held_with_or_without_post_processing_or_accessibility(
) {
    use danywhere_core::settings::PostProcessMode;
    for mode in [
        PostProcessMode::Always,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Never,
    ] {
        for skipped in [false, true] {
            for trusted in [true, false] {
                danywhere_core::accessibility_choice::testing::with_system_trusted(trusted, || {
                    let sending = tapped_and_held(mode, skipped, true);
                    let plain = tapped_and_held(mode, skipped, false);
                    for ((how, with), without) in ["tapped", "held"].iter().zip(sending).zip(plain)
                    {
                        let case = format!("{how}, {mode:?}, skipped {skipped}, trusted {trusted}");
                        assert!(
                            with.contains(&Did::Overlay(StartOverlay::Recording)),
                            "{case}: it recorded: {with:?}"
                        );
                        assert_eq!(without_bubble(with), without_bubble(without), "{case}");
                    }
                });
            }
        }
    }
}

#[test]
fn a_start_a_cancel_stopped_does_the_same_with_send_context() {
    let logs = [true, false].map(|sends| {
        let mut bench = sending_context(
            danywhere_core::settings::PostProcessMode::Always,
            false,
            sends,
        );
        bench.app.cancel_while_opening = Some(Arc::clone(&bench.rm));
        let _ = bench.start(START);
        assert!(!bench.rm.is_recording(), "the cancel stopped it");
        without_bubble(bench.log())
    });
    assert_eq!(logs[0], logs[1]);
}

// DanyWhere's input method (user's decision, 2026-11-23): a recording
// whose text is to go through it selects its source.

/// The input method's calls in the start's log.
fn input_method_calls(log: &[Did]) -> Vec<ImCall> {
    log.iter()
        .filter_map(|did| match did {
            Did::InputMethod(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_recording_whose_text_goes_through_the_input_method_selects_its_source() {
    // With Accessibility or without: the input method inserts either way.
    for skipped in [false, true] {
        let mut bench = Bench::new(fake_microphone::mic());
        bench.app.input_method_added = true;
        bench.app.settings.paste_method = danywhere_core::settings::PasteMethod::CtrlV;
        bench.app.settings.accessibility_skipped = skipped;
        let outcome = bench.start(START);
        fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
        cues_given(outcome);
        assert_eq!(
            bench.log(),
            vec![
                Did::ProfileBegun,
                Did::LoadAsked,
                Did::SessionBegun,
                Did::PillProfile,
                Did::ContextBubble(false),
                Did::Overlay(StartOverlay::Recording),
                Did::TitleQueryPrimed,
                Did::WarmUp {
                    post_process: false
                },
                // Once the recording runs.
                Did::InputMethod(ImCall::Begin),
                Did::Ready,
                Did::StartSound,
            ],
            "skipped {skipped}"
        );
        // The recording keeps its hold; whoever ends the recording ends
        // it, once.
        let kept = std::mem::take(&mut *bench.app.kept.lock().unwrap());
        assert_eq!(kept.len(), 1, "skipped {skipped}");
        drop(kept);
        assert_eq!(
            input_method_calls(&bench.log()),
            vec![ImCall::Begin, ImCall::End],
            "skipped {skipped}"
        );
        fake_microphone::stop(&bench.rm, &bench.mic, START);
    }
}

#[test]
fn without_accessibility_the_mode_s_own_settings_select_an_added_source() {
    // As "Continue without Accessibility" leaves them: paste method
    // "None", set by the mode (found in the first real run, 2026-11-24).
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.input_method_added = true;
    danywhere_core::accessibility_choice::apply_no_accessibility_mode(&mut bench.app.settings);
    assert_eq!(
        bench.app.settings.paste_method,
        danywhere_core::settings::PasteMethod::None
    );
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
    cues_given(outcome);
    assert_eq!(input_method_calls(&bench.log()), vec![ImCall::Begin]);
    let kept = std::mem::take(&mut *bench.app.kept.lock().unwrap());
    assert_eq!(kept.len(), 1);
    drop(kept);
    assert_eq!(
        input_method_calls(&bench.log()),
        vec![ImCall::Begin, ImCall::End]
    );
    fake_microphone::stop(&bench.rm, &bench.mic, START);
}

#[test]
fn a_recording_whose_text_does_not_go_through_the_input_method_leaves_the_source_alone() {
    use danywhere_core::settings::PasteMethod;
    for (added, method) in [
        (false, PasteMethod::CtrlV),
        (true, PasteMethod::None),
        (true, PasteMethod::ExternalScript),
    ] {
        let mut bench = Bench::new(fake_microphone::mic());
        bench.app.input_method_added = added;
        bench.app.settings.paste_method = method;
        let outcome = bench.start(START);
        assert!(matches!(outcome, StartOutcome::Recording(_)));
        fake_microphone::stop(&bench.rm, &bench.mic, START);
        cues_given(outcome);
        assert_eq!(
            input_method_calls(&bench.log()),
            Vec::new(),
            "added {added}, {method:?}"
        );
        assert!(
            bench.app.kept.lock().unwrap().is_empty(),
            "added {added}, {method:?}: no hold to end"
        );
    }
}

/// Review finding 14: a recorder stopped while the microphone opens
/// leaves a start that records nothing. The start registers no keys of its
/// own any more: Escape, the end shortcuts and the instruction key follow
/// the coordinator's phase, which stays idle when the start reports that
/// nothing records (`coordinator_effects::start`).
#[test]
fn a_start_whose_recording_was_stopped_meanwhile_records_nothing() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.cancel_while_opening = Some(Arc::clone(&bench.rm));
    let _ = bench.start(START);
    assert!(!bench.rm.is_recording(), "the stop stopped it");
}

#[test]
fn a_start_that_does_not_record_leaves_the_source_alone() {
    // No model.
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.input_method_added = true;
    bench.app.settings.paste_method = danywhere_core::settings::PasteMethod::CtrlV;
    bench.app.settings.selected_model = String::new();
    bench.app.loaded = None;
    assert!(matches!(bench.start(START), StartOutcome::NoModel));
    assert_eq!(input_method_calls(&bench.log()), Vec::new());
    // The microphone doesn't start.
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let mut bench = Bench::new(mic);
    bench.app.input_method_added = true;
    bench.app.settings.paste_method = danywhere_core::settings::PasteMethod::CtrlV;
    assert!(matches!(bench.start(START), StartOutcome::RecordingFailed));
    assert_eq!(input_method_calls(&bench.log()), Vec::new());
}

// DanyWhere: a hold shortcut's tap-through press starts its dictation
// secretly; the hold reveals it, a tap drops it (user, 2026-12-06).

#[test]
fn a_secret_start_chooses_the_profile_and_opens_the_microphone_only() {
    let bench = Bench::new(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert!(bench.mic.is_streaming(), "the microphone is open");
    assert!(bench.rm.is_recording());
    assert_eq!(bench.log(), vec![Did::ProfileBegun]);
    discard_secret_start(secret, &bench.ports());
}

#[test]
fn the_reveal_does_the_rest_in_order_and_keeps_what_was_said_before_it() {
    let bench = Bench::new(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    let before = fake_microphone::speech(12_000);
    fake_microphone::play(&bench.mic, &before);
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    let after = fake_microphone::speech(12_000);
    fake_microphone::play(&bench.mic, &after);
    cues_given(outcome);
    assert_eq!(
        bench.log(),
        vec![
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::SessionBegun,
            Did::PillProfile,
            Did::ContextBubble(false),
            Did::Overlay(StartOverlay::Recording),
            Did::TitleQueryPrimed,
            Did::WarmUp {
                post_process: false
            },
            Did::Ready,
            Did::StartSound,
        ]
    );
    let recorded = fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE)
        .expect("the recording's samples");
    assert_eq!(recorded, [before, after].concat());
}

#[test]
fn a_microphone_that_waits_for_the_reveal_opens_then() {
    // A Bluetooth microphone that isn't on anyway: opening it for every
    // tapped key would switch the headset to its call mode.
    let bench = Bench::new(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), false);
    assert!(!bench.mic.is_streaming());
    assert!(!bench.rm.is_recording());
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert!(bench.mic.is_streaming(), "opened at the reveal");
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&bench.mic, &speech);
    cues_given(outcome);
    assert_eq!(
        fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE),
        Some(speech)
    );
}

#[test]
fn a_tap_drops_the_secret_start_without_a_trace() {
    let bench = Bench::new(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    discard_secret_start(secret, &bench.ports());
    assert_eq!(bench.log(), vec![Did::ProfileBegun, Did::ProfileEnded]);
}

#[test]
fn a_reveal_without_a_model_refuses_with_its_notice() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.selected_model = String::new();
    bench.app.loaded = None;
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert_eq!(bench.log(), vec![Did::ProfileBegun], "nothing said yet");
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert!(matches!(outcome, StartOutcome::NoModel));
    assert_eq!(
        bench.log(),
        vec![
            Did::ProfileBegun,
            Did::ProfileEnded,
            Did::Notice(StartNotice::NoModelSelected),
        ]
    );
}

// DanyWhere: the preview's model shows the words of a dictation whose model
// doesn't stream (`live_preview`).

#[test]
fn a_preview_beside_the_model_starts_the_worker_and_the_live_overlay() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.overlay_style = OverlayStyle::Live;
    bench.app.previews = true;
    let outcome = bench.start(START);
    assert!(matches!(outcome, StartOutcome::Recording(_)));
    assert_eq!(
        bench.log()[..7],
        [
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::SessionBegun,
            // The worker feeds the preview: the model has nothing to decode
            // while the recording runs.
            Did::StreamStarted,
            Did::PillProfile,
            Did::ContextBubble(false),
            Did::Overlay(StartOverlay::Streaming),
        ]
    );
    fake_microphone::stop(&bench.rm, &bench.mic, START);
}

#[test]
fn a_revealed_dictation_gets_its_preview_beside_the_model_too() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.overlay_style = OverlayStyle::Live;
    bench.app.previews = true;
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert_eq!(bench.log(), vec![Did::ProfileBegun], "nothing shows yet");
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert!(matches!(outcome, StartOutcome::Recording(_)));
    let log = bench.log();
    assert!(log.contains(&Did::StreamStarted), "{log:?}");
    assert!(
        log.contains(&Did::Overlay(StartOverlay::Streaming)),
        "{log:?}"
    );
    fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE);
}

// DanyWhere: a model without files on this computer, which only the server
// in use holds (`server_dictation`; user, 2026-12-11).

/// A bench whose model has no files here and is not loaded; the server
/// answers `server`.
fn without_files(server: Option<Result<(), ServerNeeded>>) -> Bench {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.loaded = None;
    bench.app.files = Err("Model not downloaded".to_string());
    bench.app.server = server;
    bench
}

/// The notice a start raises for `reason`.
fn server_needed(reason: ServerNeeded) -> Did {
    Did::Notice(StartNotice::ServerNeededForDictation {
        model: MODEL.to_string(),
        reason,
    })
}

#[test]
fn a_model_without_files_records_through_the_server_that_takes_it_without_a_word() {
    let bench = without_files(Some(Ok(())));
    let outcome = bench.start(START);
    assert!(bench.mic.is_streaming(), "the microphone is open");
    let speech = fake_microphone::speech(24_000);
    fake_microphone::play(&bench.mic, &speech);
    cues_given(outcome);
    let log = bench.log();
    assert!(
        !log.iter().any(|did| matches!(did, Did::Notice(_))),
        "{log:?}"
    );
    assert!(bench.got().contains(&("server", MODEL.to_string())));
    assert_eq!(
        fake_microphone::stop(&bench.rm, &bench.mic, START),
        Some(speech)
    );
}

#[test]
fn a_model_without_files_records_for_later_and_says_at_once_why_the_server_cannot_take_it() {
    for reason in ServerNeeded::ALL {
        let bench = without_files(Some(Err(reason)));
        let outcome = bench.start(START);
        assert!(
            bench.mic.is_streaming(),
            "{reason:?}: the microphone is open"
        );
        assert!(bench.rm.is_recording(), "{reason:?}");
        let speech = fake_microphone::speech(24_000);
        fake_microphone::play(&bench.mic, &speech);
        cues_given(outcome);

        let log = bench.log();
        let at = |did: &Did| log.iter().position(|seen| seen == did);
        let said = at(&server_needed(reason));
        assert!(said.is_some(), "{reason:?}: {log:?}");
        // Over the overlay, which it takes the place of; before the
        // microphone opens, and nothing of the start shows after it.
        assert!(
            said > at(&Did::Overlay(StartOverlay::Recording)),
            "{reason:?}: {log:?}"
        );
        assert!(said < at(&Did::TitleQueryPrimed), "{reason:?}: {log:?}");
        assert_eq!(
            log.iter()
                .filter(|did| matches!(did, Did::Notice(_)))
                .count(),
            1,
            "{reason:?}: {log:?}"
        );
        assert!(
            !log.iter()
                .skip(said.unwrap() + 1)
                .any(|did| matches!(did, Did::Overlay(_) | Did::PillProfile)),
            "{reason:?}: {log:?}"
        );
        // The recording goes on to its end, for History to keep.
        assert_eq!(
            fake_microphone::stop(&bench.rm, &bench.mic, START),
            Some(speech),
            "{reason:?}"
        );
    }
}

#[test]
fn a_revealed_dictation_without_files_records_and_says_why_too() {
    let bench = without_files(Some(Err(ServerNeeded::NotSignedIn)));
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert_eq!(bench.log(), vec![Did::ProfileBegun], "nothing said yet");
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert!(matches!(outcome, StartOutcome::Recording(_)));
    let log = bench.log();
    let said = log
        .iter()
        .position(|did| *did == server_needed(ServerNeeded::NotSignedIn));
    let overlay = log
        .iter()
        .position(|did| *did == Did::Overlay(StartOverlay::Recording));
    assert!(said.is_some() && said > overlay, "{log:?}");
    fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE);
}

#[test]
fn a_model_no_server_knows_without_files_keeps_the_microphone_closed_as_before() {
    let bench = without_files(None);
    assert!(matches!(bench.start(START), StartOutcome::NoModel));
    assert!(!bench.mic.is_streaming());
    assert_eq!(
        bench.log(),
        vec![
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::ProfileEnded,
            Did::Notice(StartNotice::ModelLoadFailed {
                model: MODEL.to_string(),
                error: "Model not downloaded".to_string(),
            }),
        ]
    );
}

#[test]
fn a_model_with_its_files_never_asks_the_server() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.loaded = None;
    bench.app.server = Some(Err(ServerNeeded::Unreachable));
    let outcome = bench.start(START);
    assert!(matches!(outcome, StartOutcome::Recording(_)));
    assert!(!bench.got().iter().any(|(step, _)| *step == "server"));
    assert!(
        !bench.log().iter().any(|did| matches!(did, Did::Notice(_))),
        "{:?}",
        bench.log()
    );
    fake_microphone::stop(&bench.rm, &bench.mic, START);
}

// DanyWhere: the system's sound goes silent as soon as the dictation's key
// is known, before the microphone opens, so nothing from the speaker
// reaches the recording (user, 2026-12-11, question 262).

/// A bench whose dictation mutes the system's sound while recording.
fn muting(mic: FakeMic) -> Bench {
    let mut bench = Bench::new(mic);
    bench.app.settings.mute_while_recording = true;
    bench.app.settings.audio_feedback = true;
    bench
}

/// The cues of a start that muted and plays its sound: the mute is lifted
/// for the start sound (user, 2026-12-11, question 266).
const HEARD_START_SOUND: [Did; 4] = [Did::Ready, Did::LiftMute, Did::StartSound, Did::PutMuteBack];

#[test]
fn a_start_that_mutes_does_so_before_the_microphone_opens_and_not_again_at_its_cues() {
    let bench = muting(fake_microphone::mic());
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let log = bench.log();
    assert_eq!(
        &log[..3],
        &[
            Did::ProfileBegun,
            Did::LoadAsked,
            Did::Mute { mic_open: false },
        ],
        "muted right after the model's check: {log:?}"
    );
    assert_eq!(
        log.iter()
            .filter(|did| matches!(did, Did::Mute { .. }))
            .count(),
        1,
        "{log:?}"
    );
    assert_eq!(&log[log.len() - 4..], &HEARD_START_SOUND, "{log:?}");
}

#[test]
fn a_start_with_the_switch_off_mutes_nothing() {
    let bench = Bench::new(fake_microphone::mic());
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let log = bench.log();
    assert!(
        !log.iter()
            .any(|did| matches!(did, Did::Mute { .. } | Did::Unmute)),
        "{log:?}"
    );
}

#[test]
fn a_start_that_mutes_with_its_own_profile_follows_that_profiles_switch() {
    let mut bench = Bench::new(fake_microphone::mic());
    let mut own = ProfileValues::from_settings(&bench.app.settings);
    own.mute_while_recording = true;
    bench.app.own = Some(own);
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    assert!(bench.log().contains(&Did::Mute { mic_open: false }));
}

#[test]
fn a_start_without_a_model_mutes_nothing() {
    let mut bench = muting(fake_microphone::mic());
    bench.app.settings.selected_model = String::new();
    bench.app.loaded = None;
    assert!(matches!(bench.start(START), StartOutcome::NoModel));
    let log = bench.log();
    assert!(
        !log.iter().any(|did| matches!(did, Did::Mute { .. })),
        "{log:?}"
    );
}

#[test]
fn a_microphone_that_does_not_start_takes_the_mute_back() {
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let bench = muting(mic);
    assert!(matches!(bench.start(START), StartOutcome::RecordingFailed));
    let log = bench.log();
    let muted = log
        .iter()
        .position(|did| *did == Did::Mute { mic_open: false });
    let unmuted = log.iter().position(|did| *did == Did::Unmute);
    assert!(muted.is_some() && unmuted > muted, "{log:?}");
}

#[test]
fn a_start_whose_recording_a_cancel_stopped_meanwhile_takes_the_mute_back() {
    let mut bench = muting(fake_microphone::mic());
    bench.app.cancel_while_opening = Some(Arc::clone(&bench.rm));
    let _ = bench.start(START);
    assert!(!bench.rm.is_recording(), "the cancel stopped it");
    let log = bench.log();
    assert_eq!(log.last(), Some(&Did::Unmute), "{log:?}");
}

#[test]
fn a_secret_start_mutes_nothing_and_the_reveal_mutes_before_its_cues() {
    let bench = muting(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert_eq!(bench.log(), vec![Did::ProfileBegun], "a tap may follow");
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let log = bench.log();
    assert_eq!(
        &log[..3],
        &[
            Did::ProfileBegun,
            Did::LoadAsked,
            // The secret start opened it at the key's press.
            Did::Mute { mic_open: true },
        ],
        "{log:?}"
    );
    assert_eq!(&log[log.len() - 4..], &HEARD_START_SOUND, "{log:?}");
}

#[test]
fn a_tapped_secret_start_mutes_nothing() {
    let bench = muting(fake_microphone::mic());
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    discard_secret_start(secret, &bench.ports());
    assert_eq!(bench.log(), vec![Did::ProfileBegun, Did::ProfileEnded]);
}

#[test]
fn a_reveal_whose_microphone_does_not_start_takes_the_mute_back() {
    let mic = fake_microphone::mic();
    mic.fail_next_open(FakeError::PermissionDenied);
    let bench = muting(mic);
    // A Bluetooth microphone that opens only at the reveal.
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), false);
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert!(matches!(outcome, StartOutcome::RecordingFailed));
    let log = bench.log();
    let muted = log
        .iter()
        .position(|did| *did == Did::Mute { mic_open: false });
    let unmuted = log.iter().position(|did| *did == Did::Unmute);
    assert!(muted.is_some() && unmuted > muted, "{log:?}");
}

#[test]
fn a_start_that_mutes_without_sounds_never_lifts_its_mute() {
    let mut bench = muting(fake_microphone::mic());
    bench.app.settings.audio_feedback = false;
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let log = bench.log();
    assert_eq!(
        &log[log.len() - 2..],
        &[Did::Ready, Did::StartSound],
        "{log:?}"
    );
}

#[test]
fn a_start_that_does_not_mute_lifts_nothing_for_its_sound() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.settings.audio_feedback = true;
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let log = bench.log();
    assert_eq!(
        &log[log.len() - 2..],
        &[Did::Ready, Did::StartSound],
        "{log:?}"
    );
}

// DanyWhere: the input level of the microphone a dictation records from
// is raised while it records, when its settings say so
// (`raise_microphone_level`), on a made-up device.

/// The fake microphone's id, as its recorder reports it.
const LEVEL_MIC: &str = "fake:mic";

/// A bench whose microphone's level is `level`'s; the switch as `raises`
/// says.
fn leveled(level: &FakeLevel, raises: bool) -> Bench {
    let mic = fake_microphone::mic();
    let mut settings = bench_settings();
    settings.raise_microphone_level = raises;
    let rm = fake_microphone::manager_with_level(&mic, settings.clone(), level);
    Bench::with(mic, rm, settings)
}

/// Lets the started dictation record, waits for its cues and the level's
/// jobs: the level while it records.
fn level_while_recording(bench: &Bench, outcome: StartOutcome, level: &FakeLevel) -> Vec<f32> {
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    bench.rm.settle_input_level();
    level.levels(LEVEL_MIC).expect("the device has a level")
}

/// Stops `binding`'s recording and waits for the level's jobs.
fn stop_leveled(bench: &Bench, binding: &str) {
    fake_microphone::stop(&bench.rm, &bench.mic, binding);
    bench.rm.settle_input_level();
}

#[test]
fn a_dictation_with_the_level_switch_off_never_touches_the_level() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let bench = leveled(&level, false);
    let outcome = bench.start(START);
    assert_eq!(level_while_recording(&bench, outcome, &level), vec![0.27]);
    stop_leveled(&bench, START);
    assert_eq!(level.calls(), vec![], "not a single call");
}

#[test]
fn a_dictation_with_the_level_switch_on_raises_it_while_recording_and_puts_it_back() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let bench = leveled(&level, true);
    let outcome = bench.start(START);
    assert_eq!(level_while_recording(&bench, outcome, &level), vec![0.75]);
    stop_leveled(&bench, START);
    assert_eq!(level.levels(LEVEL_MIC), Some(vec![0.27]));
}

#[test]
fn a_dictation_raises_the_level_as_its_own_profile_says() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let mut bench = leveled(&level, false);
    let mut own = ProfileValues::from_settings(&bench.app.settings);
    own.raise_microphone_level = true;
    bench.app.own = Some(own);
    let outcome = bench.start(START);
    assert_eq!(level_while_recording(&bench, outcome, &level), vec![0.75]);
    stop_leveled(&bench, START);
    assert_eq!(level.levels(LEVEL_MIC), Some(vec![0.27]));
}

#[test]
fn a_secret_start_raises_nothing_and_the_reveal_raises_the_level() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let bench = leveled(&level, true);
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    bench.rm.settle_input_level();
    assert_eq!(level.calls(), vec![], "a tap may follow");
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    assert_eq!(level_while_recording(&bench, outcome, &level), vec![0.75]);
    stop_leveled(&bench, HOLD_NO_SPACE);
    assert_eq!(level.levels(LEVEL_MIC), Some(vec![0.27]));
}

#[test]
fn a_tapped_secret_start_never_touches_the_level() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let bench = leveled(&level, true);
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    discard_secret_start(secret, &bench.ports());
    // The caller drops the recording.
    bench.rm.cancel_recording();
    bench.rm.settle_input_level();
    assert_eq!(level.calls(), vec![]);
}

#[test]
fn a_dictation_whose_microphone_does_not_start_never_touches_the_level() {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    let bench = leveled(&level, true);
    bench.mic.fail_next_open(FakeError::PermissionDenied);
    assert!(matches!(bench.start(START), StartOutcome::RecordingFailed));
    bench.rm.settle_input_level();
    assert_eq!(level.calls(), vec![]);
}

/// How long the fake level device holds its answers at most: far beyond a
/// start on any machine, so only a start that waits for the device reaches
/// it, and a test whose start does still ends.
const LEVEL_HELD_AT_MOST: std::time::Duration = std::time::Duration::from_secs(20);

/// A dictation's start with the level switch on, a level device that doesn't
/// answer a read or set until the test lets it, and a model only the server
/// holds, whose server answers `server`: the start gives its cues (the first
/// audio and the ready cue) while the device still holds every answer, the
/// raise asked the device meanwhile, and once it answers the level is raised
/// and put back as ever.
fn starts_while_the_level_device_holds(name: &str, server: Option<Result<(), ServerNeeded>>) {
    let level = FakeLevel::with(LEVEL_MIC, &[0.27]);
    level.hold_answers(LEVEL_HELD_AT_MOST);
    let mut bench = leveled(&level, true);
    bench.app.loaded = None;
    bench.app.files = Err("Model not downloaded".to_string());
    bench.app.server = server;
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(12_000));
    cues_given(outcome);
    let held = level.holds_answers();
    let answered = level.calls();
    let asked = level.wait_for_a_held_call(LEVEL_HELD_AT_MOST);
    level.let_answers_go();
    assert!(
        held && answered.is_empty(),
        "{name}: the start gave its cues only once the level device answered: {answered:?}"
    );
    assert!(asked, "{name}: the raise asked the level device");
    bench.rm.settle_input_level();
    assert_eq!(level.levels(LEVEL_MIC), Some(vec![0.75]), "{name}");
    stop_leveled(&bench, START);
    assert_eq!(level.levels(LEVEL_MIC), Some(vec![0.27]), "{name}");
}

#[test]
fn a_slow_level_device_costs_the_dictations_start_nothing_whatever_the_server_does() {
    starts_while_the_level_device_holds("refused", Some(Err(ServerNeeded::Unreachable)));
    starts_while_the_level_device_holds("answers", Some(Ok(())));
}

// DanyWhere: a recording that shows no words only because the preview's
// model isn't downloaded says so on its overlay (user, 2026-12-27, 678).

fn missing_model() -> Option<PreviewHint> {
    Some(PreviewHint {
        model: "Nemotron Streaming 3.5".to_string(),
    })
}

impl Bench {
    /// What the overlay was told of the hint, with the shows and notices
    /// around it.
    fn hint_and_overlay(&self) -> Vec<&'static str> {
        self.log()
            .iter()
            .filter_map(|did| match did {
                Did::PreviewHint(Some(_)) => Some("hint"),
                Did::PreviewHint(None) => Some("no hint"),
                Did::Overlay(StartOverlay::Recording) => Some("pill"),
                Did::Overlay(StartOverlay::Streaming) => Some("live"),
                Did::Overlay(StartOverlay::Hidden) => Some("none"),
                Did::Notice(_) => Some("notice"),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn the_overlay_hears_why_no_words_show_before_it_shows_the_recording() {
    const OWN_MODEL: &str = "whisper-small";
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.hint = missing_model();
    bench.app.loaded = Some(OWN_MODEL.to_string());
    let mut own = bench.app.settings.clone();
    own.selected_model = OWN_MODEL.to_string();
    bench.app.own = Some(ProfileValues::from_settings(&own));
    let outcome = bench.start(START);
    fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
    cues_given(outcome);
    assert_eq!(bench.hint_and_overlay(), ["hint", "pill"]);
    assert!(bench.log().contains(&Did::PreviewHint(missing_model())));
    // Asked, and looked at again, with the dictation's own profile, whose
    // preview it is about.
    let hints = bench
        .got()
        .into_iter()
        .filter(|(step, _)| step.starts_with("hint"));
    let own = |step: &'static str| (step, OWN_MODEL.to_string());
    assert_eq!(hints.collect::<Vec<_>>(), [own("hint"), own("hint_told")]);
    fake_microphone::stop(&bench.rm, &bench.mic, START);
}

#[test]
fn a_secret_start_says_why_no_words_show_only_once_it_is_revealed() {
    let mut bench = Bench::new(fake_microphone::mic());
    bench.app.hint = missing_model();
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert_eq!(
        bench.hint_and_overlay(),
        [""; 0],
        "a tap would leave no trace"
    );
    let outcome = reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports());
    fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
    cues_given(outcome);
    assert_eq!(bench.hint_and_overlay(), ["hint", "pill"]);
    fake_microphone::stop(&bench.rm, &bench.mic, HOLD_NO_SPACE);
}

#[test]
fn an_overlay_that_shows_words_or_none_at_all_says_nothing_of_a_missing_model() {
    for (style, shows) in [(OverlayStyle::Live, "live"), (OverlayStyle::None, "none")] {
        let mut bench = Bench::new(fake_microphone::mic());
        bench.app.hint = missing_model();
        bench.app.streams = true;
        bench.app.settings.overlay_style = style;
        let outcome = bench.start(START);
        fake_microphone::play(&bench.mic, &fake_microphone::speech(24_000));
        cues_given(outcome);
        assert_eq!(bench.hint_and_overlay(), [shows]);
        fake_microphone::stop(&bench.rm, &bench.mic, START);
    }
}

#[test]
fn a_recording_that_does_not_begin_leaves_no_hint_behind() {
    // The coordinator reports no phase for a reveal that failed, so the
    // start itself takes the hint back.
    for revealed in [false, true] {
        let mic = fake_microphone::mic();
        mic.fail_next_open(FakeError::PermissionDenied);
        let mut bench = Bench::new(mic);
        bench.app.hint = missing_model();
        let outcome = if revealed {
            let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
            reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports())
        } else {
            bench.start(START)
        };
        assert!(matches!(outcome, StartOutcome::RecordingFailed));
        assert_eq!(
            bench.hint_and_overlay(),
            ["hint", "pill", "notice", "no hint"],
            "revealed: {revealed}"
        );
    }
}

#[test]
fn a_recording_stopped_while_it_starts_leaves_no_hint_behind() {
    for revealed in [false, true] {
        let mut bench = Bench::new(fake_microphone::mic());
        bench.app.hint = missing_model();
        bench.app.cancel_while_opening = Some(Arc::clone(&bench.rm));
        let _outcome = if revealed {
            let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), false);
            reveal_dictation(HOLD_NO_SPACE, secret, &bench.ports())
        } else {
            bench.start(START)
        };
        assert_eq!(
            bench.hint_and_overlay(),
            ["hint", "pill", "no hint"],
            "revealed: {revealed}"
        );
    }
}
