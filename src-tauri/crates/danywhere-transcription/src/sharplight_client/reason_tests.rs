//! The link asks a Sharplight server only with a reason, since the server
//! keeps a line of each request: a known offer is kept for its target, also
//! across a start, and with it the link asks only when a dictation starts,
//! somebody looks, or the target changes; without one it asks by itself
//! until the server answers.
//!
//! The links here run on a clock the test moves ([`LinkClock::moved`]), in
//! the app's own rhythm: what they do in ten minutes or five hours of the
//! app's time is counted exactly, and doesn't depend on how punctually a
//! busy machine wakes a sleeping thread. A request still takes the time the
//! stub takes on the computer's clock, and while one is under way the test
//! moves no clock.

use super::clock::LinkClock;
use super::stub::{Answer, Stub};
use super::tests::{
    connected, file_of, gemma_offer, models_asked, pass, pass_until, settled, until, until_within,
    FakeSignIn, KEY, LIMIT, MAP, MAP_PATH, MODELS, MODELS_WITH_KINDS,
};
use super::*;
use danywhere_core::recognition::{RunEngine, RunError, RunRequest};
use danywhere_core::speech_server::{ServerDown, ServerLink};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Where a test keeps the link's offer.
fn offer_file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("sharplight-offer.json")
}

/// A link in `rhythm` on a clock the test moves, keeping its offer in
/// `file`, set to `target`.
fn link(
    rhythm: Rhythm,
    file: &Path,
    target: Option<SharplightTarget>,
) -> (SharplightClient, LinkClock) {
    let (client, clock) = SharplightClient::start_moved(rhythm, Some(file));
    client.set_target(target);
    (client, clock)
}

fn keyed(stub: &Stub, key: &str) -> Option<SharplightTarget> {
    SharplightTarget::from_settings(&stub.base(), key)
}

fn signed(stub: &Stub, source: &Arc<FakeSignIn>) -> Option<SharplightTarget> {
    SharplightTarget::signed_in(&stub.base(), Arc::clone(source) as Arc<dyn BearerSource>)
}

/// Every request the stub got, the model list and the map alike.
fn requests(stub: &Stub) -> usize {
    stub.seen().len()
}

fn maps_asked(stub: &Stub) -> usize {
    stub.seen_at(MAP_PATH).len()
}

/// Has a link ask `target` once and keep what the server offers in `file`,
/// then lets it go once it rests: the offer the next link finds there. Its
/// clock never moves again, so it asks nothing more.
fn keep_offer(file: &Path, target: Option<SharplightTarget>) {
    let (first, _clock) = link(Rhythm::APP, file, target);
    until("the first link reaches the server", || connected(&first));
    settled(&first);
}

fn down_why(client: &SharplightClient) -> Option<ServerDown> {
    client.down()
}

/// Looks in front every `every` for `long` of the link's time, as the page
/// Server does while it is shown.
fn look_for(client: &SharplightClient, clock: &LinkClock, every: Duration, long: Duration) {
    let end = clock.now() + long;
    while clock.now() < end {
        client.look(true);
        pass(client, clock, every);
    }
}

/// The page's rhythm: it asks every three seconds while it is shown.
const PAGE_EVERY: Duration = Duration::from_secs(3);

// --- a known offer -----------------------------------------------------------

/// With a known offer, nobody dictating and nobody looking, the link asks
/// nothing, for hours.
#[test]
fn a_link_with_a_known_offer_that_nobody_uses_asks_nothing_for_hours() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    keep_offer(&file, keyed(&stub, KEY));
    let before = requests(&stub);

    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    pass(&client, &clock, 5 * HOUR);
    assert!(connected(&client));
    assert_eq!(
        requests(&stub),
        before,
        "no model list and no map in five hours"
    );

    // A sign-in asks for no token either.
    let signed_stub = Stub::start();
    signed_stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    let signed_file = dir.path().join("signed.json");
    keep_offer(&signed_file, signed(&signed_stub, &source));
    let (tokens, before) = (source.tokens_asked(), requests(&signed_stub));
    let (client, clock) = link(Rhythm::APP, &signed_file, signed(&signed_stub, &source));
    pass(&client, &clock, 5 * HOUR);
    assert!(connected(&client));
    assert_eq!(source.tokens_asked(), tokens, "no token asked for");
    assert_eq!(requests(&signed_stub), before);
}

