//! Two ways lead into one state, one with a recording and one without (user,
//! 2026-12-30: "ich würde erwarten, dass ich vom Zustand 74 aus einen Übergang
//! schaffen kann, der die Textaufnahme wieder beendet"): what a key does there
//! follows the way taken, from the box a person adds to the text.

use super::workflow_states::{
    doing, drawn_on_the_page, ending, everywhere, exit, exits, factory, known, spoken_end, Desk,
    REST_, SWITCH, TWO, WORK,
};
use crate::append_text::KeyPlatform;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{Action, Exit, On, REST};

/// The state both ways lead into.
const BOTH: Target = Target::New(2);
/// Where F8 is down.
const DOWN: Target = Target::New(3);
/// The recording the space bar begins as it goes up.
const LATER: Target = Target::New(4);
/// Where the key of an end is down.
const OVER: Target = Target::New(5);
/// Where the key that leads back to rest is.
const HOME: Target = Target::New(6);

const END: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];

/// F8 let go of `begins` a recording and leads to the state the space bar
/// leads to without one, which begins its own as it goes up, for F7 to end.
fn two_ways(settings: &AppSettings, begins: Action, platform: KeyPlatform) -> AppSettings {
    let edits = vec![
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, HOME),
        exit(HOME, On::Release, SWITCH, REST_),
        exit(TWO, On::Press, "f8", DOWN),
        doing(exit(DOWN, On::Release, "f8", BOTH), &[begins]),
        exit(TWO, On::Press, "space", BOTH),
        doing(
            exit(BOTH, On::Release, "space", LATER),
            &[Action::StartRecording],
        ),
        doing(exit(LATER, On::Press, "f7", OVER), &END),
        exit(OVER, On::Release, "f7", TWO),
    ];
    drawn_on_the_page(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// The state `on` of `keys` leads to.
fn led_to(settings: &AppSettings, platform: KeyPlatform, on: On, keys: &str) -> u32 {
    let there = |exit: &Exit| exit.on == on && exit.keys.as_deref() == Some(keys);
    let mut all = exits(settings, platform).into_iter();
    all.find(|exit| there(exit) && exit.from != REST)
        .unwrap()
        .to
}

/// F6 ends the recording F8 began, by the box `ends` makes of the state it
/// leaves and the one it leads to; with the space bar down it is the app's in
/// front, and what that begins ends as before. Not on Linux, which registers no
/// key a recording alone has.
fn plays(begins: Action, begun: &str, ends: impl Fn(&AppSettings, KeyPlatform) -> EndOf) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None || platform == KeyPlatform::Linux {
            return;
        }
        let settings = two_ways(&factory(platform, library), begins.clone(), platform);
        let both = Target::Circle(led_to(&settings, platform, On::Press, "space"));
        let two = Target::Circle(led_to(&settings, platform, On::Release, "f7"));
        let edits = vec![
            ends(&settings, platform)(both, OVER),
            exit(OVER, On::Release, "f6", two),
        ];
        let settings = drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, edits, platform);

        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        for _ in 0..2 {
            desk.did();
            desk.tap("f8");
            assert!(desk.records(), "{name}: F8 begins one");
            desk.until(desk.now + 1_000);
            desk.tap("f6");
            assert!(!desk.records(), "{name}: F6 ends it");
            let did = desk.did();
            assert_eq!(did[0], begun, "{name}");
            assert!(did[1].starts_with("stop_recording"), "{name}: {did:?}");
            assert_eq!(did.len(), 2, "{name}: {did:?}");
            desk.finish();
            desk.until(desk.now + 1_000);
            assert_eq!(desk.circle(), two, "{name}: back");

            // Cancelled, nothing is recorded there any more, here and in
            // another profile.
            desk.tap("f8");
            desk.escape();
            assert!(!desk.records(), "{name}: cancelled");
            assert_eq!(desk.circle(), two, "{name}: where it began");
            desk.profile(Some(WORK));
            desk.profile(None);
            desk.did();
            desk.reached();
            desk.tap("f7");
            assert_eq!(desk.reached(), ["f7"], "{name}: ends nothing");
            assert_eq!(desk.did(), [""; 0], "{name}: nothing to end");
            assert_eq!(desk.circle(), two, "{name}: still there");

            desk.did();
            desk.reached();
            desk.press("space");
            desk.tap("f6");
            assert_eq!(desk.reached(), ["f6"], "{name}: the app's in front");
            assert_eq!(desk.did(), [""; 0], "{name}: nothing to end");
            desk.release("space");
            assert!(desk.records(), "{name}: the space bar begins one");
            desk.until(desk.now + 1_000);
            desk.tap("f7");
            assert!(!desk.records(), "{name}: F7 ends it");
            desk.finish();
            desk.until(desk.now + 1_000);
            assert_eq!(desk.circle(), two, "{name}: back again");
        }
    });
}

/// The box that ends, by the state it leaves and the one it leads to.
type EndOf = Box<dyn Fn(Target, Target) -> Edit>;

#[test]
fn a_box_added_where_only_one_way_records_ends_that_recording() {
    plays(Action::StartRecording, "start_recording", |_, _| {
        Box::new(|both, over| doing(exit(both, On::Press, "f6", over), &END))
    });
}

#[test]
fn a_box_added_where_only_one_way_records_an_instruction_ends_that_one() {
    plays(
        Action::StartInstruction,
        "start_instruction",
        |settings, platform| {
            let spoken = spoken_end(settings, platform).expect("an end of an instruction");
            Box::new(move |both, over| ending(both, "f6", over, &spoken))
        },
    );
}

/// The factory's keys go on as before beside such a state.
#[test]
fn an_ordinary_dictation_beside_such_a_state_goes_on_as_before() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let key = known(&settings, platform).key;
        let settings = two_ways(&settings, Action::StartRecording, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&key);
        assert!(desk.records(), "{name}");
        desk.until(desk.now + 1_000);
        desk.tap(&key);
        assert!(!desk.records(), "{name}");
        let did = desk.did();
        assert_eq!(did[0], "start_recording", "{name}");
        assert!(did[1].starts_with("stop_recording"), "{name}: {did:?}");
    });
}
