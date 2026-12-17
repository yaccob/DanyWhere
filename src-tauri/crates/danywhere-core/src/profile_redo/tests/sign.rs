//! DanyWhere: the overlay's sign of a server while a dictation is redone
//! for the profile of the application it goes into
//! (`danywhere_core::server_sign`): it asks about the run that redo makes,
//! with the model of the profile it transcribes for, and says nothing for a
//! redo that sends no audio.

use std::sync::Arc;

use super::*;
use crate::profile_redo::testing::{FakeRedo, RedoCall};
use crate::server_sign::told::testing::SignBoard;
use crate::server_sign::ServerSign;
use crate::settings::OverlayStyle;
use crate::sharplight_server::ServerKind;
use crate::speech_server::testing::{offered, SERVER_NAME};

/// The application whose profile, "mail", the redo goes to.
pub(super) const MAIL: &str = "com.apple.mail";

/// A model of the catalog the server writes text with; its files aren't
/// here.
const ON_SERVER: &str = "parakeet-ultra";

/// A model only this computer runs; its files are here.
pub(super) const HERE: &str = "a-model-only-this-computer-runs";

pub(super) fn on_server() -> String {
    crate::catalog::app_model_id(ON_SERVER)
        .expect("a model of the catalog")
        .to_string()
}

/// Choosing by application with a Sharplight server set; the defaults
/// dictate with `made`, the profile "mail" with `target`.
fn stored(made: &str, target: &str) -> AppSettings {
    let target = target.to_string();
    // The overlay shows, in the defaults and in "mail": a hidden one asks
    // for no sign (`DictationState::dictation_profile`).
    let mut settings = choosing_mail(|mail| {
        mail.selected_model = target;
        mail.overlay_style = OverlayStyle::Live;
    });
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = made.to_string();
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    settings
}

/// The server is reached and writes [`ON_SERVER`]; [`HERE`]'s files are
/// here.
pub(super) fn board() -> Arc<SignBoard> {
    let board = Arc::new(SignBoard::default());
    board.link.connected(vec![offered(ON_SERVER, false, true)]);
    board.files_here(HERE);
    board
}

fn cloud() -> Option<ServerSign> {
    Some(ServerSign::Server {
        name: SERVER_NAME.to_string(),
    })
}

/// The last dictation, made in the defaults of `settings`, inserted into
/// Mail; the overlay's sign told on `board`.
fn ports_for(settings: &AppSettings, board: &Arc<SignBoard>) -> (FakeRedo, HistoryEntry) {
    let e = entry(vec![transcription("hallo")]);
    let mut made = made_in_defaults(settings, e.id, end_with(false), false);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), None);
    // Its recording session, the newest.
    made.session = Some(ports.surface.state().sessions().begin());
    *ports.made.lock().unwrap() = Some(made);
    ports.surface.tell_signs_to(board.clone());
    (ports, e)
}

/// The models the redo transcribed with.
pub(super) fn transcribed_with(ports: &FakeRedo) -> Vec<String> {
    ports
        .take()
        .into_iter()
        .filter_map(|call| match call {
            RedoCall::Transcribe(model) => Some(model),
            _ => None,
        })
        .collect()
}

