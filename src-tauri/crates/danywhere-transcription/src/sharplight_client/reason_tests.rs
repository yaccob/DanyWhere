//! The link asks a Sharplight server only with a reason, since the server
//! keeps a line of each request: a known offer is kept for its target, also
//! across a start, and with it the link asks only when a dictation starts,
//! somebody looks, or the target changes; without one it asks by itself
//! until the server answers.

use super::stub::{Answer, Stub};
use super::tests::{
    connected, file_of, gemma_offer, models_asked, until, until_within, FakeSignIn, KEY, LIMIT,
    MAP, MAP_PATH, MODELS, MODELS_WITH_KINDS,
};
use super::*;
use danywhere_core::speech_server::{ServerDown, ServerLink};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The app's rhythm `factor` times faster.
fn app_rhythm(factor: u32) -> Rhythm {
    Rhythm::APP.faster(factor)
}

/// Where a test keeps the link's offer.
fn offer_file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("sharplight-offer.json")
}

/// A link in `rhythm`, keeping its offer in `file`, set to `target`.
fn link(rhythm: Rhythm, file: &Path, target: Option<SharplightTarget>) -> SharplightClient {
    let client = SharplightClient::start_keeping_with(rhythm, file);
    client.set_target(target);
    client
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
/// then lets it go: the offer the next link finds there.
fn keep_offer(file: &Path, target: Option<SharplightTarget>) {
    let first = link(app_rhythm(1000), file, target);
    until("the first link reaches the server", || connected(&first));
    drop(first);
    // Its task sees that nobody holds the link any more.
    std::thread::sleep(Duration::from_millis(50));
}

fn down_why(client: &SharplightClient) -> Option<ServerDown> {
    client.down()
}

// --- a known offer -----------------------------------------------------------

/// With a known offer, nobody dictating and nobody looking, the link asks
/// nothing: in the app's rhythm, ten thousand times faster, 1.5 s are more
/// than four hours.
#[test]
fn a_link_with_a_known_offer_that_nobody_uses_asks_nothing_for_hours() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    keep_offer(&file, keyed(&stub, KEY));
    let before = requests(&stub);

    let client = link(app_rhythm(10_000), &file, keyed(&stub, KEY));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(connected(&client));
    assert_eq!(
        requests(&stub),
        before,
        "no model list and no map in hours of the app's time"
    );

    // A sign-in asks for no token either.
    let signed_stub = Stub::start();
    signed_stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    let signed_file = dir.path().join("signed.json");
    keep_offer(&signed_file, signed(&signed_stub, &source));
    let (tokens, before) = (source.tokens_asked(), requests(&signed_stub));
    let client = link(
        app_rhythm(10_000),
        &signed_file,
        signed(&signed_stub, &source),
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert!(connected(&client));
    assert_eq!(source.tokens_asked(), tokens, "no token asked for");
    assert_eq!(requests(&signed_stub), before);
}

/// A link started with a kept offer has it at once, with all it holds (the
/// speech models, the live one, the post-processing and the map), without a
/// request; a dictation's start then asks the model list once.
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

    // The map counts as read a moment ago for the app's five minutes, not
    // for a thousandth of them, which a machine that wakes a sleep late
    // passes before the dictation's start.
    let rhythm = Rhythm {
        map_every: MAP_EVERY,
        ..app_rhythm(1000)
    };
    let client = link(rhythm, &file, keyed(&stub, KEY));
    until_within(
        "connected from the kept offer",
        Duration::from_millis(100),
        || connected(&client),
    );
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
    assert_eq!(models_asked(&stub), before, "nothing asked");
    assert_eq!(maps_asked(&stub), maps, "nothing asked");

    client.before_use();
    until("asked before the dictation", || {
        models_asked(&stub) == before + 1
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(models_asked(&stub), before + 1, "exactly one request");
    assert_eq!(maps_asked(&stub), maps, "the map was read a moment ago");
    assert!(connected(&client));
}

// --- without a known offer ---------------------------------------------------

/// Without a kept offer the link asks at once, again after failures, and
/// not any more once the server answered: a thousand times faster, 1.5 s
/// are 25 minutes.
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
    let client = link(app_rhythm(1000), &offer_file(&dir), keyed(&stub, KEY));
    until("connected after two failures", || connected(&client));
    assert_eq!(models_asked(&stub), 3);
    std::thread::sleep(Duration::from_millis(1500));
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

    let client = link(app_rhythm(1000), &file, signed(&stub, &source));
    until("asked three times", || source.tokens_asked() >= 3);
    drop(client);
    std::thread::sleep(Duration::from_millis(50));

    // A link started anew asks by itself as well.
    let asked = source.tokens_asked();
    let client = link(app_rhythm(1000), &file, signed(&stub, &source));
    until("the new link asks again and again", || {
        source.tokens_asked() >= asked + 3
    });

    source.fail_with(None);
    until("let in", || connected(&client));
    let (tokens, lists) = (source.tokens_asked(), models_asked(&stub));
    std::thread::sleep(Duration::from_millis(1000));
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

    let client = link(app_rhythm(1000), &file, signed(&stub, &source));
    until_within(
        "connected from the kept offer",
        Duration::from_millis(100),
        || connected(&client),
    );
    assert_eq!(
        source.tokens_asked(),
        kept_with,
        "the kept offer asks nothing"
    );
    source.fail_with(Some(BearerFault::NotUnlocked));
    let asked = source.tokens_asked();
    client.before_use();
    until("the link keeps asking by itself", || {
        source.tokens_asked() >= asked + 3
    });
    drop(client);
    std::thread::sleep(Duration::from_millis(50));

    // Nothing is known after a start either: it is asked at once.
    let started = Instant::now();
    let client = link(app_rhythm(1000), &file, signed(&stub, &source));
    let asked = source.tokens_asked();
    until("asked at once", || source.tokens_asked() > asked);
    assert!(started.elapsed() < Duration::from_millis(500));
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
    let client = link(
        app_rhythm(1000),
        &dir.path().join("ended.json"),
        signed(&stub, &source),
    );
    until("asked", || source.tokens_asked() >= 1);
    std::thread::sleep(Duration::from_millis(1500));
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
    let client = link(
        app_rhythm(1000),
        &dir.path().join("refused.json"),
        keyed(&refusing, KEY),
    );
    until("refused", || down_why(&client).is_some());
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        models_asked(&refusing),
        1,
        "a refused key asks nothing more"
    );
}

