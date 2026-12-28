//! The way from the sign-in to the first dictation: the one that works and
//! the four that go wrong most often.

use super::service::{the_way, Service};
use super::*;
use crate::server_signin::commands::ServerSignInFailure;
use crate::server_signin::session::SignInStore;
use danywhere_core::notices::NoticeCode;

/// A value of the table.
fn table(path: &[&str]) -> Value {
    path.iter()
        .fold(the_way(), |value, key| value[*key].clone())
}

fn text(path: &[&str]) -> String {
    table(path)
        .as_str()
        .expect("a text in the table")
        .to_string()
}

fn as_json(state: &ServerSignInState) -> Value {
    serde_json::to_value(state).expect("the state as JSON")
}

/// Signs the person in through the browser, from the press on "Sign in
/// with GitHub" to the sign-in's end; how it ended.
fn sign_in(app: &App) -> Option<ServerSignInFailure> {
    let page = app.start_sign_in();
    assert_eq!(
        as_json(&app.sign_in_state()),
        table(&["window", "signing_in"])
    );
    assert_eq!(app.browse(&page), 200, "the app's loopback page answers");
    app.sign_in_finished().error
}

/// A dictation went through as the first one does: the post-processed
/// text inserted, and History's entry with what was heard and the text.
fn went_through(dictated: &Dictated) {
    assert_eq!(
        dictated.inserted(),
        [text(&["service", "post_processed"])],
        "{:#?}",
        dictated.events
    );
    assert_eq!(dictated.notices(), []);
    let entries = dictated.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].transcription_text,
        text(&["service", "transcript"])
    );
    assert_eq!(
        entries[0].post_processed_text.as_deref(),
        Some(text(&["service", "post_processed"]).as_str())
    );
    assert!(entries[0].saved || !entries[0].file_name.is_empty());
}

/// The way that works: somebody new signs in, the server lets them in,
/// the app chooses the server's models for their languages, and their
/// first dictation comes out post-processed and stands in History.
#[test]
fn somebody_new_signs_in_and_the_first_dictation_comes_out_post_processed() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(
        as_json(&app.sign_in_state()),
        table(&["window", "signed_out"])
    );
    // The link asked with nothing, and the server refused it.
    assert_eq!(app.answered_state(), table(&["window", "before_sign_in"]));

    assert_eq!(sign_in(&app), None);
    assert_eq!(as_json(&app.sign_in_state()), table(&["window", "let_in"]));
    let stored = app.store().load().expect("the sign-in is kept");
    assert_eq!(stored.provider, text(&["person", "provider"]));
    assert_eq!(stored.subject, text(&["person", "subject"]));
    assert!(app.connected(), "the link reads the models");
    assert_eq!(
        app.choose_the_servers_models(),
        Some(text(&["window", "speech_model"]))
    );
    let settings = app.settings();
    assert_eq!(
        settings.server_post_processing,
        danywhere_core::post_process_place::ServerPostProcessing::Model {
            id: text(&["window", "post_process_model"])
        }
    );
    assert_eq!(app.server_state(), table(&["window", "connected"]));

    assert_eq!(app.live_words(), [text(&["service", "live_words"])]);
    let told = app.settings_told();
    let dictated = app.dictate(|| {});
    went_through(&dictated);
    // A dictation stores no setting, so no window reads them for it.
    assert_eq!(app.settings_told(), told);
    assert!(!service.seen_at("/v1/audio/transcriptions").is_empty());
    assert_eq!(service.seen_at("/v1/chat/completions").len(), 1);
    assert_eq!(service.ran_out(), Vec::<String>::new());
    // One browser page for all of it.
    assert_eq!(app.opened().len(), 1);
}