#[test]
fn redo_sign_shows_the_server_where_the_new_profile_dictates_there() {
    let settings = stored(HERE, &on_server());
    let board = board();
    let (ports, e) = ports_for(&settings, &board);
    // The dictation itself ran here: its overlay showed no sign.
    let insert = for_insert(&ports, &e, &settings, &|_| {});
    assert!(insert.is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    assert_eq!(board.shown(), Some(cloud()), "told: {:?}", board.told());
    assert_eq!(ports.surface.sign_run_model(), Some(on_server()));
}

#[test]
fn redo_sign_shows_nothing_where_the_new_profile_dictates_here() {
    let settings = stored(&on_server(), HERE);
    let board = board();
    let (ports, e) = ports_for(&settings, &board);
    // The dictation itself went to the server.
    let insert = for_insert(&ports, &e, &settings, &|_| {});
    assert!(insert.is_some());
    assert_eq!(transcribed_with(&ports), [HERE.to_string()]);
    assert_eq!(board.shown(), Some(None), "told: {:?}", board.told());
    assert_eq!(ports.surface.sign_run_model(), Some(HERE.to_string()));
}

#[test]
fn redo_sign_outside_a_dictation_asks_with_the_profile_it_transcribes_for() {
    // "Paste Last Transcript": no dictation runs, the profile in use is
    // the defaults, the redo goes to Mail.
    for (made, target, expected) in [
        (HERE.to_string(), on_server(), cloud()),
        (on_server(), HERE.to_string(), None),
    ] {
        let settings = stored(&made, &target);
        let board = board();
        let (ports, e) = ports_for(&settings, &board);
        assert!(for_insert_outside_dictation(&ports, &e).is_some());
        assert_eq!(transcribed_with(&ports), vec![target.clone()]);
        // While it ran; once it is over, no sign stays.
        assert_eq!(board.told().first(), Some(&expected), "{made} -> {target}");
        assert_eq!(board.shown(), Some(None), "{made} -> {target}");
    }
}

#[test]
fn redo_sign_stays_with_the_run_when_the_profile_in_use_changes_meanwhile() {
    let settings = stored(HERE, &on_server());
    let board = board();
    let (mut ports, e) = ports_for(&settings, &board);
    // While the recording is transcribed again, the person puts a profile
    // in use that dictates here, and the tray looks at the sign.
    let mut switched = settings.clone();
    switched.selected_model = HERE.to_string();
    switched.active_profile_id = "mail".to_string();
    ports.switch_while_transcribing = Some(switched);
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    // Until the redo is over.
    assert_eq!(board.told(), vec![cloud(), None]);
}

#[test]
fn redo_sign_says_nothing_for_a_redo_outside_a_dictation_that_sends_no_audio() {
    // Mail post-processes another way; the text is post-processed again,
    // and no audio goes anywhere.
    let mut settings = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = on_server();
        mail.overlay_style = OverlayStyle::Live;
    });
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = on_server();
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    let board = board();
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), Some(made));
    ports.surface.tell_signs_to(board.clone());
    let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert_eq!(transcribed_with(&ports), Vec::<String>::new());
    assert_eq!(board.told(), vec![None]);
}

#[test]
fn redo_sign_in_a_dictation_that_only_post_processes_keeps_the_dictations() {
    let mut settings = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = on_server();
        mail.overlay_style = OverlayStyle::Live;
    });
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = on_server();
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    let board = board();
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), None);
    made.session = Some(ports.surface.state().sessions().begin());
    *ports.made.lock().unwrap() = Some(made);
    ports.surface.tell_signs_to(board.clone());
    // The dictation's audio went to the server: its sign stays.
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(transcribed_with(&ports), Vec::<String>::new());
    assert_eq!(board.told(), vec![cloud()]);
}

/// Where the overlay doesn't show with the look the redo's pills take (the
/// dictation's), nothing asks for a sign: the profile and the sign reach the
/// overlay together (`DictationState::dictation_profile`), or neither does.
#[test]
fn redo_sign_asks_nothing_where_the_overlay_does_not_show() {
    let mut settings = stored(HERE, &on_server());
    settings.overlay_style = OverlayStyle::None;
    let board = board();
    let (ports, e) = ports_for(&settings, &board);
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    assert_eq!(board.told(), vec![]);
}

/// The dictation that runs while the redo does: its run's signs begun on
/// the overlay with `settings`, its recording under way.
pub(super) fn dictating(ports: &FakeRedo, settings: &AppSettings) {
    ports.surface.set_dictation_profile(
        settings,
        None,
        Some(crate::server_sign::SignRun::dictation(
            settings,
            Some(false),
        )),
    );
    ports
        .surface
        .set_phase(crate::tray_state::TrayIconState::Recording);
}

/// "Paste Last Transcript" during a recording, into another profile that
/// only post-processes again: no audio of the redo's own goes anywhere,
/// and the running dictation's audio goes on to the server. Its cloud
/// stays.
#[test]
fn redo_sign_beside_a_dictation_that_runs_keeps_the_dictations_cloud() {
    let mut settings = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = on_server();
        mail.overlay_style = OverlayStyle::Live;
    });
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = on_server();
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    let board = board();
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), Some(made));
    ports.surface.tell_signs_to(board.clone());
    dictating(&ports, &settings);
    let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert_eq!(transcribed_with(&ports), Vec::<String>::new());
    assert!(
        board.told().iter().all(|told| *told == cloud()),
        "{:?}",
        board.told()
    );
    assert_eq!(ports.surface.sign_run_model(), Some(on_server()));
}