/// A link started with a kept offer has it at once, with all it holds (the
/// speech models, the live one, the post-processing and the map), without a
/// request; a dictation's start then asks the model list once, and the map
/// not, since a kept map counts as read at the start.
#[test]
fn a_link_started_with_a_kept_offer_is_connected_at_once_and_before_use_asks_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS_WITH_KINDS)]);
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (before, maps) = (models_asked(&stub), maps_asked(&stub));
    assert!(maps >= 1, "the first link read the map");

    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("connected from the kept offer", || connected(&client));
    let offer = client.offer().expect("an offer");
    assert!(
        offer
            .iter()
            .any(|model| model.id == "parakeet-ultra" && model.whole),
        "{offer:?}"
    );
    assert!(
        offer
            .iter()
            .any(|model| model.id == "nemotron-3.5-asr-streaming-0.6b" && model.live),
        "{offer:?}"
    );
    assert_eq!(client.post_process_offer(), Some(gemma_offer("127.0.0.1")));
    let state = client.settings_state();
    assert!(state.speech_models.expect("a map").from_server);
    settled(&client);
    assert_eq!(models_asked(&stub), before, "nothing asked");
    assert_eq!(maps_asked(&stub), maps, "nothing asked");

    // A minute later a dictation starts.
    pass(&client, &clock, MINUTE);
    client.before_use();
    until("asked before the dictation", || {
        models_asked(&stub) == before + 1
    });
    pass(&client, &clock, HOUR);
    assert_eq!(models_asked(&stub), before + 1, "exactly one request");
    assert_eq!(maps_asked(&stub), maps, "the map was read a minute ago");
    assert!(connected(&client));
}

// --- without a known offer ---------------------------------------------------

/// Without a kept offer the link asks at once, again after failures (after
/// 5 s and 10 s more), and not any more once the server answered.
#[test]
fn without_a_kept_offer_the_link_asks_until_the_first_answer_and_then_falls_silent() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![
            Answer::json(502, "{}"),
            Answer::json(502, "{}"),
            Answer::json(200, MODELS),
        ],
    );
    let (client, clock) = link(Rhythm::APP, &offer_file(&dir), keyed(&stub, KEY));
    let took = pass_until(&client, &clock, "connected", HOUR, || connected(&client));
    assert_eq!(took, RETRY_FIRST * 3, "asked at 0, 5 and 15 s");
    assert_eq!(models_asked(&stub), 3);
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(models_asked(&stub), 3, "silent once the server answered");
    assert!(connected(&client));
}

/// A person the server hasn't let in yet: the link keeps asking, also a
/// link started anew, until the sign-in gives a token; then it is silent.
#[test]
fn not_unlocked_keeps_the_link_asking_until_a_token_and_then_it_falls_silent() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    source.fail_with(Some(BearerFault::NotUnlocked));

    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    let took = pass_until(&client, &clock, "asked three times", HOUR, || {
        source.tokens_asked() >= 3
    });
    assert_eq!(took, RETRY_FIRST * 3, "asked at 0, 5 and 15 s");
    drop(client);

    // A link started anew asks by itself as well.
    let asked = source.tokens_asked();
    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    pass_until(
        &client,
        &clock,
        "the new link asks again and again",
        HOUR,
        || source.tokens_asked() >= asked + 3,
    );

    source.fail_with(None);
    pass_until(&client, &clock, "let in", HOUR, || connected(&client));
    let (tokens, lists) = (source.tokens_asked(), models_asked(&stub));
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(source.tokens_asked(), tokens, "silent once let in");
    assert_eq!(models_asked(&stub), lists);
}

/// A server that says "not unlocked" to a person whose offer was known
/// drops that offer: the wait begins again, also after a start.
#[test]
fn not_unlocked_drops_a_known_offer_and_the_wait_begins_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    keep_offer(&file, signed(&stub, &source));
    let kept_with = source.tokens_asked();

    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    until("connected from the kept offer", || connected(&client));
    settled(&client);
    assert_eq!(
        source.tokens_asked(),
        kept_with,
        "the kept offer asks nothing"
    );
    source.fail_with(Some(BearerFault::NotUnlocked));
    let asked = source.tokens_asked();
    client.before_use();
    pass_until(
        &client,
        &clock,
        "the link keeps asking by itself",
        HOUR,
        || source.tokens_asked() >= asked + 3,
    );
    drop(client);

    // Nothing is known after a start either: it is asked at once.
    let asked = source.tokens_asked();
    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    let took = pass_until(&client, &clock, "asked", HOUR, || {
        source.tokens_asked() > asked
    });
    assert_eq!(took, Duration::ZERO, "asked at once");
    assert!(!connected(&client));
}

