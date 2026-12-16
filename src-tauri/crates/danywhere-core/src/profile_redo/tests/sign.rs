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
const MAIL: &str = "com.apple.mail";

/// A model of the catalog the server writes text with; its files aren't
/// here.
const ON_SERVER: &str = "parakeet-ultra";

/// A model only this computer runs; its files are here.
const HERE: &str = "a-model-only-this-computer-runs";

fn on_server() -> String {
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
fn board() -> Arc<SignBoard> {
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
    let made = made_in_defaults(settings, e.id, end_with(false), false);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), Some(made));
    ports.surface.tell_signs_to(board.clone());
    (ports, e)
}

/// The models the redo transcribed with.
fn transcribed_with(ports: &FakeRedo) -> Vec<String> {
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
        assert_eq!(board.shown(), Some(expected), "{made} -> {target}");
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
    assert_eq!(board.told(), vec![cloud()]);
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
    let made = made_in_defaults(&settings, e.id, end_with(false), true);
    let ports = FakeRedo::new(settings.clone(), Some(MAIL), Some(made));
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
fn dictating(ports: &FakeRedo, settings: &AppSettings) {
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
    assert_eq!(board.told(), vec![cloud()]);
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