/// "Paste Last Transcript" during a recording that stays here, into a
/// profile whose model the server runs: the recording goes to the server
/// again, and the cloud shows for as long as it does; then the running
/// dictation's sign is back.
#[test]
fn redo_sign_beside_a_dictation_that_runs_shows_the_redos_cloud_while_it_runs() {
    let settings = stored(HERE, &on_server());
    let board = board();
    let (ports, e) = ports_for(&settings, &board);
    dictating(&ports, &settings);
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    assert_eq!(board.told(), vec![None, cloud(), None]);
    assert_eq!(ports.surface.sign_run_model(), Some(HERE.to_string()));
}

/// A redo outside a dictation that runs only here shows no cloud, also
/// where the last dictation's audio went to the server: only the redo's
/// own audio counts, as the app's port counts it
/// (`server_sign::sent_for_run`).
#[test]
fn redo_sign_outside_a_dictation_counts_only_its_own_audio() {
    let settings = stored(&on_server(), HERE);
    let board = board();
    board.audio_sent(Some(crate::server_sign::AudioSent {
        name: Some(SERVER_NAME.to_string()),
    }));
    let (ports, e) = ports_for(&settings, &board);
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), [HERE.to_string()]);
    assert_eq!(board.told(), vec![None]);
}

/// At a dictation's own end, the redo for the application it goes into
/// is the dictation's: what of its audio went out counts there.
#[test]
fn redo_sign_at_a_dictations_end_counts_what_went_out() {
    let settings = stored(&on_server(), HERE);
    let board = board();
    board.audio_sent(Some(crate::server_sign::AudioSent {
        name: Some(SERVER_NAME.to_string()),
    }));
    let (ports, e) = ports_for(&settings, &board);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(transcribed_with(&ports), [HERE.to_string()]);
    assert!(
        matches!(board.shown(), Some(Some(ServerSign::PartlySent { .. }))),
        "told: {:?}",
        board.told()
    );
}

/// Settings in which the server post-processes with a model of its own,
/// the way back to the profile's provider, OpenAI, is on, and Mail's
/// profile post-processes with other prompts than the defaults.
pub(super) fn falling_back() -> AppSettings {
    let mut settings = choosing_mail(|mail| {
        formal(mail);
        mail.selected_model = on_server();
        mail.overlay_style = OverlayStyle::Live;
        mail.post_process_provider_id = "openai".to_string();
        mail.post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        mail.post_process_providers =
            crate::settings::get_default_settings().post_process_providers;
        mail.post_process_api_keys
            .insert("openai".to_string(), "sk-test".to_string());
    });
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = on_server();
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    settings.server_post_processing = crate::post_process_place::ServerPostProcessing::Model {
        id: "gemma-4-26b".to_string(),
    };
    settings.server_post_processing_fallback =
        crate::post_process_place::ServerFallback::ProfileProvider;
    settings.post_process_providers =
        crate::settings::get_default_settings().post_process_providers;
    settings.post_process_provider_id = "openai".to_string();
    settings
        .post_process_models
        .insert("openai".to_string(), "gpt-5-mini".to_string());
    settings
        .post_process_api_keys
        .insert("openai".to_string(), "sk-test".to_string());
    settings
}

/// The last dictation, recording session 7, post-processed in the
/// defaults; inserted into Mail, whose profile post-processes again.
fn redone_in_mail(settings: &AppSettings, board: &Arc<SignBoard>) -> (FakeRedo, HistoryEntry) {
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut made = made_in_defaults(settings, e.id, end_with(false), true);
    made.session = Some(7);
    let mut ports = FakeRedo::new(settings.clone(), Some(MAIL), Some(made));
    ports.server_falls_back = true;
    ports.surface.tell_signs_to(board.clone());
    // Dictation 7 is the newest.
    while ports.surface.state().sessions().current() < 7 {
        ports.surface.state().sessions().begin();
    }
    (ports, e)
}

/// At a dictation's own end the redo for the application it goes into
/// post-processes again; the server doesn't, and the profile's provider
/// takes over from this computer: ➤ says so and names that provider, as on
/// a dictation's ordinary way.
#[test]
fn redo_sign_at_a_dictations_end_names_the_provider_on_the_way_back() {
    let settings = falling_back();
    let board = board();
    let (ports, e) = redone_in_mail(&settings, &board);
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let way_backs = ports.way_backs();
    assert!(
        matches!(
            way_backs.as_slice(),
            [crate::server_sign::RedoSign { run: Some(_) }]
        ),
        "{way_backs:?}"
    );
    let Some(sent) = board.text_shown().and_then(|text| text.sent) else {
        panic!("no ➤; told: {:?}", board.signs());
    };
    assert!(sent.fallback, "told: {:?}", board.signs());
    assert!(
        matches!(&sent.receiver.to, crate::words_go::Recipient::Provider { id, .. } if id == "openai"),
        "{sent:?}"
    );
}