/// After an ended sign-in or a refused key the link asks nothing by itself:
/// it waits for a reason.
#[test]
fn an_ended_sign_in_and_a_refused_key_ask_nothing_by_themselves() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    source.fail_with(Some(BearerFault::Expired));
    let (client, clock) = link(
        Rhythm::APP,
        &dir.path().join("ended.json"),
        signed(&stub, &source),
    );
    until("asked", || source.tokens_asked() >= 1);
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(
        source.tokens_asked(),
        1,
        "an ended sign-in asks nothing more"
    );
    assert_eq!(down_why(&client), Some(ServerDown::Unauthorized));

    let refusing = Stub::start();
    refusing.answer(
        "/v1/models",
        vec![Answer::json(401, r#"{"error":{"code":"invalid_api_key"}}"#)],
    );
    let (client, clock) = link(
        Rhythm::APP,
        &dir.path().join("refused.json"),
        keyed(&refusing, KEY),
    );
    until("refused", || down_why(&client).is_some());
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(
        models_asked(&refusing),
        1,
        "a refused key asks nothing more"
    );
}

// --- whose offer it is -------------------------------------------------------

/// A link that may not use the offer kept in its file: it asks `stub`,
/// which it never does with a kept offer before anything gives it a reason.
fn not_kept(stub: &Stub, file: &Path, target: Option<SharplightTarget>) {
    let before = models_asked(stub);
    let (client, _clock) = link(Rhythm::APP, file, target);
    until("asked, since nothing was kept for it", || {
        models_asked(stub) > before
    });
    drop(client);
}

#[test]
fn a_kept_offer_is_only_for_its_address_its_key_and_its_person() {
    let dir = tempfile::tempdir().unwrap();
    // A file of its own for each case: a link let go finishes its ask.
    let case = |name: &str| dir.path().join(format!("{name}.json"));
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let other = Stub::start();
    other.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let person = FakeSignIn::new("google:sub-1");

    // The offer is kept, and used.
    let file = case("kept");
    keep_offer(&file, keyed(&stub, KEY));
    let before = models_asked(&stub);
    let (client, _clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    settled(&client);
    assert_eq!(models_asked(&stub), before, "nothing asked");

    // Another address.
    let file = case("address");
    keep_offer(&file, keyed(&stub, KEY));
    not_kept(&other, &file, keyed(&other, KEY));
    // Another key.
    let file = case("key");
    keep_offer(&file, keyed(&stub, KEY));
    not_kept(&stub, &file, keyed(&stub, "sl_other_key"));
    // Another person.
    let file = case("person");
    keep_offer(&file, signed(&stub, &person));
    not_kept(
        &stub,
        &file,
        signed(&stub, &FakeSignIn::new("google:sub-2")),
    );

    // Signed out: the link asks with nothing, and the offer is gone, also
    // for the person signing in again.
    let file = case("signed-out");
    keep_offer(&file, signed(&stub, &person));
    let (client, _clock) = link(Rhythm::APP, &file, signed(&stub, &person));
    until("kept", || connected(&client));
    client.set_target(keyed(&stub, ""));
    until("signing out removes the kept offer", || !file.exists());
    settled(&client);
    drop(client);
    not_kept(&stub, &file, signed(&stub, &person));

    // A damaged file, and one of a version this app doesn't know.
    let file = case("damaged");
    keep_offer(&file, keyed(&stub, KEY));
    let kept = std::fs::read_to_string(&file).expect("the kept offer");
    std::fs::write(&file, &kept[..kept.len() / 2]).unwrap();
    not_kept(&stub, &file, keyed(&stub, KEY));
    let file = case("version");
    keep_offer(&file, keyed(&stub, KEY));
    let mut kept: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    kept["version"] = serde_json::json!(99);
    std::fs::write(&file, kept.to_string()).unwrap();
    not_kept(&stub, &file, keyed(&stub, KEY));
}

/// The file holds what the server offered and nothing of who asked: no key,
/// no token, no identity.
#[test]
fn the_kept_offer_holds_no_key_no_token_and_no_identity() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let keyed_file = dir.path().join("keyed.json");
    keep_offer(&keyed_file, keyed(&stub, KEY));
    let person = FakeSignIn::new("google:sub-1 person@example.org");
    let signed_file = dir.path().join("signed.json");
    keep_offer(&signed_file, signed(&stub, &person));

    for file in [&keyed_file, &signed_file] {
        let kept = std::fs::read_to_string(file).expect("a kept offer");
        assert!(kept.contains("parakeet-ultra"), "{kept}");
        for secret in [KEY, "slt_", "sub-1", "person@example.org", "google"] {
            assert!(!kept.contains(secret), "{secret} in {kept}");
        }
    }
}

// --- looking -----------------------------------------------------------------

/// A page that stays open asks once; opened again after a pause, it asks
/// again; while the server is down, it retries in the retry rhythm, at
/// least the gap apart, and only while it is looked at.
#[test]
fn looking_asks_once_per_look_and_retries_only_while_the_server_is_down() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("connected", || connected(&client));
    let before = models_asked(&stub);

    // Ten minutes on the page.
    look_for(&client, &clock, PAGE_EVERY, 10 * MINUTE);
    assert_eq!(models_asked(&stub), before + 1, "one look, one ask");

    // A window in the background looks at nothing.
    let end = clock.now() + 10 * MINUTE;
    while clock.now() < end {
        client.look(false);
        pass(&client, &clock, PAGE_EVERY);
    }
    assert_eq!(models_asked(&stub), before + 1);

    // Back in front after that pause: one more, and only one while the page
    // stays in front.
    look_for(&client, &clock, PAGE_EVERY, 2 * MINUTE);
    assert_eq!(models_asked(&stub), before + 2);

    // The server is gone: while the page shows it, the link retries.
    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    pass(&client, &clock, MINUTE);
    let down_from = models_asked(&stub);
    look_for(&client, &clock, PAGE_EVERY, 10 * MINUTE);
    let retries = models_asked(&stub) - down_from;
    assert_eq!(
        retries, 7,
        "the look's ask, then each after the retry rhythm's wait (at least the gap, \
         10 s) at the page's next look: at 0, 12, 24, 45, 87, 168 and 330 s"
    );
    // Nobody looks: nothing more.
    let stopped = models_asked(&stub);
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(models_asked(&stub), stopped);
}