/// The person signs in before the server lets them in: the page says
/// "Almost there", the sign-in stays, and once the server lets them in
/// the app finds out by itself, says so, and the dictation goes through;
/// the person did nothing in between.
#[test]
fn a_person_let_in_later_needs_to_do_nothing() {
    let service = Service::start(false);
    let app = App::new(&service);

    assert_eq!(sign_in(&app), Some(ServerSignInFailure::NotUnlocked));
    assert_eq!(
        as_json(&app.sign_in_state()),
        table(&["window", "not_let_in"])
    );
    assert!(app.store().load().is_some(), "the sign-in stays");
    assert_eq!(app.answered_state(), table(&["window", "waiting"]));
    assert_eq!(app.told_let_in(), 0);

    service.let_in();
    // The sign-in asks again a minute after the refusal, by its clock.
    service.advance(crate::server_signin::session::REFUSED_PAUSE + 1);
    assert!(app.connected(), "the link finds out by itself");
    assert_eq!(app.told_let_in(), 1, "the person hears it once");
    assert_eq!(as_json(&app.sign_in_state()), table(&["window", "let_in"]));
    assert_eq!(
        app.choose_the_servers_models(),
        Some(text(&["window", "speech_model"]))
    );
    went_through(&app.dictate(|| {}));
    assert_eq!(app.opened().len(), 1, "no second sign-in");
}

/// The server's token, and the provider's ID token under it, run out while
/// the person speaks: the dictation's piece goes out with a renewed token,
/// and the dictation notices nothing.
#[test]
fn a_token_that_runs_out_in_the_middle_of_a_dictation_is_renewed_unnoticed() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(sign_in(&app), None);
    assert!(app.connected());
    app.choose_the_servers_models();
    let handed_out = service.tokens_handed_out();
    let renewals_before = service.seen_at("/dex/token").len();

    // Past the server's token and close to the end of the ID token.
    let id_token_lifetime = table(&["service", "id_token_lifetime_s"]).as_i64().unwrap();
    let dictated = app.dictate(|| service.advance(id_token_lifetime - 60));

    went_through(&dictated);
    assert!(
        service.tokens_handed_out() > handed_out,
        "a new token was exchanged"
    );
    assert!(
        service.seen_at("/dex/token").len() > renewals_before,
        "the ID token was renewed at the provider"
    );
    assert_eq!(
        service.ran_out(),
        Vec::<String>::new(),
        "no request went out with a token that ran out"
    );
}

/// The provider refuses the renewal (the person took DanyWhere's access
/// back): the sign-in ends, the dictation's recording waits in History,
/// and the notice says that the sign-in ended.
#[test]
fn a_refused_renewal_leaves_the_dictation_waiting_in_history() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(sign_in(&app), None);
    assert!(app.connected());
    app.choose_the_servers_models();

    let id_token_lifetime = table(&["service", "id_token_lifetime_s"]).as_i64().unwrap();
    let dictated = app.dictate(|| {
        service.refuse_renewals();
        service.advance(id_token_lifetime - 60);
    });

    assert_eq!(dictated.inserted(), Vec::<String>::new());
    let notices = dictated.notices();
    assert_eq!(
        notices
            .iter()
            .map(|notice| (notice.code, notice.detail.clone()))
            .collect::<Vec<_>>(),
        [(
            NoticeCode::ServerNeededForDictation,
            Some(ServerNeeded::SignInExpired.id().to_string())
        )]
    );
    let entries = dictated.entries();
    assert_eq!(entries.len(), 1, "the dictation waits in History");
    assert_eq!(entries[0].transcription_text, "");
    assert!(!entries[0].recording_not_saved, "with its recording");
    assert_eq!(app.store().load(), None, "the sign-in has ended");
    assert_eq!(service.seen_at("/v1/chat/completions").len(), 0);
}