// --- whose offer it is -------------------------------------------------------

/// A link that may not use the kept offer: it isn't connected until the
/// server, which takes its time, answered.
fn not_kept(client: &SharplightClient) {
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !connected(client),
        "a kept offer was used: {:?}",
        client.state()
    );
}

#[test]
fn a_kept_offer_is_only_for_its_address_its_key_and_its_person() {
    let dir = tempfile::tempdir().unwrap();
    // A file of its own for each case: a link let go finishes its ask.
    let case = |name: &str| dir.path().join(format!("{name}.json"));
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(200, MODELS).after(Duration::from_millis(400))],
    );
    let other = Stub::start();
    other.answer(
        "/v1/models",
        vec![Answer::json(200, MODELS).after(Duration::from_millis(400))],
    );
    let person = FakeSignIn::new("google:sub-1");

    // The offer is kept, and used.
    let file = case("kept");
    keep_offer(&file, keyed(&stub, KEY));
    let client = link(app_rhythm(1000), &file, keyed(&stub, KEY));
    until_within("kept", Duration::from_millis(100), || connected(&client));

    // Another address.
    let file = case("address");
    keep_offer(&file, keyed(&stub, KEY));
    not_kept(&link(app_rhythm(1000), &file, keyed(&other, KEY)));
    // Another key.
    let file = case("key");
    keep_offer(&file, keyed(&stub, KEY));
    not_kept(&link(app_rhythm(1000), &file, keyed(&stub, "sl_other_key")));
    // Another person.
    let file = case("person");
    keep_offer(&file, signed(&stub, &person));
    not_kept(&link(
        app_rhythm(1000),
        &file,
        signed(&stub, &FakeSignIn::new("google:sub-2")),
    ));

    // Signed out: the link asks with nothing, and the offer is gone, also
    // for the person signing in again.
    let file = case("signed-out");
    keep_offer(&file, signed(&stub, &person));
    let client = link(app_rhythm(1000), &file, signed(&stub, &person));
    until_within("kept", Duration::from_millis(100), || connected(&client));
    client.set_target(keyed(&stub, ""));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!file.exists(), "signing out removes the kept offer");
    not_kept(&link(app_rhythm(1000), &file, signed(&stub, &person)));

    // A damaged file, and one of a version this app doesn't know.
    let file = case("damaged");
    keep_offer(&file, keyed(&stub, KEY));
    let kept = std::fs::read_to_string(&file).expect("the kept offer");
    std::fs::write(&file, &kept[..kept.len() / 2]).unwrap();
    not_kept(&link(app_rhythm(1000), &file, keyed(&stub, KEY)));
    let file = case("version");
    keep_offer(&file, keyed(&stub, KEY));
    let mut kept: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    kept["version"] = serde_json::json!(99);
    std::fs::write(&file, kept.to_string()).unwrap();
    not_kept(&link(app_rhythm(1000), &file, keyed(&stub, KEY)));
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