// --- an old failure at a dictation's start -----------------------------------

/// A failure older than `fresh_for_use` is set aside by a dictation's
/// start: the start's checks see none, a load waits for the fresh answer,
/// and what shows where a dictation goes keeps the failure. A fresh failure
/// stays.
#[test]
fn a_failure_older_than_fresh_for_use_is_set_aside_by_a_dictations_start() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    // The asks that follow a failed start come later than the failure gets
    // old here: they would keep it fresh.
    let rhythm = Rhythm {
        retry_first: 2 * MINUTE,
        retry_max: 2 * MINUTE,
        ..Rhythm::APP
    };
    let (client, clock) = link(rhythm, &file, keyed(&stub, KEY));
    until("connected", || connected(&client));

    // The server fails the start's ask, slowly.
    stub.answer(
        "/v1/models",
        vec![Answer::json(502, "{}").after(Duration::from_millis(200))],
    );
    client.before_use();
    until("down", || down_why(&client).is_some());
    // A start right after it: the failure is fresh.
    client.before_use();
    assert_eq!(down_why(&client), Some(ServerDown::Unreachable));
    assert_eq!(client.last_down(), Some(ServerDown::Unreachable));

    // A start once it is older than `fresh_for_use`: set aside until the
    // link asked again.
    pass(&client, &clock, FRESH_FOR_USE + Duration::from_secs(1));
    client.before_use();
    assert_eq!(down_why(&client), None, "an old failure decides nothing");
    assert!(!client.failing());
    assert_eq!(
        client.last_down(),
        Some(ServerDown::Unreachable),
        "the tray's line stays"
    );
    until("the fresh answer", || down_why(&client).is_some());

    // The server is back: an old failure has a load wait for the answer.
    pass(&client, &clock, FRESH_FOR_USE + Duration::from_secs(1));
    stub.answer(
        "/v1/models",
        vec![Answer::json(200, MODELS).after(Duration::from_millis(200))],
    );
    client.before_use();
    let runs = client.runs();
    assert!(runs.load(&file_of("parakeet-ultra"), LIMIT).is_ok());
}

// --- an ended sign-in --------------------------------------------------------