/// The ➤ last told on `board`, which must be there.
fn arrow(board: &SignBoard) -> crate::words_go::SentText {
    match board.text_shown().and_then(|text| text.sent) {
        Some(sent) => sent,
        None => panic!("no ➤; told: {:?}", board.signs()),
    }
}

pub(super) fn names_openai(sent: &crate::words_go::SentText) -> bool {
    matches!(&sent.receiver.to, crate::words_go::Recipient::Provider { id, .. } if id == "openai")
}

/// "Paste Last Transcript" for another profile with no dictation running:
/// the server doesn't post-process, and the profile's provider takes over
/// from this computer: the redo's ➤ names it, as a dictation's does.
#[test]
fn redo_sign_outside_a_dictation_names_the_provider_on_the_way_back() {
    let settings = falling_back();
    let board = board();
    let (ports, e) = redone_in_mail(&settings, &board);
    let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    let signs = board.signs();
    assert!(
        signs
            .iter()
            .filter_map(|signs| signs.text.sent.as_ref())
            .any(|sent| sent.fallback && names_openai(sent)),
        "told: {signs:?}"
    );
    // Once the redo is over, no sign stays.
    assert_eq!(signs.last(), Some(&crate::server_sign::Signs::default()));
}

/// "Paste Last Transcript" during a recording, into a profile that only
/// post-processes again: its text goes out while it runs, so ➤ names whom
/// it goes to, the way back included, and the dictation's own signs are
/// back after it, without the redo's way back.
#[test]
fn redo_sign_beside_a_dictation_that_runs_shows_the_redos_text() {
    let settings = falling_back();
    let board = board();
    let (ports, e) = redone_in_mail(&settings, &board);
    dictating(&ports, &settings);
    let dictations = board.signs();
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    let signs = board.signs();
    let redo = signs
        .iter()
        .filter_map(|signs| signs.text.sent.as_ref())
        .find(|sent| sent.fallback);
    assert!(
        redo.is_some_and(names_openai),
        "no ➤ for the way back; told: {signs:?}"
    );
    assert_eq!(signs.last(), dictations.last(), "told: {signs:?}");
}

/// At the end of dictation 1, its redo for the application in front runs
/// while dictation 2 has started meanwhile: dictation 2's overlay keeps its
/// own profile and signs.
#[test]
fn redo_sign_at_the_end_of_an_older_dictation_leaves_the_newer_ones_overlay() {
    let settings = stored(HERE, &on_server());
    let board = board();
    let (ports, e) = ports_for(&settings, &board);
    // Dictation 1 began and is at its end; dictation 2 begins meanwhile,
    // here.
    let first = ports.surface.state().sessions().begin();
    if let Some(made) = ports.made.lock().unwrap().as_mut() {
        made.session = Some(first);
    }
    ports.surface.state().sessions().begin();
    dictating(&ports, &settings);
    ports.surface.take();
    let before = board.signs();
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    assert_eq!(board.signs(), before, "told: {:?}", board.signs());
    let profiles: Vec<_> = ports
        .surface
        .take()
        .into_iter()
        .filter(|call| {
            matches!(
                call,
                crate::surface::testing::SurfaceCall::DictationProfile(_)
            )
        })
        .collect();
    assert_eq!(profiles, vec![]);
}

/// At a dictation's end its redo for Mail transcribes again with Mail's
/// model, which takes no word lists, and Mail checks the names with OpenAI
/// without post-processing: ➤ says the check may go, and once the new
/// transcript has no word that sounds like a term, it goes.
#[test]
fn redo_sign_at_a_dictations_end_tells_whether_its_check_asks() {
    let another = "another-model-only-this-computer-runs";
    let mut settings = crate::settings::get_default_settings();
    checking_settings(&mut settings);
    settings.custom_words = vec!["Kubernetes".to_string()];
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_model = HERE.to_string();
    settings.profile_auto_by_app = true;
    crate::profiles::ensure_profiles(&mut settings);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |mail| {
        mail.selected_model = another.to_string();
    });
    mail.apps = vec![MAIL.to_string()];
    settings.profiles.push(mail);
    let board = board();
    board.files_here(another);
    let (ports, e) = ports_for(&settings, &board);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(transcribed_with(&ports), [another.to_string()]);
    let signs = board.signs();
    assert!(
        signs.iter().any(|signs| signs
            .text
            .sent
            .as_ref()
            .is_some_and(|sent| sent.purpose == crate::words_go::Purpose::NameCheck)),
        "➤ never said the check may go; told: {signs:?}"
    );
    assert_eq!(
        board.text_shown(),
        Some(crate::words_go::TextSign::default()),
        "told: {signs:?}"
    );
}