/// The person takes the very model for this computer, and it doesn't run
/// here: its files are missing, or they are here and don't load. The server
/// that offers it gets no byte, and the recording waits in History.
#[test]
fn a_model_for_this_computer_that_does_not_run_leaves_the_dictation_in_history() {
    use danywhere_core::server_model_choice::{put_back, put_in_use};
    for files in [false, true] {
        let service = Service::start(true);
        let app = App::new(&service);
        assert_eq!(sign_in(&app), None);
        assert!(app.connected());
        let model = app.choose_the_servers_models().expect("the server's model");
        if files {
            let models = app.inner.data.path().join("models");
            std::fs::create_dir_all(&models).unwrap();
            let name = model.rsplit('/').next().unwrap();
            std::fs::write(models.join(name), b"no model").unwrap();
        }
        let manager = app.manager();
        // As the page Models and the tray take it
        // (`commands::models::switch_active_model`).
        let here = danywhere_core::model_choice::on_this_computer(&model);
        let mut replaced = None;
        app.inner
            .change(|s| replaced = Some(put_in_use(s, &here, true)));
        assert!(manager.load_model(&here).is_err(), "files: {files}");
        app.inner.change(|s| put_back(s, &replaced.unwrap()));
        assert_eq!(app.settings().selected_model, here);

        let dictated = app.dictate(|| ());
        assert_eq!(dictated.inserted(), Vec::<String>::new());
        assert_eq!(dictated.notices().len(), 1, "files: {files}");
        let entries = dictated.entries();
        assert_eq!(entries.len(), 1, "the dictation waits in History");
        assert_eq!(entries[0].transcription_text, "");
        assert!(!entries[0].recording_not_saved, "with its recording");
        assert_eq!(service.seen_at("/v1/audio/transcriptions").len(), 0);
        assert_eq!(service.seen_at("/v1/chat/completions").len(), 0);
    }
}

/// The server takes its token back while the app still takes it for valid
/// (a server started anew, a token withdrawn): the first request it refuses
/// has the sign-in renew the token, once for every request refused at the
/// same moment, and the dictation goes through as if nothing happened.
#[test]
fn a_token_the_server_took_back_is_renewed_once_and_the_dictation_goes_through() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(sign_in(&app), None);
    assert!(app.connected());
    app.choose_the_servers_models();
    let handed_out = service.tokens_handed_out();

    service.take_back_tokens();
    let dictated = app.dictate(|| {});

    went_through(&dictated);
    assert_eq!(
        service.tokens_handed_out(),
        handed_out + 1,
        "one renewal for every request the server refused"
    );
    assert!(app.store().load().is_some(), "the sign-in stays");
    assert_eq!(app.server_state(), table(&["window", "connected"]));
}

/// The server refuses the renewed token too: the refusal stands as a 401
/// always did, and the sign-in stays (its exchange took the person a moment
/// ago; signing in again wouldn't help). The recording waits in History
/// with the notice a refused token always had, each request renews once at
/// most, and nothing asks the server again by itself.
#[test]
fn a_server_that_refuses_the_renewed_token_too_keeps_the_sign_in() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(sign_in(&app), None);
    assert!(app.connected());
    app.choose_the_servers_models();
    let handed_out = service.tokens_handed_out();

    service.refuse_every_token();
    let dictated = app.dictate(|| {});

    assert_eq!(dictated.inserted(), Vec::<String>::new());
    assert_eq!(
        dictated
            .notices()
            .iter()
            .map(|notice| (notice.code, notice.detail.clone()))
            .collect::<Vec<_>>(),
        [(
            NoticeCode::ServerNeededForDictation,
            Some(ServerNeeded::NotUnlocked.id().to_string())
        )]
    );
    let entries = dictated.entries();
    assert_eq!(entries.len(), 1, "the dictation waits in History");
    assert_eq!(entries[0].transcription_text, "");
    assert!(!entries[0].recording_not_saved, "with its recording");
    assert!(app.store().load().is_some(), "the sign-in stays");
    let renewed = service.tokens_handed_out() - handed_out;
    // Two requests with a token went out, the piece and the link's ask
    // for the dictation after its refusal: each renewed once, never more.
    assert_eq!(renewed, 2, "one renewal per request refused");
    let with_token = |path: &str| {
        service
            .seen_at(path)
            .iter()
            .filter(|request| request.headers.contains_key("authorization"))
            .count()
    };
    assert_eq!(with_token("/v1/audio/transcriptions"), 2, "the piece twice");
    let asked = service.stub.seen().len();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        service.stub.seen().len(),
        asked,
        "nothing asks in the background"
    );
    assert_eq!(service.tokens_handed_out() - handed_out, renewed, "no loop");
    assert_ne!(
        app.sign_in_state().problem,
        Some(ServerSignInFailure::Expired),
        "nobody is asked to sign in again"
    );
}