/// A sign-in whose dates say it has run its time is ended without a
/// request: at the start, over a kept offer, and while the link runs, by
/// the check once an hour.
#[test]
fn a_sign_in_that_has_run_its_time_is_ended_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    keep_offer(&file, signed(&stub, &source));

    // While the link runs: within the check's hour.
    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    until("kept", || connected(&client));
    settled(&client);
    let (tokens, before) = (source.tokens_asked(), requests(&stub));
    pass(&client, &clock, 10 * MINUTE);
    source.run_out();
    let took = pass_until(&client, &clock, "ended", 2 * HOUR, || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
    assert_eq!(took, SIGN_IN_CHECK - 10 * MINUTE, "at the hour's check");
    assert_eq!(client.offer(), None);
    assert_eq!(source.tokens_asked(), tokens, "no token asked for");
    assert_eq!(requests(&stub), before, "no request");
    drop(client);

    // At a start, over the offer kept for it.
    let other_file = dir.path().join("ended-at-start.json");
    let fresh = FakeSignIn::new("google:sub-1");
    keep_offer(&other_file, signed(&stub, &fresh));
    let (fresh_tokens, fresh_before) = (fresh.tokens_asked(), requests(&stub));
    fresh.run_out();
    let (client, clock) = link(Rhythm::APP, &other_file, signed(&stub, &fresh));
    let took = pass_until(&client, &clock, "ended", HOUR, || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
    assert_eq!(took, Duration::ZERO, "ended at once");
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(fresh.tokens_asked(), fresh_tokens, "no token asked for");
    assert_eq!(requests(&stub), fresh_before, "no request");
}

// --- whoever follows the link at the app's start -----------------------------

/// Counts how often a follower of `client` was told.
fn follower_of(client: &SharplightClient) -> Arc<std::sync::atomic::AtomicUsize> {
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&told);
    client.when_state_changes(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    told
}

/// A follower that subscribed before the target was set is told once that
/// the link is connected from the kept offer, even when that came before
/// its first run; an ask that answers alike tells nothing more.
#[test]
fn a_follower_is_told_of_the_kept_offer_however_fast_it_comes() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));

    let (client, _clock) = SharplightClient::start_moved(Rhythm::APP, Some(&file));
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // The follower subscribes now and runs only once the link is connected.
    let follows = {
        let told = Arc::clone(&told);
        client.follow_states(move || {
            told.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
    };
    client.set_target(keyed(&stub, KEY));
    until("connected from the kept offer", || connected(&client));
    danywhere_core::runtime::spawn(follows);
    until("told of the connection", || {
        told.load(std::sync::atomic::Ordering::SeqCst) == 1
    });

    // The same through `when_state_changes`, as the app's start does it.
    let (other, _other_clock) = SharplightClient::start_moved(Rhythm::APP, Some(&file));
    let follower = follower_of(&other);
    other.set_target(keyed(&stub, KEY));
    until("told at the start", || {
        follower.load(std::sync::atomic::Ordering::SeqCst) == 1
    });

    // A state that stays tells nothing. The followers run on the core's
    // runtime, beside the link's clock: what a change would have told them
    // they hear within a moment of the computer's time.
    client.before_use();
    other.before_use();
    settled(&client);
    settled(&other);
    std::thread::sleep(Duration::from_millis(300));
    assert!(connected(&client) && connected(&other));
    assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(follower.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// While somebody looks in front and the server doesn't let the person in
/// yet, the link asks at least once a minute; without a look it keeps the
/// retry rhythm.
#[test]
fn looking_while_not_unlocked_asks_at_least_once_a_minute() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    source.fail_with(Some(BearerFault::NotUnlocked));
    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));

    // Nobody looks until the retry rhythm reached its longest wait: asks
    // at 0, 5, 15, 35, 75, 155 and 315 s.
    pass(&client, &clock, 10 * MINUTE);
    assert_eq!(source.tokens_asked(), 7);
    let from = source.tokens_asked();
    look_for(&client, &clock, PAGE_EVERY, 10 * MINUTE);
    let looked = source.tokens_asked() - from;
    assert_eq!(
        looked, 10,
        "the look's ask, then one every minute in ten minutes of looking"
    );

    // Nobody looks: the retry rhythm again, every five minutes.
    let from = source.tokens_asked();
    pass(&client, &clock, 30 * MINUTE);
    let alone = source.tokens_asked() - from;
    assert_eq!(alone, 6, "asked {alone} times in 30 min without a look");
    assert!(!connected(&client));
}

// --- a dictation that didn't reach the server --------------------------------

/// A server a dictation's start didn't reach is asked again by itself, in
/// the retry rhythm, until it answers; then the link falls silent.
#[test]
fn after_a_dictation_found_the_server_away_the_link_asks_until_it_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    // Two minutes later the server is back: asked at 0, 5, 15, 35 and 75 s
    // so far, next at 155 s.
    pass(&client, &clock, 2 * MINUTE);
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let took = pass_until(
        &client,
        &clock,
        "connected again without another reason",
        HOUR,
        || connected(&client),
    );
    assert_eq!(took, Duration::from_secs(155 - 120));

    let asked = models_asked(&stub);
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(
        models_asked(&stub),
        asked,
        "silent once the server answered"
    );
}