/// Settings that check the names with OpenAI from this computer.
fn checking_settings(settings: &mut AppSettings) {
    settings.word_list_llm_check = true;
    settings.post_process_provider_id = "openai".to_string();
    settings.post_process_providers =
        crate::settings::get_default_settings().post_process_providers;
    settings
        .post_process_models
        .insert("openai".to_string(), "gpt-5-mini".to_string());
    settings
        .post_process_api_keys
        .insert("openai".to_string(), "sk-test".to_string());
}

/// A dictation's entry knows its recording session, and a redo of it keeps
/// it: a later "Paste Last Transcript" counts its audio for that dictation
/// (`TranscriptionManager::runs_of_redone`).
#[test]
fn redo_keeps_the_session_of_the_dictation_it_redoes() {
    let settings = falling_back();
    let board = board();
    let (ports, e) = redone_in_mail(&settings, &board);
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(
        ports.made.lock().unwrap().as_ref().map(|made| made.session),
        Some(Some(7))
    );
}

/// Choosing by application with a Sharplight server set that runs
/// [`ON_SERVER`] and post-processes nothing; the defaults dictate with
/// `made`, Mail's profile with `target` and post-processes with other
/// prompts and OpenAI, asked from this computer.
pub(super) fn to_openai(made: &str, target: &str) -> AppSettings {
    let mut settings = falling_back();
    settings.server_post_processing = crate::post_process_place::ServerPostProcessing::Off;
    settings.selected_model = made.to_string();
    if let Some(mail) = settings.profiles.iter_mut().find(|p| p.id == "mail") {
        mail.values.selected_model = target.to_string();
    }
    settings
}

/// The last dictation, post-processed in the defaults with the newest
/// recording session, inserted into Mail; its signs watched on `board`.
pub(super) fn into_mail(
    settings: &AppSettings,
    board: &Arc<SignBoard>,
) -> (FakeRedo, HistoryEntry) {
    let e = entry(vec![
        transcription("hallo"),
        test_version("Hallo.", VersionAuthor::Ai),
    ]);
    let mut made = made_in_defaults(settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), None);
    made.session = Some(ports.surface.state().sessions().begin());
    *ports.made.lock().unwrap() = Some(made);
    ports.watch(board.clone());
    (ports, e)
}

/// What a server that wrote a transcript says of it.
pub(super) fn written_by_server() -> crate::history_versions::StepServer {
    crate::history_versions::StepServer {
        name: Some(SERVER_NAME.to_string()),
        part: crate::history_versions::ServerPart::Ran,
        sent: true,
        with_key: false,
        unsure: false,
    }
}

/// The link breaks, and the tray looks at the signs.
fn link_breaks(board: &Arc<SignBoard>) -> Box<dyn FnOnce(&FakeRedo) + Send> {
    let board = board.clone();
    Box::new(move |ports: &FakeRedo| {
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        ports.surface.look_at_sign();
    })
}

/// Each request that went to OpenAI had ➤ with OpenAI on the overlay at
/// its moment.
fn openai_named_at_each_request(ports: &FakeRedo) {
    let seen = ports.signs_at_requests();
    assert!(!seen.is_empty(), "no request went out");
    for signs in seen {
        assert!(
            signs
                .as_ref()
                .and_then(|signs| signs.text.sent.as_ref())
                .is_some_and(names_openai),
            "a request to OpenAI went out under {signs:?}"
        );
    }
}

/// A redo at a dictation's end transcribes again on the server, whose
/// transcript is in when the link breaks: its text goes to OpenAI all the
/// same, and ➤ says so.
#[test]
fn redo_sign_keeps_its_arrow_when_the_link_breaks_after_its_transcript() {
    let settings = to_openai(HERE, &on_server());
    let board = board();
    let (mut ports, e) = into_mail(&settings, &board);
    ports.heard_by = Some(written_by_server());
    *ports.before_post_process.lock().unwrap() = Some(link_breaks(&board));
    assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    openai_named_at_each_request(&ports);
}