/// The server no longer lets the person in, while the token it handed out
/// still holds: the request is refused (401) and the renewal's exchange too
/// (`invalid_grant`). Not let in, as a first sign-in that the server doesn't
/// let in says: the sign-in stays, the recording waits in History, and once
/// the server lets the person in again the next dictation goes through.
#[test]
fn a_person_locked_out_with_a_valid_token_is_not_let_in_and_stays_signed_in() {
    let service = Service::start(true);
    let app = App::new(&service);
    assert_eq!(sign_in(&app), None);
    assert!(app.connected());
    app.choose_the_servers_models();

    service.lock_out();
    service.take_back_tokens();
    let dictated = app.dictate(|| {});

    assert_eq!(dictated.inserted(), Vec::<String>::new());
    assert_eq!(
        dictated
            .notices()
            .iter()
            .map(|notice| (notice.code, notice.detail.clone()))
            .collect::<Vec<_>>(),
        [(
            NoticeCode::ServerNeededForDictation,
            Some(ServerNeeded::NotUnlocked.id().to_string())
        )]
    );
    assert_eq!(
        dictated.entries().len(),
        1,
        "the dictation waits in History"
    );
    assert!(app.store().load().is_some(), "the sign-in stays");
    assert_eq!(
        app.sign_in_state().problem,
        Some(ServerSignInFailure::NotUnlocked)
    );

    // Let in again: a minute after the refusal the app asks the exchange
    // once more, by itself, as for a person not let in yet.
    service.let_in();
    service.advance(crate::server_signin::session::REFUSED_PAUSE + 1);
    assert!(app.connected(), "the link finds out by itself");
    went_through(&app.dictate(|| {}));
}

/// The computer's clock is some minutes ahead of the server's or behind
/// it: the server's token lasts as long as its answer says from the moment
/// the app got it, by the app's own clock, so no request goes out with a
/// token the server finds run out, also past the token's quarter of an
/// hour, and the dictation goes through without any refusal.
#[test]
fn a_clock_wrong_by_some_minutes_costs_no_dictation() {
    for off in [-5 * 60, 5 * 60] {
        let service = Service::start(true);
        let app = App::with_clock_off(&service, off);
        assert_eq!(sign_in(&app), None, "{off}");
        assert!(app.connected(), "{off}");
        app.choose_the_servers_models();
        let token_lifetime = table(&["service", "token_lifetime_s"]).as_i64().unwrap();
        service.advance(token_lifetime - 60);
        went_through(&app.dictate(|| {}));
        assert_eq!(service.ran_out(), Vec::<String>::new(), "{off}");
        service.advance(token_lifetime);
        went_through(&app.dictate(|| {}));
        assert_eq!(service.ran_out(), Vec::<String>::new(), "{off}");
    }
}

/// The computer's clock is ten minutes and more behind the server's, or
/// ahead of it. The provider's ID token lasts an hour from when the
/// provider made it; a slow clock took it for younger than it was and
/// handed the server one that had run out, which the server refused, and the
/// dictation waited in History with "sign-in not set up correctly". Now the
/// app judges the ID token by the time it has had it, and every dictation
/// goes through: past the ID token's hour, in the middle of a dictation and
/// after it, without the server ever getting an ID token that ran out.
#[test]
fn a_clock_ten_minutes_and_more_off_costs_no_dictation_past_the_id_tokens_hour() {
    let id_token_lifetime = table(&["service", "id_token_lifetime_s"]).as_i64().unwrap();
    for off in [-11 * 60, -15 * 60, 15 * 60, 0] {
        let service = Service::start(true);
        let app = App::with_clock_off(&service, off);
        assert_eq!(sign_in(&app), None, "{off}");
        assert!(app.connected(), "{off}");
        app.choose_the_servers_models();

        // The ID token's hour ends while the person speaks, by more than
        // the minute the server's exchange allows past it.
        went_through(&app.dictate(|| service.advance(id_token_lifetime + 200)));
        // And once more, a whole hour later.
        service.advance(id_token_lifetime + 30);
        went_through(&app.dictate(|| {}));

        assert_eq!(service.run_out_id_tokens(), 0, "{off}");
        assert_eq!(service.ran_out(), Vec::<String>::new(), "{off}");
        assert!(app.store().load().is_some(), "{off}: the sign-in stays");
        assert_eq!(app.sign_in_state().problem, None, "{off}");
        assert_eq!(app.opened().len(), 1, "{off}: no second sign-in");
    }
}