/// A server that stays away (busy, here) after a dictation's start is asked
/// for ten minutes from that start and then no more; its failure is
/// forgotten then, and a later start begins the ten minutes anew.
#[test]
fn a_server_that_stays_away_is_asked_for_ten_minutes_after_a_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let before = models_asked(&stub);

    stub.answer("/v1/models", vec![Answer::json(429, "{}")]);
    client.before_use();
    pass(&client, &clock, RETRY_AFTER_USE);
    let within = models_asked(&stub) - before;
    assert_eq!(
        within, 7,
        "asked {within} times in ten minutes; at 0, 5, 15, 35, 75, 155 and 315 s"
    );
    let stopped = models_asked(&stub);
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(models_asked(&stub), stopped, "silent after ten minutes");
    assert_eq!(client.last_down(), None, "as after the app's start");
    assert!(connected(&client));

    // A later dictation: ten minutes anew.
    client.before_use();
    until("busy again", || down_why(&client) == Some(ServerDown::Busy));
    pass(&client, &clock, RETRY_AFTER_USE);
    let again = models_asked(&stub) - stopped;
    assert_eq!(again, 7, "asked {again} times after the next start");
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(models_asked(&stub), stopped + 7, "silent again");
}

/// The ten minutes are a dictation's: a look that fails retries only while
/// the page is looked at, and a refused key asks nothing by itself after a
/// dictation either.
#[test]
fn a_failed_look_and_a_refused_key_get_no_ten_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let before = models_asked(&stub);
    client.look(true);
    until("down", || down_why(&client).is_some());
    pass(&client, &clock, HOUR);
    assert_eq!(models_asked(&stub), before + 1, "one look, one ask");
    assert_eq!(client.last_down(), None, "its failure is forgotten too");

    stub.answer("/v1/models", vec![Answer::json(401, "{}")]);
    client.before_use();
    until("refused", || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
    pass(&client, &clock, HOUR);
    assert_eq!(models_asked(&stub), before + 2, "a refused key, one ask");
    assert_eq!(
        client.last_down(),
        Some(ServerDown::Unauthorized),
        "a refusal stays"
    );
}

// --- who hears that the server is away, or back ------------------------------

/// Counts how often `client` told that it found the server unreachable
/// (`when_away`), and that it reached it again (`when_reached_again`).
fn told_of(
    client: &SharplightClient,
) -> (
    Arc<std::sync::atomic::AtomicUsize>,
    Arc<std::sync::atomic::AtomicUsize>,
) {
    let away = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let back = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&away);
    client.when_away(Arc::new(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    let counter = Arc::clone(&back);
    client.when_reached_again(Arc::new(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    (away, back)
}

fn count(told: &std::sync::atomic::AtomicUsize) -> usize {
    told.load(std::sync::atomic::Ordering::SeqCst)
}

/// Only the ask a dictation's start made tells that the server is
/// unreachable: not a look's, and not the asks in the ten minutes after
/// the dictation.
#[test]
fn only_the_ask_for_a_dictation_tells_that_the_server_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (away, _) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let before = models_asked(&stub);
    client.look(true);
    until("the look found it down", || {
        models_asked(&stub) > before && down_why(&client) == Some(ServerDown::Unreachable)
    });
    settled(&client);
    assert_eq!(count(&away), 0, "a look tells nothing");

    // Older than `fresh_for_use`: the dictation's start asks.
    pass(&client, &clock, FRESH_FOR_USE + Duration::from_secs(1));
    let before = models_asked(&stub);
    client.before_use();
    until("the start asked", || models_asked(&stub) > before);
    until("told once", || count(&away) == 1);
    // The ten minutes' asks find it away too, and tell nothing: the look's
    // failure counts among those in a row, so they come after 10, 30, 70,
    // 150 and 310 s.
    let asked = models_asked(&stub);
    pass(&client, &clock, RETRY_AFTER_USE);
    assert_eq!(models_asked(&stub), asked + 5, "the link went on asking");
    assert_eq!(count(&away), 1, "the later asks tell nothing");
}

/// A dictation that starts while a look's ask is still under way is told
/// what that ask finds: it doesn't wait for one of its own.
#[test]
fn a_dictation_that_starts_while_a_looks_ask_is_under_way_hears_what_it_finds() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (away, _) = told_of(&client);
    let before = models_asked(&stub);
    client.look(true);
    until("a look asked", || models_asked(&stub) > before);
    // Past the look's span, and still within `fresh_for_use` of its ask:
    // the next look is a new one, and a dictation's start asks nothing of
    // its own.
    pass(&client, &clock, LOOK_SPAN + Duration::from_secs(1));

    // The look's ask takes its time to fail.
    stub.answer(
        "/v1/models",
        vec![Answer::json(502, "{}").after(Duration::from_millis(500))],
    );
    client.look(true);
    until("the look's ask is under way", || {
        models_asked(&stub) == before + 2
    });
    client.before_use();
    until("told", || count(&away) == 1);
    settled(&client);
    assert_eq!(
        models_asked(&stub),
        before + 2,
        "the look's ask answered for the dictation"
    );
}

/// The link tells when it reaches the server again after it found it
/// away, and when a dictation's ask finds it answering; not while the
/// server just answers alike to a look.
#[test]
fn the_link_tells_when_it_reaches_the_server_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (_, back) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    assert_eq!(count(&back), 0);
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let took = pass_until(&client, &clock, "connected again", HOUR, || {
        connected(&client)
    });
    assert_eq!(took, RETRY_FIRST, "at the first retry");
    until("told that it is back", || count(&back) == 1);

    // A dictation's ask that finds it answering tells too.
    pass(&client, &clock, FRESH_FOR_USE + Duration::from_secs(1));
    let before = models_asked(&stub);
    client.before_use();
    until("the start asked", || models_asked(&stub) > before);
    until("told again", || count(&back) == 2);

    // A look whose ask finds it answering as before tells nothing.
    pass(&client, &clock, MINUTE);
    let before = models_asked(&stub);
    client.look(true);
    until("the look asked", || models_asked(&stub) > before);
    settled(&client);
    assert_eq!(count(&back), 2, "a look that finds it as before");
}