/// Looks every `every` for `long`, in front, paced by the clock and not
/// by sleeping: a machine that runs its jobs in the background may wake a
/// sleep of 15 ms after 200 (the Mac of `test-on` does), and each look
/// would then outlast the rhythm's look span and begin anew.
fn look_for(client: &SharplightClient, every: Duration, long: Duration) {
    let end = Instant::now() + long;
    let mut next = Instant::now();
    while Instant::now() < end {
        if Instant::now() >= next {
            client.look(true);
            next += every;
        }
        std::thread::yield_now();
    }
}

/// A page that stays open asks once; opened again after a pause, it asks
/// again; while the server is down, it retries in the retry rhythm. Two
/// hundred times faster: the page's 3 s are 15 ms, the gap 50 ms, a look
/// ends after 75 ms, and the retries come after 25, 50, 100, … ms.
#[test]
fn looking_asks_once_per_look_and_retries_only_while_the_server_is_down() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let rhythm = app_rhythm(200);
    let client = link(rhythm, &file, keyed(&stub, KEY));
    until("connected", || connected(&client));
    let before = models_asked(&stub);
    let every = Duration::from_millis(15);

    // Ten minutes of the app's time on the page.
    look_for(&client, every, Duration::from_millis(3000));
    assert_eq!(models_asked(&stub), before + 1, "one look, one ask");

    // A window in the background looks at nothing.
    std::thread::sleep(Duration::from_millis(300));
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        client.look(false);
        std::thread::sleep(every);
    }
    assert_eq!(models_asked(&stub), before + 1);

    // Back in front after a pause: one more, and only one while the page
    // stays in front.
    look_for(&client, every, Duration::from_millis(500));
    assert_eq!(models_asked(&stub), before + 2);

    // The server is gone: while the page shows it, the link retries.
    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    std::thread::sleep(Duration::from_millis(300));
    let down_from = models_asked(&stub);
    look_for(&client, every, Duration::from_millis(3000));
    let retries = models_asked(&stub) - down_from;
    assert!(
        (5..=9).contains(&retries),
        "asked {retries} times; after 0, 25, 75, 175, 375, 775 and 1575 ms are 7"
    );
    // Nobody looks: nothing more.
    let stopped = models_asked(&stub);
    std::thread::sleep(Duration::from_millis(1000));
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
    // The asks that follow a failed start come later than this test ends:
    // they would keep the failure fresh.
    let rhythm = Rhythm {
        fresh_for_use: Duration::from_millis(300),
        retry_first: Duration::from_secs(60),
        retry_max: Duration::from_secs(60),
        after_use: Duration::from_secs(600),
        ..app_rhythm(1000)
    };
    let client = link(rhythm, &file, keyed(&stub, KEY));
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

    // A start once it is old: set aside until the link asked again.
    std::thread::sleep(Duration::from_millis(400));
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
    std::thread::sleep(Duration::from_millis(400));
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
/// request: at the start, over a kept offer, and while the link runs.
#[test]
fn a_sign_in_that_has_run_its_time_is_ended_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    keep_offer(&file, signed(&stub, &source));

    // While the link runs: within the check's time (an hour, here 360 ms).
    let rhythm = app_rhythm(10_000);
    let client = link(rhythm, &file, signed(&stub, &source));
    until_within("kept", Duration::from_millis(100), || connected(&client));
    let (tokens, before) = (source.tokens_asked(), requests(&stub));
    source.run_out();
    until("ended", || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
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
    let client = link(rhythm, &other_file, signed(&stub, &fresh));
    until_within("ended at once", Duration::from_millis(200), || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
    std::thread::sleep(Duration::from_millis(300));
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

    let client = SharplightClient::start_keeping_with(app_rhythm(1000), &file);
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // The follower subscribes now and runs only once the link is connected.
    let follows = {
        let told = Arc::clone(&told);
        client.follow_states(move || {
            told.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
    };
    client.set_target(keyed(&stub, KEY));
    until_within(
        "connected from the kept offer",
        Duration::from_millis(100),
        || connected(&client),
    );
    danywhere_core::runtime::spawn(follows);
    until_within("told of the connection", Duration::from_millis(500), || {
        told.load(std::sync::atomic::Ordering::SeqCst) == 1
    });

    // The same through `when_state_changes`, as the app's start does it.
    let other = SharplightClient::start_keeping_with(app_rhythm(1000), &file);
    let follower = follower_of(&other);
    other.set_target(keyed(&stub, KEY));
    until_within("told at the start", Duration::from_millis(500), || {
        follower.load(std::sync::atomic::Ordering::SeqCst) == 1
    });

    // A state that stays tells nothing.
    client.before_use();
    other.before_use();
    std::thread::sleep(Duration::from_millis(300));
    assert!(connected(&client) && connected(&other));
    assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(follower.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// While somebody looks in front and the server doesn't let the person in
/// yet, the link asks at least once a minute; without a look it keeps the
/// retry rhythm. Two hundred times faster: a minute is 300 ms, the retry
/// rhythm's five minutes 1500 ms, the page's 3 s 15 ms.
#[test]
fn looking_while_not_unlocked_asks_at_least_once_a_minute() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    source.fail_with(Some(BearerFault::NotUnlocked));
    let client = link(app_rhythm(200), &file, signed(&stub, &source));

    // Nobody looks until the retry rhythm reached its longest wait
    // (25 + 50 + … + 800 ms).
    std::thread::sleep(Duration::from_millis(2000));
    let from = source.tokens_asked();
    look_for(
        &client,
        Duration::from_millis(15),
        Duration::from_millis(3000),
    );
    let looked = source.tokens_asked() - from;
    assert!(
        (7..=12).contains(&looked),
        "asked {looked} times in 3 s of looking; every 300 ms are 10"
    );

    // Nobody looks: the retry rhythm again.
    let from = source.tokens_asked();
    std::thread::sleep(Duration::from_millis(3000));
    let alone = source.tokens_asked() - from;
    assert!(alone <= 3, "asked {alone} times in 3 s without a look");
    assert!(!connected(&client));
}

// --- a dictation that didn't reach the server --------------------------------

/// The app's rhythm a thousand times faster: ten minutes are 600 ms, the
/// retry rhythm's waits 5 to 300 ms.
fn after_use_rhythm() -> Rhythm {
    app_rhythm(1000)
}

/// A server a dictation's start didn't reach is asked again by itself, in
/// the retry rhythm, until it answers; then the link falls silent.
#[test]
fn after_a_dictation_found_the_server_away_the_link_asks_until_it_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = offer_file(&dir);
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    keep_offer(&file, keyed(&stub, KEY));
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    // A few minutes of the app's time later the server is back.
    std::thread::sleep(Duration::from_millis(150));
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    until_within(
        "connected again without another reason",
        Duration::from_millis(600),
        || connected(&client),
    );

    let asked = models_asked(&stub);
    std::thread::sleep(Duration::from_millis(1500));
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
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let before = models_asked(&stub);

    stub.answer("/v1/models", vec![Answer::json(429, "{}")]);
    client.before_use();
    // Ten minutes and some room.
    std::thread::sleep(Duration::from_millis(900));
    let within = models_asked(&stub) - before;
    assert!(
        (4..=9).contains(&within),
        "asked {within} times in ten minutes; after 0, 5, 15, 35, 75, 155 and 315 ms are 7"
    );
    let stopped = models_asked(&stub);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(models_asked(&stub), stopped, "silent after ten minutes");
    assert_eq!(client.last_down(), None, "as after the app's start");
    assert!(connected(&client));

    // A later dictation: ten minutes anew.
    client.before_use();
    until("busy again", || down_why(&client) == Some(ServerDown::Busy));
    std::thread::sleep(Duration::from_millis(1000));
    let again = models_asked(&stub) - stopped;
    assert!(
        (4..=9).contains(&again),
        "asked {again} times after the next start, as after the first"
    );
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
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let before = models_asked(&stub);
    client.look(true);
    until("down", || down_why(&client).is_some());
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(models_asked(&stub), before + 1, "one look, one ask");
    assert_eq!(client.last_down(), None, "its failure is forgotten too");

    stub.answer("/v1/models", vec![Answer::json(401, "{}")]);
    client.before_use();
    until("refused", || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });
    std::thread::sleep(Duration::from_millis(1000));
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
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (away, _) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let before = models_asked(&stub);
    client.look(true);
    until("the look found it down", || {
        models_asked(&stub) > before && down_why(&client) == Some(ServerDown::Unreachable)
    });
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count(&away), 0, "a look tells nothing");

    // Older than `fresh_for_use` (30 ms here): the dictation's start asks.
    let before = models_asked(&stub);
    client.before_use();
    until("the start asked", || models_asked(&stub) > before);
    until("told once", || count(&away) == 1);
    // The ten minutes' asks (600 ms here) find it away too, and tell
    // nothing.
    let asked = models_asked(&stub);
    std::thread::sleep(Duration::from_millis(800));
    assert!(models_asked(&stub) >= asked + 2, "the link went on asking");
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
    // An ask counts as fresh for a dictation for two seconds here, so the
    // dictation's start below asks nothing of its own.
    let rhythm = Rhythm {
        fresh_for_use: Duration::from_secs(2),
        ..after_use_rhythm()
    };
    let client = link(rhythm, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (away, _) = told_of(&client);
    let before = models_asked(&stub);
    client.look(true);
    until("a look asked", || models_asked(&stub) > before);
    // Past the look's span (15 ms here): the next look is a new one.
    std::thread::sleep(Duration::from_millis(100));

    // Every ask takes half a second to fail.
    let slow = Duration::from_millis(500);
    stub.answer("/v1/models", vec![Answer::json(502, "{}").after(slow)]);
    client.look(true);
    // The look's ask is under way.
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    client.before_use();
    until_within("told", Duration::from_secs(2), || count(&away) == 1);
    // The look's ask ends 400 ms after the start, which asks nothing of
    // its own: the last ask is fresh.
    assert!(
        started.elapsed() < Duration::from_millis(800),
        "told after {:?}: the look's ask answered for the dictation",
        started.elapsed()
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
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let (_, back) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    assert_eq!(count(&back), 0);
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    until_within("connected again", Duration::from_millis(600), || {
        connected(&client)
    });
    until("told that it is back", || count(&back) == 1);

    // A dictation's ask that finds it answering tells too.
    std::thread::sleep(Duration::from_millis(100));
    let before = models_asked(&stub);
    client.before_use();
    until("the start asked", || models_asked(&stub) > before);
    until("told again", || count(&back) == 2);

    // A look whose ask finds it answering as before tells nothing.
    std::thread::sleep(Duration::from_millis(100));
    let before = models_asked(&stub);
    client.look(true);
    until("the look asked", || models_asked(&stub) > before);
    std::thread::sleep(Duration::from_millis(100));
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
    let client = link(after_use_rhythm(), &file, target);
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
    let client = link(rhythm, &file, signed(&stub, &source));
    until("connected from the kept offer", || connected(&client));
    let given = source.tokens_given();
    source.take(limit * 4);

    client.before_use();
    until_within("the ask ended in its time", limit * 3, || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    assert_eq!(source.tokens_given(), given, "the renewal is under way");
    until_within("the renewal finished", limit * 8, || {
        source.tokens_given() == given + 1
    });
}

/// A server whose first connection answers the model list and the map, stays
/// open and ends at the next request without an answer, as a connection does
/// that died while the computer slept. Every later connection answers.
fn server_whose_first_connection_dies() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let first = counted.fetch_add(1, Ordering::SeqCst) == 0;
            std::thread::spawn(move || {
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
                    if first && answered == 2 {
                        return;
                    }
                    let body = if head.starts_with(b"GET /v1/models") {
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
    let client = link(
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
    std::thread::sleep(Duration::from_millis(200));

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
    let client = link(Rhythm::APP, &file, signed(&stub, &source));
    until("connected from the kept offer", || connected(&client));
    source.fail_with(Some(BearerFault::Expired));
    client.before_use();
    until("the sign-in has ended", || {
        down_why(&client) == Some(ServerDown::Unauthorized)
    });

    source.fail_with(None);
    client.set_target(signed(&stub, &source));

    until_within("asked with the new sign-in", Duration::from_secs(2), || {
        connected(&client)
    });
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
    let client = link(after_use_rhythm(), &file, keyed(&stub, KEY));
    until("kept", || connected(&client));
    let offer = client.offer();
    let (away, back) = told_of(&client);

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let used = Instant::now();
    client.before_use();
    until("down", || {
        down_why(&client) == Some(ServerDown::Unreachable)
    });
    until("forgotten", || client.last_down().is_none());
    assert!(
        used.elapsed() >= Duration::from_millis(600),
        "not before the ten minutes are over: {:?}",
        used.elapsed()
    );
    let asked = requests(&stub);

    assert!(connected(&client));
    assert_eq!(client.offer(), offer, "what the server offered before");
    let state = client.settings_state();
    assert!(state.speech_models.expect("a map").from_server);
    until("told once that the server counts again", || {
        count(&back) == 1
    });
    assert_eq!(count(&away), 1, "only the dictation's own ask");
    std::thread::sleep(Duration::from_millis(500));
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
    // A look spans longer here than a busy machine may take between two.
    let rhythm = Rhythm {
        look_span: Duration::from_millis(400),
        ..after_use_rhythm()
    };
    let client = link(rhythm, &file, keyed(&stub, KEY));
    until("kept", || connected(&client));

    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    client.before_use();
    until("down", || down_why(&client).is_some());
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1800) {
        client.look(true);
        assert_eq!(
            client.last_down(),
            Some(ServerDown::Unreachable),
            "after {:?}",
            started.elapsed()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