/// The person signs in before the server lets them in, on a computer whose
/// clock is off. The server judges a fresh ID token by its own clock, so
/// its refusal means "not let in" whatever this clock says: the page says
/// "Almost there", the sign-in stays, the app keeps asking by itself, and
/// once the server lets the person in, they are told so and the dictation
/// goes through.
#[test]
fn a_person_not_let_in_on_a_clock_that_is_off_hears_not_let_in_and_later_is_let_in() {
    for off in [-15 * 60, -11 * 60, 15 * 60, 0] {
        let service = Service::start(false);
        let app = App::with_clock_off(&service, off);

        assert_eq!(
            sign_in(&app),
            Some(ServerSignInFailure::NotUnlocked),
            "{off}"
        );
        assert_eq!(
            as_json(&app.sign_in_state()),
            table(&["window", "not_let_in"]),
            "{off}"
        );
        assert!(app.store().load().is_some(), "{off}: the sign-in stays");
        assert_eq!(app.answered_state(), table(&["window", "waiting"]), "{off}");
        assert_eq!(app.told_let_in(), 0, "{off}");

        service.let_in();
        service.advance(crate::server_signin::session::REFUSED_PAUSE + 1);
        assert!(app.connected(), "{off}: the link finds out by itself");
        assert_eq!(app.told_let_in(), 1, "{off}: the person hears it once");
        assert_eq!(
            as_json(&app.sign_in_state()),
            table(&["window", "let_in"]),
            "{off}"
        );
        app.choose_the_servers_models();
        went_through(&app.dictate(|| {}));
        assert_eq!(app.opened().len(), 1, "{off}: no second sign-in");
    }
}

/// The person, not let in yet, sets a clock that was a quarter of an hour
/// fast right while the app waits to ask again. The wait is counted on the
/// monotonic clock, so it is over a minute later, not a quarter of an hour
/// and a minute, and the person is told they are in.
#[test]
fn a_clock_set_right_while_waiting_to_be_let_in_lengthens_no_wait() {
    let service = Service::start(false);
    let app = App::with_clock_off(&service, 15 * 60);
    assert_eq!(sign_in(&app), Some(ServerSignInFailure::NotUnlocked));

    app.set_clock_off(0);
    service.let_in();
    service.advance(crate::server_signin::session::REFUSED_PAUSE + 1);
    assert!(app.connected(), "the link finds out by itself");
    assert_eq!(app.told_let_in(), 1);
    assert_eq!(app.sign_in_state().problem, None);
}

/// The computer sleeps for more than the ID token's hour, which its
/// monotonic clock doesn't count (macOS, Linux), with a clock that was off
/// when the token came or was set wrong while it slept: by the computer's
/// clock the ID token still looks young, the server finds it run out and
/// answers as to a person not let in. The app asks the provider for a new
/// one once, and the dictation goes through.
#[test]
fn a_sleep_past_the_id_tokens_hour_on_a_clock_that_is_off_costs_no_dictation() {
    let id_token_lifetime = table(&["service", "id_token_lifetime_s"]).as_i64().unwrap();
    for (before, after) in [(-15 * 60, -15 * 60), (0, -15 * 60), (0, 0)] {
        let case = format!("{before} {after}");
        let service = Service::start(true);
        let app = App::with_clock_off(&service, before);
        assert_eq!(sign_in(&app), None, "{case}");
        assert!(app.connected(), "{case}");
        app.choose_the_servers_models();
        went_through(&app.dictate(|| {}));

        app.set_clock_off(after);
        app.sleep(id_token_lifetime + 100);
        went_through(&app.dictate(|| {}));

        assert!(
            service.run_out_id_tokens() <= 1,
            "{case}: refused once at most"
        );
        assert_eq!(service.ran_out(), Vec::<String>::new(), "{case}");
        assert_eq!(app.sign_in_state().problem, None, "{case}");
        assert!(app.store().load().is_some(), "{case}: the sign-in stays");
    }
}