/// A piece that didn't reach the server, while the link still had it
/// connected, has the link ask: the link learns that the server is away
/// (and, once it is back, tells so) without another reason.
#[test]
fn a_piece_that_did_not_reach_the_server_has_the_link_ask() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    // A port nobody listens on.
    let address = format!("{}/v1", danywhere_core::test_ports::refused_url());
    let target = SharplightTarget::from_settings(&address, KEY);
    keep_offer_in(
        &file,
        target.as_ref().unwrap(),
        &[("parakeet-ultra", Some("task"))],
    );
    let (client, _clock) = link(Rhythm::APP, &file, target);
    until("kept", || connected(&client));

    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    let ran = runs.run(&[0.0; 1600], &RunRequest::default(), LIMIT);
    assert!(
        matches!(ran, Err(RunError::Unreachable { sent: false, .. })),
        "{ran:?}"
    );
    until_within(
        "the link asked and found it away",
        super::tests::REFUSED_WITHIN,
        || down_why(&client) == Some(ServerDown::Unreachable),
    );
}

// --- what an ask has to take -------------------------------------------------

/// A token's renewal slower than an ask may take: the ask ends in its time
/// and finds the server unreachable, and the renewal goes on to its end all
/// the same, since a provider that hands out a new refresh token with each
/// renewal has taken the old one back by then.
#[test]
fn an_ask_ends_in_its_time_and_lets_a_tokens_renewal_finish() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    keep_offer(&file, signed(&stub, &source));
    let limit = Duration::from_millis(200);
    let rhythm = Rhythm {
        models_limit: limit,
        ..Rhythm::APP
    };
    let (client, _clock) = link(rhythm, &file, signed(&stub, &source));
    until("connected from the kept offer", || connected(&client));
    let given = source.tokens_given();
    // Until the test lets it end.
    source.take(Duration::from_secs(3600));

    // The ask's limit runs on the computer's clock: it is the time the
    // server takes, not the rhythm's. The ask ended while the renewal is
    // still under way.
    client.before_use();
    until("the ask ended in its time", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    assert_eq!(source.tokens_given(), given, "the renewal is under way");
    source.take(Duration::ZERO);
    until("the renewal finished", || {
        source.tokens_given() == given + 1
    });
}