/// A dictation that runs dictates with a model only the server has, which
/// can't be reached: its recording waits in History. "Paste Last
/// Transcript" during it post-processes the last entry again with OpenAI:
/// that text goes out, and ➤ says so.
#[test]
fn redo_sign_beside_a_dictation_that_waits_names_whom_its_text_goes_to() {
    let settings = to_openai(&on_server(), &on_server());
    let board = board();
    board
        .link
        .down_for(crate::speech_server::ServerDown::Unreachable);
    let (ports, e) = into_mail(&settings, &board);
    dictating(&ports, &settings);
    assert!(matches!(
        board.shown(),
        Some(Some(ServerSign::Waiting { .. }))
    ));
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), Vec::<String>::new());
    openai_named_at_each_request(&ports);
}

/// The dictation that runs goes to OpenAI (➤); "Paste Last Transcript"
/// during it post-processes again with the local model, whose text stays
/// here: the dictation's ➤ stays.
#[test]
fn redo_sign_beside_a_dictation_whose_text_stays_here_keeps_the_dictations() {
    let mut settings = to_openai(HERE, HERE);
    if let Some(mail) = settings.profiles.iter_mut().find(|p| p.id == "mail") {
        mail.values.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
    }
    let board = board();
    let (ports, e) = into_mail(&settings, &board);
    ports.surface.set_dictation_profile(
        &settings,
        None,
        Some(crate::server_sign::SignRun::dictation(
            &settings,
            Some(true),
        )),
    );
    ports
        .surface
        .set_phase(crate::tray_state::TrayIconState::Recording);
    assert!(names_openai(&arrow(&board)), "told: {:?}", board.signs());
    let seen = Arc::new(std::sync::Mutex::new(None));
    let noted = seen.clone();
    let watching = board.clone();
    *ports.before_post_process.lock().unwrap() = Some(Box::new(move |_: &FakeRedo| {
        *noted.lock().unwrap() = watching.text_shown();
    }));
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    let at_redo = seen.lock().unwrap().clone();
    assert!(
        at_redo
            .as_ref()
            .and_then(|text| text.sent.as_ref())
            .is_some_and(names_openai),
        "the dictation's ➤ was gone while the redo ran: {at_redo:?}"
    );
    assert!(names_openai(&arrow(&board)), "told: {:?}", board.signs());
}

/// "Paste Last Transcript" during a recording adds the redo's signs to the
/// dictation's; the profile on the overlay stays the dictation's.
#[test]
fn redo_sign_beside_a_dictation_keeps_its_profile() {
    let settings = falling_back();
    let board = board();
    let (ports, e) = redone_in_mail(&settings, &board);
    let dictations_profile = crate::app_profiles::OverlayProfile {
        name: "Default".to_string(),
        mode: crate::app_profiles::ProfileMode::Auto,
    };
    ports.surface.set_dictation_profile(
        &settings,
        Some(dictations_profile.clone()),
        Some(crate::server_sign::SignRun::dictation(
            &settings,
            Some(false),
        )),
    );
    ports
        .surface
        .set_phase(crate::tray_state::TrayIconState::Recording);
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    let profiles: Vec<_> = ports
        .surface
        .take()
        .into_iter()
        .filter_map(|call| match call {
            crate::surface::testing::SurfaceCall::DictationProfile(profile) => Some(profile),
            _ => None,
        })
        .collect();
    assert_eq!(profiles, vec![Some(dictations_profile)]);
}

/// "Paste Last Transcript" with no dictation running; a dictation begins
/// right after the redo looked whether one runs: the redo's look doesn't
/// take the new dictation's pills (here: a look without an overlay would
/// hide them), and its run is added to the board.
#[test]
fn redo_sign_outside_a_dictation_leaves_one_that_begins_meanwhile() {
    let settings = stored(HERE, &on_server());
    let mut hidden = settings.clone();
    hidden.overlay_style = OverlayStyle::None;
    let board = board();
    let (ports, e) = ports_for(&hidden, &board);
    // The new dictation's look shows the overlay; the redo's wouldn't.
    ports.surface.state().overlay_look().begin(&settings);
    ports.surface.begin_session_when_asked();
    assert!(for_insert_outside_dictation(&ports, &e).is_some());
    assert_eq!(transcribed_with(&ports), [on_server()]);
    assert!(ports.surface.state().overlay_look().enabled(true));
    assert_eq!(board.told(), vec![cloud(), None], "{:?}", board.signs());
}