/// The person sets the computer's clock right, or wrong, while the app
/// runs. How long a token holds is counted on a clock nobody sets, and how
/// far the clock is off is measured anew with each ID token: no request goes
/// out with a server's token or an ID token that ran out, and every
/// dictation goes through.
#[test]
fn a_clock_set_right_or_wrong_while_the_app_runs_costs_no_dictation() {
    let token_lifetime = table(&["service", "token_lifetime_s"]).as_i64().unwrap();
    let id_token_lifetime = table(&["service", "id_token_lifetime_s"]).as_i64().unwrap();
    for (before, after) in [
        (-15 * 60, 0),
        (0, -15 * 60),
        (15 * 60, 0),
        (0, 15 * 60),
        (-11 * 60, 11 * 60),
    ] {
        let service = Service::start(true);
        let app = App::with_clock_off(&service, before);
        assert_eq!(sign_in(&app), None, "{before} {after}");
        assert!(app.connected(), "{before} {after}");
        app.choose_the_servers_models();
        went_through(&app.dictate(|| {}));

        app.set_clock_off(after);
        // Past the server's token, then past the ID token's hour.
        service.advance(token_lifetime + 50);
        went_through(&app.dictate(|| {}));
        service.advance(id_token_lifetime);
        went_through(&app.dictate(|| {}));

        assert_eq!(service.run_out_id_tokens(), 0, "{before} {after}");
        assert_eq!(service.ran_out(), Vec::<String>::new(), "{before} {after}");
        assert_eq!(app.sign_in_state().problem, None, "{before} {after}");
    }
}

/// The person closes the browser's tab without signing in and presses
/// "Sign in" again: the new try signs in, the first one is gone without a
/// word, and the dictation goes through.
#[test]
fn a_sign_in_started_again_after_the_browser_was_closed_signs_in() {
    let service = Service::start(true);
    let app = App::new(&service);

    let abandoned = app.start_sign_in();
    assert_eq!(
        as_json(&app.sign_in_state()),
        table(&["window", "signing_in"])
    );
    assert_eq!(sign_in(&app), None, "the second try signs in");
    assert_eq!(app.opened().len(), 2);
    assert_ne!(app.opened()[0], app.opened()[1]);
    assert_eq!(app.opened()[0], abandoned);
    assert_eq!(
        service.seen_at("/dex/auth").len(),
        1,
        "only the second page was asked"
    );
    assert_eq!(as_json(&app.sign_in_state()), table(&["window", "let_in"]));
    assert!(app.connected());
    app.choose_the_servers_models();
    went_through(&app.dictate(|| {}));
}

/// The way that works with a new installation's own keys: tapped twice,
/// the one combination's first dictation comes out post-processed on the
/// server; held and let go, it goes in as the server heard it, and no
/// language model is asked.
#[test]
fn somebody_new_taps_for_the_post_processed_text_and_holds_for_the_plain_one() {
    use danywhere_core::end_keys::{EndChoice, PRESS_ID};
    let service = Service::start(true);
    let app = App::with_factory_keys(&service);
    assert_eq!(
        app.settings()
            .end_keys
            .iter()
            .map(|end| end.id.as_str())
            .collect::<Vec<_>>(),
        [PRESS_ID]
    );
    assert_eq!(sign_in(&app), None);
    assert!(app.connected(), "the link reads the models");
    assert!(app.choose_the_servers_models().is_some());

    let tapped = app.dictate_ending(EndChoice::Key(PRESS_ID.to_string()), || {});
    went_through(&tapped);
    assert_eq!(service.seen_at("/v1/chat/completions").len(), 1);

    let hold = app.settings().hold_keys[0].id.clone();
    let held = app.dictate_ending(EndChoice::Held(hold), || {});
    assert_eq!(held.inserted(), [text(&["service", "transcript"])]);
    assert_eq!(held.notices(), []);
    assert_eq!(
        service.seen_at("/v1/chat/completions").len(),
        1,
        "nothing more went to a language model"
    );
}