/// A server whose first connection answers the model list and the map, stays
/// open and ends at the next request without an answer, as a connection does
/// that died while the computer slept. Every later connection answers. It
/// keeps its connections open, which `llm_test_server::http_server` doesn't,
/// but keeps that server's rules: only a connection whose request lies below
/// the server's own path counts and is answered, so another test's stray
/// request is neither its first connection nor answered, and each connection
/// is read on a thread of its own with a time limit.
fn server_whose_first_connection_dies() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let path = format!(
        "/test-server-{}-dies-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let base = format!("http://{}{path}/v1", listener.local_addr().unwrap());
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let counted = Arc::clone(&counted);
            let path = path.clone();
            std::thread::spawn(move || {
                if stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(60)))
                    .is_err()
                {
                    return;
                }
                let mut first = None;
                let mut answered = 0;
                let mut head = Vec::new();
                let mut buffer = [0u8; 4096];
                while let Ok(read) = stream.read(&mut buffer) {
                    if read == 0 {
                        return;
                    }
                    head.extend_from_slice(&buffer[..read]);
                    if !head.windows(4).any(|window| window == b"\r\n\r\n") {
                        continue;
                    }
                    let line = String::from_utf8_lossy(&head)
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    let target = line.split(' ').nth(1).unwrap_or_default();
                    if !target.starts_with(&format!("{path}/")) {
                        return;
                    }
                    let first =
                        *first.get_or_insert_with(|| counted.fetch_add(1, Ordering::SeqCst) == 0);
                    if first && answered == 2 {
                        return;
                    }
                    let body = if line.starts_with(&format!("GET {path}/v1/models")) {
                        MODELS
                    } else {
                        MAP
                    };
                    head.clear();
                    answered += 1;
                    let answer = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    if stream.write_all(answer.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (base, connections)
}

/// A connection the link kept open died meanwhile: the ask before a
/// dictation goes out once more on a new one, and nobody hears that the
/// server isn't reached.
#[test]
fn an_ask_on_a_connection_that_died_goes_out_once_more_on_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let (base, connections) = server_whose_first_connection_dies();
    let rhythm = Rhythm {
        fresh_for_use: Duration::ZERO,
        ..Rhythm::APP
    };
    let (client, _clock) = link(
        rhythm,
        &offer_file(&dir),
        SharplightTarget::from_settings(&base, KEY),
    );
    until("connected", || connected(&client));
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    let (away, _back) = told_of(&client);

    client.before_use();
    until("asked on a new connection", || {
        connections.load(Ordering::SeqCst) == 2
    });
    settled(&client);

    assert!(connected(&client));
    assert_eq!(count(&away), 0, "nobody hears of it");
}

/// A person signs in again right after the sign-in ended: the same person
/// at the same server is the same target, and is asked at once all the same,
/// since nothing asks by itself after an ended sign-in.
#[test]
fn a_person_who_signs_in_again_is_asked_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    keep_offer(&file, signed(&stub, &source));
    let (client, clock) = link(Rhythm::APP, &file, signed(&stub, &source));
    until("connected from the kept offer", || connected(&client));
    source.fail_with(Some(BearerFault::Expired));
    client.before_use();
    until("the sign-in has ended", || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });

    source.fail_with(None);
    client.set_target(signed(&stub, &source));

    let took = pass_until(&client, &clock, "asked with the new sign-in", HOUR, || {
        connected(&client)
    });
    assert_eq!(took, Duration::ZERO, "at once");
}

// --- a failure nothing asks about any more -----------------------------------

/// Ten minutes after a dictation found the server away, with no answer
/// since, the link is where it is after the app's start: connected with the
/// offer it kept, without a request. Whoever holds a model because of that
/// failure hears that the server counts again.
#[test]
fn a_failure_is_forgotten_ten_minutes_after_the_dictation_it_met() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS_WITH_KINDS)]);
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let offer = client.offer();
    let (away, back) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    let took = pass_until(&client, &clock, "forgotten", 5 * HOUR, || {
        client.last_down().is_none()
    });
    assert_eq!(took, RETRY_AFTER_USE, "once the ten minutes are over");
    let asked = requests(&stub);

    assert!(connected(&client));
    assert_eq!(client.offer(), offer, "what the server offered before");
    let state = client.settings_state();
    assert!(state.speech_models.expect("a map").from_server);
    until("told once that the server counts again", || {
        count(&back) == 1
    });
    assert_eq!(count(&away), 1, "only the dictation's own ask");
    pass(&client, &clock, 5 * HOUR);
    assert_eq!(requests(&stub), asked, "nothing asked for it");
    assert_eq!(count(&back), 1);
}

/// While somebody looks at the page Server, nothing is taken for granted:
/// the failure stays as long as the server doesn't answer.
#[test]
fn a_failure_is_not_forgotten_while_somebody_looks() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let (client, clock) = link(Rhythm::APP, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || down_why(&client).is_some());
    let end = clock.now() + 3 * RETRY_AFTER_USE;
    while clock.now() < end {
        client.look(true);
        pass(&client, &clock, PAGE_EVERY);
        assert_eq!(
            client.last_down(),
            Some(ServerDown::Unreachable),
            "after {:?}",
            end.saturating_duration_since(clock.now())
        );
    }
}
