//! A dictation's end is one of the profile it ends in, whichever profile its
//! key went down in: from the keyboard to what the end does with the text, the
//! way the app goes (`actions::stop_transcription`). The profile changes while
//! a start waits, and in the middle of a dictation.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

use super::*;
use crate::app_profiles::{settle_at_end, CurrentDictation, DictationProfile};
use crate::dictation_snapshot::{build_at_end, DictationSnapshot, SnapshotInputs};
use crate::settings::PostProcessMode;
use crate::workflow::{Followed, Origin, Workflow};

#[path = "workflow_end_own_tests.rs"]
mod own_ends;
#[path = "workflow_end_renamed_tests.rs"]
mod renamed;
#[path = "workflow_end_typed_tests.rs"]
mod typed;

const WORKS_APP: &str = "org.example.work";
const OTHER_APP: &str = "org.example.other";

/// A profile that follows the defaults' workflow and so holds no copy of it.
const FOLLOWS: &str = "follows";
const FOLLOWS_APP: &str = "org.example.follows";

/// What the profiles' hold keys and their end shortcuts say about
/// post-processing.
#[derive(Debug, Clone, Copy)]
struct Asks {
    hold: bool,
    end: bool,
}

impl Asks {
    /// The hold key says one thing and every other end the other, so an end
    /// looked up wrongly shows.
    fn only_by(hold: bool) -> Self {
        Self { hold, end: !hold }
    }

    fn set(self, values: &mut ProfileValues) {
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        values
            .hold_keys
            .iter_mut()
            .for_each(|key| key.post_processes = self.hold);
        values
            .end_keys
            .iter_mut()
            .for_each(|key| key.post_processes = self.end);
    }
}

/// The defaults and [`WORK`], in front while [`WORKS_APP`] is, each with the
/// lists `here` and `there` leave of the factory's keys.
fn two_profiles(
    library: KeyboardImplementation,
    here: impl FnOnce(&mut ProfileValues),
    there: impl FnOnce(&mut ProfileValues),
) -> AppSettings {
    two_profiles_on(KeyPlatform::current(), library, here, there)
}

/// [`two_profiles`] by the rules of `platform`.
fn two_profiles_on(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    here: impl FnOnce(&mut ProfileValues),
    there: impl FnOnce(&mut ProfileValues),
) -> AppSettings {
    let mut settings = factory(platform, library);
    settings.onboarding_completed = true;
    settings.profile_auto_by_app = true;
    settings.profiles.retain(|one| one.id != WORK);
    let mut values = ProfileValues::from_settings(&settings);
    here(&mut values);
    values.workflow = None;
    values.apply_to(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    stored::settle(&mut settings, platform, None);
    let mut work = crate::profiles::profile_for_test(&settings, WORK, "Work", there);
    work.apps = vec![WORKS_APP.to_string()];
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// The two with the same keys, [`WORK`] under ids of its own.
fn alike(library: KeyboardImplementation, here: Asks, there: Asks) -> AppSettings {
    two_profiles(
        library,
        |values| here.set(values),
        |values| {
            there.set(values);
            let starts = values.start_keys.iter_mut().map(|key| &mut key.id);
            for id in starts.chain(values.hold_keys.iter_mut().map(|key| &mut key.id)) {
                id.push_str("_there");
            }
        },
    )
}

fn values(settings: &AppSettings, layer: Option<&str>) -> ProfileValues {
    let id = layer.unwrap_or(DEFAULT_PROFILE_ID);
    crate::profiles::values_of(settings, id).expect("a profile")
}

/// What the end of the last recording at `desk` runs with: the dictation began
/// in the profile `began`, and `front` is the one of the application in front.
fn ends_with(desk: &Desk, began: Option<&str>, front: Option<&str>) -> DictationSnapshot {
    let app = desk.shared.app();
    let last = app.ended.last().cloned();
    let ended = last.unwrap_or_else(|| panic!("no recording ended: {:?}", app.did));
    let keys = app.ended_with.last().cloned().unwrap_or_default();
    ends_by(&app.settings, ended, [began, front], false, &keys)
}

/// The same for an end the run made by `keys`, after a `spoken` instruction or without.
fn ends_by(
    stored: &AppSettings,
    (end, ended, followed): Ended,
    [began, front]: [Option<&str>; 2],
    spoken: bool,
    keys: &str,
) -> DictationSnapshot {
    let current = CurrentDictation::default();
    current.set(began.map(|id| DictationProfile {
        id: id.to_string(),
        values: values(stored, began),
    }));
    let settled = settle_at_end(
        stored,
        &current,
        Some(match front {
            None => OTHER_APP,
            Some(FOLLOWS) => FOLLOWS_APP,
            Some(_) => WORKS_APP,
        }),
        &crate::surface::testing::RecordingSurface::default(),
        &|_| {},
        &end,
        keys,
    );
    build_at_end(
        SnapshotInputs {
            stored,
            own_profile: current.own(),
            end: &settled.end,
            binding_id: "start_key:start",
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        },
        ended,
        followed,
        spoken,
    )
}

/// How the run ended a recording: the end, the exit it took in its workflow, and
/// the workflow it was still in.
type Ended = (EndChoice, Option<(Followed, String)>, Option<Followed>);

/// With each library, whichever way the profile changes and whatever the hold
/// key's end says.
fn each_way(check: impl Fn(KeyboardImplementation, [Option<&str>; 2], bool, &str)) {
    for library in LIBRARIES {
        for ways in [[None, Some(WORK)], [Some(WORK), None]] {
            for asks in [false, true] {
                let name = format!("{}, {ways:?}, asks: {asks}", library_name(library));
                check(library, ways, asks, &name);
            }
        }
    }
}

fn is_the_hold_key_s(snapshot: &DictationSnapshot, front: Option<&str>, asks: bool, name: &str) {
    let hold = &values(&snapshot.settings, front).hold_keys[0].id;
    let expected = (
        front.unwrap_or(DEFAULT_PROFILE_ID),
        format!("hold:{hold}"),
        asks,
    );
    let (profile, end) = (snapshot.profile_id.as_str(), snapshot.end.id.clone());
    assert_eq!((profile, end, snapshot.post_process), expected, "{name}");
}

/// Held while the last dictation is worked on, and another profile in front
/// before the recording begins: the start that waits is that one's, and so is
/// its end, though the key went down in the other.
#[test]
fn a_start_that_waits_ends_as_the_profile_it_begins_in_says() {
    each_way(|library, [pressed_in, front], asks, name| {
        let (this, that) = (Asks::only_by(asks), Asks::only_by(!asks));
        let settings = match front {
            None => alike(library, this, that),
            Some(_) => alike(library, that, this),
        };
        let hold = settings.hold_keys[0].shortcut.clone();
        let mut desk = while_one_is_worked_on(&settings, KeyPlatform::current(), library);
        desk.profile(pressed_in);
        desk.press(&hold);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.finish();
        desk.release(&hold);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, front, front);
        is_the_hold_key_s(&snapshot, front, asks, name);
    });
}

/// The same workflow drawn in both, each with ids of its own: held in the one
/// and let go of in the other, the key ends as the other one's.
#[test]
fn a_key_held_into_a_profile_drawn_alike_ends_as_that_one_s() {
    each_way(|library, [began, front], asks, name| {
        let settings = alike(library, Asks::only_by(asks), Asks::only_by(asks));
        let platform = KeyPlatform::current();
        let mut desk = Desk::new(&settings, platform, library);
        let hold = settings.hold_keys[0].shortcut.clone();
        desk.profile(began);
        let here = desk.shared.app().kept();
        desk.press(&hold);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        let there = app::workflow_for(rules(), &keys_of(&settings, front), platform, library);
        assert!(here.made.workflow == there.made.workflow, "{name}: alike");
        desk.release(&hold);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        is_the_hold_key_s(&snapshot, front, asks, name);
    });
}

fn rules() -> bool {
    app::rules_decide()
}

fn keys_of(settings: &AppSettings, layer: Option<&str>) -> AppSettings {
    crate::app_profiles::with_values(settings, Some(&values(settings, layer)))
}

/// Tapped it runs on in the defaults, whose hold key of the same id is another
/// key: the profile in front, whose workflow is one of its own, is the only
/// one to say what letting go of it does.
#[test]
fn an_end_only_the_profile_in_front_has_does_what_is_drawn_there() {
    each_way(|library, [began, front], asks, name| {
        if began.is_some() {
            return;
        }
        let elsewhere = |values: &mut ProfileValues| {
            Asks::only_by(!asks).set(values);
            values.hold_keys.truncate(1);
            values.hold_keys[0].shortcut = "ctrl+f8".to_string();
        };
        let settings = two_profiles(library, elsewhere, |values| {
            Asks::only_by(asks).set(values);
            values.hold_keys[0].shortcut = values.start_keys[0].shortcut.clone();
        });
        let platform = KeyPlatform::current();
        let own = vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }];
        let settings = edited(&settings, WORK, own, platform);
        let key = settings.start_keys[0].shortcut.clone();
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(&key);
        desk.profile(front);
        desk.until(desk.now + 3 * HOLD_MS);
        desk.release(&key);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        is_the_hold_key_s(&snapshot, front, asks, name);
    });
}

/// The key of a dictation, and the one it lies on in another profile.
const HERE: &str = "ctrl+f9";
const ELSEWHERE: &str = "ctrl+f10";

/// What the end a person drew in a profile says.
const REWORKED: [Action; 6] = [
    Action::StopRecording,
    Action::Recognize,
    Action::PostProcess,
    Action::History,
    Action::Insert,
    Action::SendKey,
];

/// An end `on` the key `keys` out of `from`, like no other of the lists; one
/// that `asks` a language model presses ↩ after it.
fn drawn_end(from: Target, on: On, keys: &str, asks: bool) -> Edit {
    let mut edit = exit(from, on, keys, REST_);
    let Edit::AddExit { steps, .. } = &mut edit else {
        unreachable!()
    };
    let does = REWORKED.iter().filter(|action| {
        let only_reworked = matches!(action, Action::PostProcess | Action::SendKey);
        asks || !only_reworked
    });
    steps.extend(does.cloned().map(WorkflowStep::of));
    for step in steps
        .iter_mut()
        .filter(|step| step.action == Action::SendKey)
    {
        step.key = Some("return".to_string());
    }
    edit
}

/// The profiles `began` and `front`, each with the boxes `drawn` in it.
fn drawn_in_both(
    library: KeyboardImplementation,
    ways: [Option<&str>; 2],
    drawn: [Vec<Edit>; 2],
) -> AppSettings {
    drawn_in(asking_on_request(library), ways, drawn)
}

/// The two profiles, each asking a language model where that is said.
fn asking_on_request(library: KeyboardImplementation) -> AppSettings {
    let on_request = |values: &mut ProfileValues| {
        values.post_process_mode = PostProcessMode::WithInstructionKey;
    };
    two_profiles(library, on_request, on_request)
}

/// `settings` with the boxes `here` in the profile `began`, `there` in `front`.
fn drawn_in(settings: AppSettings, ways: [Option<&str>; 2], drawn: [Vec<Edit>; 2]) -> AppSettings {
    drawn_on(KeyPlatform::current(), settings, ways, drawn)
}

/// [`drawn_in`] by the rules of `platform`.
fn drawn_on(
    platform: KeyPlatform,
    mut settings: AppSettings,
    [began, front]: [Option<&str>; 2],
    [here, there]: [Vec<Edit>; 2],
) -> AppSettings {
    let mut drawn = [(began, here), (front, there)];
    // The defaults' last: a profile that follows them would get them as well.
    drawn.sort_by_key(|(layer, _)| layer.is_none());
    for (layer, edits) in drawn.into_iter().filter(|(_, edits)| !edits.is_empty()) {
        let layer = layer.unwrap_or(DEFAULT_PROFILE_ID);
        settings = edited(&settings, layer, edits, platform);
    }
    settings
}

/// `key` held records, and letting go of it is an end of its own.
fn held(key: &str, asks: bool) -> Vec<Edit> {
    let start = exit(REST_, On::Press, key, TWO);
    vec![
        doing(start, &[Action::StartRecording]),
        drawn_end(TWO, On::Release, key, asks),
    ]
}

/// `key` tapped records, and pressing it again is an end of its own.
fn tapped(key: &str, asks: bool) -> Vec<Edit> {
    let start = exit(REST_, On::Press, key, TWO);
    vec![
        doing(start, &[Action::StartRecording]),
        drawn_end(THREE, On::Press, key, asks),
        exit(TWO, On::Release, key, THREE),
    ]
}

/// The end of its own on `key` in `layer`.
fn own_end_on(settings: &AppSettings, layer: Option<&str>, key: &str) -> String {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let kept = app::workflow_for(rules(), &keys_of(settings, layer), platform, library);
    let mut exits = kept.made.workflow.exits.iter();
    let end = exits.find(|exit| {
        let origin = kept.made.origins.get(&exit.id);
        let own = matches!(origin, Some(Origin::Ends(EndChoice::OfBox(_))));
        own && exit.keys.as_deref() == Some(key)
    });
    end.unwrap_or_else(|| panic!("an end of its own on {key}"))
        .id
        .clone()
}

/// The profile it ends in, its end, whether a language model gets the text,
/// and whether a key is pressed after it.
fn does(snapshot: &DictationSnapshot) -> (&str, &str, bool, bool) {
    let mut carried = snapshot.carried.iter().flatten();
    let presses = carried.any(|step| step.action == Action::SendKey);
    let (profile, end) = (&snapshot.profile_id, &snapshot.end.id);
    (profile, end, snapshot.post_process, presses)
}

/// A profile and its copy, where the dictation lies on another key: the ends
/// have the same number, and are two. The key means nothing in the profile in
/// front, so letting go of it ends the recording, and nothing drawn at that end
/// counts: neither in the one it began in nor on the other key in front.
#[test]
fn an_end_drawn_on_another_key_in_a_copy_is_another_end() {
    is_another_end_in_front(false);
}

/// The same where the dictation's end lies on that other key as well: the one that
/// was held says which end it is, and in front none lies on it.
#[test]
fn an_end_on_several_keys_is_another_end_where_the_one_held_is_none_of_its_keys() {
    is_another_end_in_front(true);
}

/// [`HERE`] held into the other profile, whose end of that number lies on
/// [`ELSEWHERE`], the one it is held in on that one as well where `several`.
fn is_another_end_in_front(several: bool) {
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let drawn = [held(HERE, asks), held(ELSEWHERE, !asks)];
        let settings = asking_apart(drawn_in_both(library, ways, drawn));
        let end = own_end_on(&settings, began, HERE);
        assert_eq!(
            end,
            own_end_on(&settings, front, ELSEWHERE),
            "{name}: a copy"
        );
        let on_both = Edit::SetKeys {
            exit: Some(end),
            keys: vec![ELSEWHERE.to_string(), HERE.to_string()],
        };
        let on_both = several.then_some(on_both).into_iter().collect();
        let settings = drawn_in(settings, ways, [on_both, Vec::new()]);
        let mut desk = Desk::new(&settings, KeyPlatform::current(), library);
        desk.profile(began);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.release(HERE);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        let end = crate::end_keys::fallback_end(&values(&settings, front));
        let (profile, asks) = (front.unwrap_or(DEFAULT_PROFILE_ID), end.post_processes);
        assert_eq!(does(&snapshot), (profile, &*end.id, asks, false), "{name}");
        let (to, found) = ([provider_of(front)], sent(&desk, [began, front, front]));
        let to = &to[..usize::from(asks)];
        assert_eq!(unless(found, to, asks), None, "{name}");
    });
}

/// The same where the start waited in the one and begins in the other, whose
/// dictation it is: no end there is the key's, so the text goes in as it was
/// spoken, to no language model the key's own end doesn't send it to, and no
/// key is pressed.
#[test]
fn a_start_that_waits_ends_as_no_other_key_of_the_profile_it_begins_in() {
    a_waiting_start_is_no_other_key_s(false);
}

/// The same where the end of the key that waited lies on that other key as well.
#[test]
fn a_start_that_waits_on_one_of_several_keys_ends_as_no_other_of_them() {
    a_waiting_start_is_no_other_key_s(true);
}

fn a_waiting_start_is_no_other_key_s(several: bool) {
    each_way(|library, ways, asks, name| {
        let [pressed_in, front] = ways;
        let settings = drawn_in_both(library, ways, [held(HERE, asks), held(ELSEWHERE, !asks)]);
        let on_both = Edit::SetKeys {
            exit: Some(own_end_on(&settings, pressed_in, HERE)),
            keys: vec![ELSEWHERE.to_string(), HERE.to_string()],
        };
        let on_both = several.then_some(on_both).into_iter().collect();
        let settings = drawn_in(settings, ways, [on_both, Vec::new()]);
        let mut desk = while_one_is_worked_on(&settings, KeyPlatform::current(), library);
        desk.profile(pressed_in);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.finish();
        desk.release(HERE);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, front, front);
        let profile = front.unwrap_or(DEFAULT_PROFILE_ID);
        let expected = (profile, crate::end_keys::AS_SPOKEN_ID, false, false);
        assert_eq!(does(&snapshot), expected, "{name}");
    });
}

/// A hold shortcut of the lists that got [`HERE`] as another key in the diagram: held
/// into a profile whose hold shortcut has that key too it ends as that one, and where
/// that one lies on its own alone the key means nothing there.
#[test]
fn another_key_of_a_hold_shortcut_is_the_one_in_front_only_where_that_has_it() {
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let settings = alike(library, Asks::only_by(asks), Asks::only_by(asks));
        let platform = KeyPlatform::current();
        let with_here = |layer: Option<&str>| -> Vec<Edit> {
            let hold = values(&settings, layer).hold_keys[0].shortcut.clone();
            let kept = app::workflow_for(rules(), &keys_of(&settings, layer), platform, library);
            let exits = kept.made.workflow.exits.iter();
            let on_it = exits.filter(|exit| exit.keys.as_ref() == Some(&hold));
            on_it
                .map(|exit| Edit::SetKeys {
                    exit: Some(exit.id.clone()),
                    keys: vec![hold.clone(), HERE.to_string()],
                })
                .collect()
        };
        for has_it in [true, false] {
            let there = match has_it {
                true => with_here(front),
                false => held(ELSEWHERE, false),
            };
            let settings = drawn_in(settings.clone(), ways, [with_here(began), there]);
            let desk = held_into(&Desk::new(&settings, platform, library), ways);
            let snapshot = ends_with(&desk, began, front);
            let in_front = values(&settings, front);
            let expected = match has_it {
                true => format!("hold:{}", in_front.hold_keys[0].id),
                false => crate::end_keys::fallback_end(&in_front).id,
            };
            let profile = front.unwrap_or(DEFAULT_PROFILE_ID);
            let found = (&*snapshot.profile_id, &*snapshot.end.id);
            assert_eq!(found, (profile, &*expected), "{name}, there: {has_it}");
        }
    });
}

/// Right after copying, the two ends are on one key: the profile in front says
/// what it does.
#[test]
fn an_end_drawn_on_the_same_key_in_a_copy_ends_as_drawn_there() {
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let settings = drawn_in_both(library, ways, [held(HERE, asks), held(HERE, !asks)]);
        let mut desk = Desk::new(&settings, KeyPlatform::current(), library);
        desk.profile(began);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.release(HERE);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        let end = format!("box:{}", own_end_on(&settings, front, HERE));
        let profile = front.unwrap_or(DEFAULT_PROFILE_ID);
        assert_eq!(does(&snapshot), (profile, &*end, !asks, !asks), "{name}");
    });
}

/// One that ends at another event of the same key is another end, too: letting
/// go of the key ends nothing in the profile in front, so the recording ends as
/// that one's do without a key.
#[test]
fn an_end_drawn_at_another_event_in_front_ends_as_the_one_in_front_does_without_a_key() {
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let drawn = [held(HERE, asks), tapped(HERE, !asks)];
        let settings = asking_apart(drawn_in_both(library, ways, drawn));
        let end = own_end_on(&settings, began, HERE);
        assert_eq!(end, own_end_on(&settings, front, HERE), "{name}: a number");
        let mut desk = Desk::new(&settings, KeyPlatform::current(), library);
        desk.profile(began);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.release(HERE);
        assert!(!desk.records(), "{name}: it runs on");
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        let end = crate::end_keys::fallback_end(&values(&settings, front));
        let (profile, asks) = (front.unwrap_or(DEFAULT_PROFILE_ID), end.post_processes);
        assert_eq!(does(&snapshot), (profile, &*end.id, asks, false), "{name}");
        let (to, found) = ([provider_of(front)], sent(&desk, [began, front, front]));
        let to = &to[..usize::from(asks)];
        assert_eq!(unless(found, to, asks), None, "{name}");
    });
}

/// [`HERE`] held in `ways[0]` and let go of in `ways[1]`, where the defaults,
/// which [`FOLLOWS`] follows, have an end drawn on `defaults` and [`WORK`] one on
/// `work`, or follows them too: it ends as drawn in front where that is on the
/// key, else as the profile in front does without one.
fn around_a_follower(ways: [Option<&str>; 2], defaults: &str, work: Option<&str>) {
    let [began, front] = ways;
    let mut wrong = Vec::new();
    for library in LIBRARIES {
        for (asks, waited) in [(false, false), (false, true), (true, false), (true, true)] {
            let platform = KeyPlatform::current();
            let mut settings = asking_on_request(library);
            let mut one = crate::profiles::profile_for_test(&settings, FOLLOWS, "Follows", |_| {});
            one.apps = vec![FOLLOWS_APP.to_string()];
            settings.profiles.push(one);
            let its = work.map_or_else(Vec::new, |key| held(key, !asks));
            let settings = drawn_in(settings, [None, Some(WORK)], [held(defaults, asks), its]);
            let holds_one = |id| values(&settings, Some(id)).workflow.is_some();
            assert_eq!([FOLLOWS, WORK].map(holds_one), [false, work.is_some()]);

            let mut desk = if waited {
                while_one_is_worked_on(&settings, platform, library)
            } else {
                Desk::new(&settings, platform, library)
            };
            desk.profile(began);
            desk.press(HERE);
            desk.until(desk.now + 2 * HOLD_MS);
            if waited {
                desk.finish();
            }
            desk.profile(front);
            desk.release(HERE);
            let name = format!("{}, asks: {asks}, waited: {waited}", library_name(library));
            assert!(!desk.records(), "{name}: it runs on");
            assert_eq!(desk.differed(), 0, "{name}");

            let (key, asks) = match (front, work) {
                (Some(WORK), Some(key)) => (key, !asks),
                _ => (defaults, asks),
            };
            let end = own_end_on(&settings, front, key);
            assert_eq!(end, own_end_on(&settings, began, HERE), "{name}: a number");
            let end = format!("box:{end}");
            let without = crate::end_keys::fallback_end(&values(&settings, front));
            let profile = front.unwrap_or(DEFAULT_PROFILE_ID);
            let expected = if key == HERE {
                (profile, &*end, asks, asks)
            } else {
                (profile, &*without.id, without.post_processes, false)
            };
            let snapshot = ends_with(&desk, began, front);
            if does(&snapshot) != expected {
                wrong.push(format!("{name}: {:?}, not {expected:?}", does(&snapshot)));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new(), "{ways:?}");
}

/// An end drawn in the defaults is one of every profile that follows them.
#[test]
fn an_end_drawn_in_the_defaults_ends_as_drawn_in_a_profile_that_follows_them() {
    around_a_follower([None, Some(FOLLOWS)], HERE, None);
}

#[test]
fn an_end_a_profile_follows_ends_as_drawn_in_the_defaults() {
    around_a_follower([Some(FOLLOWS), None], HERE, None);
}

#[test]
fn an_end_drawn_in_the_defaults_ends_as_drawn_where_both_profiles_follow_them() {
    around_a_follower([Some(WORK), Some(FOLLOWS)], HERE, None);
}

/// One profile has a workflow of its own, the other follows the defaults': the
/// one in front says what the end on the key does.
#[test]
fn an_end_of_an_own_workflow_ends_as_drawn_in_the_defaults_the_one_in_front_follows() {
    around_a_follower([Some(WORK), Some(FOLLOWS)], HERE, Some(HERE));
}

#[test]
fn an_end_a_profile_follows_ends_as_drawn_in_the_own_workflow_in_front() {
    around_a_follower([Some(FOLLOWS), Some(WORK)], HERE, Some(HERE));
}

/// The end of the same number lies on another key in front: it is another end.
#[test]
fn an_end_a_profile_follows_is_not_the_one_of_its_number_in_an_own_workflow() {
    around_a_follower([Some(FOLLOWS), Some(WORK)], HERE, Some(ELSEWHERE));
}

#[test]
fn an_end_of_an_own_workflow_is_not_the_one_of_its_number_a_profile_follows() {
    around_a_follower([Some(WORK), Some(FOLLOWS)], ELSEWHERE, Some(HERE));
}

/// What [`HERE`] does in the profile in front, a copy of the defaults, where it
/// starts a recording and holds it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum InFront {
    /// It only starts one: the copy has no such hold key.
    OnlyStarts,
    /// The same, drawn on the page: the next press ends it.
    DrawnToRunOn,
    /// What it does in the defaults.
    Holds,
}

fn started_and_held(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    in_front: InFront,
) -> AppSettings {
    let mut settings = factory(platform, library);
    settings.profiles.retain(|one| one.id != WORK);
    let mut values = ProfileValues::from_settings(&settings);
    values.workflow = None;
    let mut start = values.start_keys[0].clone();
    (start.id, start.shortcut) = ("here".to_string(), HERE.to_string());
    values.start_keys.push(start);
    let mut hold = values.hold_keys[0].clone();
    (hold.id, hold.shortcut) = ("here".to_string(), HERE.to_string());
    values.hold_keys.push(hold);
    values.apply_to(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    stored::settle(&mut settings, platform, None);
    let copy = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
        if in_front != InFront::Holds {
            values.hold_keys.retain(|key| key.shortcut != HERE);
        }
        if in_front == InFront::DrawnToRunOn {
            values.start_keys.retain(|key| key.shortcut != HERE);
        }
    });
    settings.profiles.push(copy);
    stored::settle(&mut settings, platform, None);
    match in_front {
        InFront::DrawnToRunOn => edited(&settings, WORK, tapped(HERE, false), platform),
        _ => settings,
    }
}

/// The layers whose workflows the recordings ended in, one after the other.
fn ended_in(desk: &Desk) -> Vec<String> {
    let app = desk.shared.app();
    let ended = app.ended.iter().map(|(_, through, followed)| {
        let through = through.as_ref().map(|(followed, _)| followed);
        let followed = through.or(followed.as_ref());
        followed.map_or("none", |one| &*one.layer).to_string()
    });
    ended.collect()
}

/// [`HERE`] goes down in the defaults, [`WORK`] comes to the front after
/// `change` ms, and the key goes up after `up` ms, on every system with every
/// keyboard library: what `wrong` finds then.
fn let_go_of_in_front(
    in_front: InFront,
    times: &[(u64, u64)],
    wrong: impl Fn(&mut Desk) -> Option<String>,
) {
    let mut found = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let settings = started_and_held(platform, library, in_front);
            let desk = Desk::new(&settings, platform, library);
            for &(change, up) in times {
                let mut desk = desk.clone();
                desk.press(HERE);
                let down = desk.now;
                desk.until(down + change);
                desk.profile(Some(WORK));
                desk.until(down + up);
                desk.release(HERE);
                if let Some(what) = wrong(&mut desk) {
                    let (system, library) = (system_name(platform), library_name(library));
                    found.push(format!(
                        "{system} with {library}, {change}, {up} ms: {what}"
                    ));
                }
            }
        }
    }
    assert_eq!(found, Vec::<String>::new(), "{in_front:?}");
}

/// The other profile comes to the front before the hold time passed, or after.
const HELD_ON: [(u64, u64); 2] = [(100, 3 * HOLD_MS), (2 * HOLD_MS, 3 * HOLD_MS)];

/// A key holds the recording, and in the profile that comes to the front the
/// same key starts one that runs on: letting go of it ends nothing there, so it
/// ends the recording in the workflow that began in. The next press is the
/// profile's in front.
#[test]
fn a_key_that_only_starts_in_front_ends_the_recording_it_holds_where_that_began() {
    for in_front in [InFront::OnlyStarts, InFront::DrawnToRunOn] {
        let_go_of_in_front(in_front, &HELD_ON, |desk| {
            if desk.records() || ended_in(desk) != [DEFAULT_PROFILE_ID] {
                let runs = desk.records();
                return Some(format!("runs on: {runs}, ended in {:?}", ended_in(desk)));
            }
            desk.until(desk.now + 500);
            desk.tap(HERE);
            (!desk.records()).then(|| "the next press starts none that runs on".to_string())
        });
    }
}

/// Where letting go of it ends the recording in front as well, it ends as the
/// profile there has it.
#[test]
fn a_key_that_holds_in_front_as_well_ends_the_recording_there() {
    let_go_of_in_front(InFront::Holds, &HELD_ON, |desk| {
        let (runs, ended) = (desk.records(), ended_in(desk));
        (runs || ended != [WORK]).then(|| format!("runs on: {runs}, ended in {ended:?}"))
    });
}

/// Only tapped, it locks the recording in both: from then on the keys are those
/// of the profile in front.
#[test]
fn a_recording_a_tap_locked_ends_with_the_keys_in_front() {
    for in_front in [InFront::OnlyStarts, InFront::DrawnToRunOn, InFront::Holds] {
        let_go_of_in_front(in_front, &[(50, 120)], |desk| {
            if !desk.records() {
                return Some("it doesn't run on".to_string());
            }
            desk.until(desk.now + 500);
            let end = desk.shared.app().settings.start_keys[0].shortcut.clone();
            desk.tap(&end);
            let (runs, ended) = (desk.records(), ended_in(desk));
            (runs || ended != [WORK]).then(|| format!("runs on: {runs}, ended in {ended:?}"))
        });
    }
}

/// Whom a dictation's text was sent to, one after the other, and whether what
/// goes in is what the last of them made of it.
#[derive(Debug, PartialEq)]
struct Sent {
    to: Vec<String>,
    reworked: bool,
}

/// The last recording at `desk`, begun in the profile `began` and ended with
/// `front` in front, as its text goes in with `into` in front: what it was made
/// with, its entry in History, and what makes it again by the settings `now`.
fn put_in(
    desk: &Desk,
    [began, front, into]: [Option<&str>; 3],
    now: &AppSettings,
) -> (
    DictationSnapshot,
    crate::history_entry::HistoryEntry,
    crate::profile_redo::testing::FakeRedo,
) {
    use crate::history_versions::{test_entry, test_version, VersionAuthor};
    let snapshot = ends_with(desk, began, front);
    let mut versions = vec![test_version("hallo", VersionAuthor::Transcription)];
    if snapshot.post_process {
        versions.push(test_version("Hallo.", VersionAuthor::Ai));
    }
    let entry = test_entry(versions);
    let app = into.map_or(OTHER_APP, |_| WORKS_APP);
    let made = snapshot.made_with(entry.id).with_misheard(true);
    let ports = crate::profile_redo::testing::FakeRedo::new(now.clone(), Some(app), Some(made));
    (snapshot, entry, ports)
}

/// What becomes of the last recording at `desk`, begun in the profile `ways[0]`
/// and ended with `ways[1]` in front, where its text goes in with `ways[2]` in
/// front.
fn sent(desk: &Desk, ways: [Option<&str>; 3]) -> Sent {
    let now = desk.shared.app().settings.clone();
    sent_with(desk, ways, &now)
}

/// [`sent`] where the settings are `now` as the text goes in.
fn sent_with(desk: &Desk, ways: [Option<&str>; 3], now: &AppSettings) -> Sent {
    use crate::profile_redo::testing::RedoCall;
    let (snapshot, entry, ports) = put_in(desk, ways, now);
    let mut to = Vec::new();
    if snapshot.post_process {
        to.push(snapshot.settings.post_process_provider_id.clone());
    }
    let insert = crate::profile_redo::for_insert(&ports, &entry, &snapshot.settings, &|_| {});
    let redone = insert.and_then(|insert| Some((insert.text?, insert.values)));
    let asked = |call: &RedoCall| {
        matches!(
            call,
            RedoCall::PostProcess {
                post_process: true,
                ..
            }
        )
    };
    let again = ports.take().into_iter().filter(asked);
    let provider = |_| {
        let (_, values) = redone.as_ref().expect("what was made again goes in");
        values.post_process_provider_id.clone()
    };
    to.extend(again.map(provider));
    let reworked = redone.map_or(snapshot.post_process, |(text, _)| text != "hallo");
    Sent { to, reworked }
}

/// The provider each profile asks.
fn provider_of(layer: Option<&str>) -> &'static str {
    layer.map_or("openai", |_| "anthropic")
}

/// `settings`, in which each profile asks a provider of its own.
fn asking_apart(mut settings: AppSettings) -> AppSettings {
    settings.post_process_provider_id = provider_of(None).to_string();
    if let Some(defaults) = &mut settings.default_values {
        defaults.post_process_provider_id = provider_of(None).to_string();
    }
    let work = settings.profiles.iter_mut().find(|one| one.id == WORK);
    let work = work.expect("the other profile");
    work.values.post_process_provider_id = provider_of(Some(WORK)).to_string();
    settings
}

/// `desk` after [`HERE`] was held in `began` and let go of with `front` in
/// front.
fn held_into(desk: &Desk, [began, front]: [Option<&str>; 2]) -> Desk {
    let mut desk = desk.clone();
    desk.profile(began);
    desk.press(HERE);
    desk.until(desk.now + 2 * HOLD_MS);
    desk.profile(front);
    desk.release(HERE);
    assert!(!desk.records(), "it runs on");
    desk
}

/// [`HERE`] holds a recording in `ways[0]`; in the other profile, whose hold
/// shortcut lies on another key, it only starts one where `starts`, else it is
/// no key there. Which of the two has a language model.
fn held_only_here(
    (platform, library): (KeyPlatform, KeyboardImplementation),
    [began, _]: [Option<&str>; 2],
    [here, there]: [bool; 2],
    starts: bool,
    drawn: bool,
) -> AppSettings {
    let keys = |values: &mut ProfileValues, holds: bool, asks: bool| {
        values.post_process_mode = match asks {
            true => PostProcessMode::Always,
            false => PostProcessMode::Never,
        };
        if drawn {
            // Which the boxes drawn then say otherwise.
            let (hold, end) = (!asks, !asks);
            Asks { hold, end }.set(values);
        }
        let types = if holds { WHERE_IT_BEGAN } else { IN_FRONT };
        for key in values.end_keys.iter_mut().chain(&mut values.hold_keys) {
            key.append_text = types.to_string();
        }
        let start = if holds || starts { HERE } else { ELSEWHERE };
        // Its second press ends it, the one end every system hears
        // (`start_keys::still_starts`).
        values.start_keys[0].shortcut = start.to_string();
        values.end_keys[0].shortcut = start.to_string();
        values.hold_keys.truncate(1);
        values.hold_keys[0].shortcut = if holds { HERE } else { ELSEWHERE }.to_string();
    };
    let holds = began.is_none();
    let (defaults, work) = if holds { (here, there) } else { (there, here) };
    let settings = two_profiles_on(
        platform,
        library,
        |values| keys(values, holds, defaults),
        |values| keys(values, !holds, work),
    );
    asking_apart(settings)
}

/// What the ends of the profile in front type after the text, and those of the
/// other one.
const IN_FRONT: &str = " in front";
const WHERE_IT_BEGAN: &str = " where it began";

/// `settings` of [`held_only_here`], `drawn` against its lists: every end a key
/// makes asks a language model where its profile `asks`, and those of the
/// profile it begins in press ↩ after the text. Changed on the page in both
/// profiles, then stored and read again once.
fn drawn_against_the_lists(
    mut settings: AppSettings,
    platform: KeyPlatform,
    ways: [Option<&str>; 2],
    asks: [bool; 2],
) -> AppSettings {
    let mut drawn: Vec<_> = ways.into_iter().zip(asks).collect();
    // The defaults' last, as in `drawn_in_both`.
    drawn.sort_by_key(|(layer, _)| layer.is_none());
    for (layer, asks) in drawn {
        let id = layer.unwrap_or(DEFAULT_PROFILE_ID);
        // The stored one: the run has transitions the page doesn't show.
        let shown = stored::of_layer(&settings, id).expect("a workflow");
        let shown = Workflow::from_json(shown).expect("a workflow that reads");
        let mut edits = Vec::new();
        for exit in &shown.exits {
            let has = |action: Action| exit.steps.iter().any(|step| step.action == action);
            let instructed = has(Action::PostProcessWithInstruction);
            if exit.on == On::Command || !has(Action::Insert) || instructed {
                continue;
            }
            let mut steps = Vec::new();
            for step in &exit.steps {
                if step.action != Action::PostProcess {
                    steps.push(step.clone());
                }
                if asks && step.action == Action::Recognize {
                    steps.push(WorkflowStep::of(Action::PostProcess));
                }
                if layer == ways[0] && step.action == Action::Insert {
                    steps.push(WorkflowStep::with_key(Action::SendKey, "return"));
                }
            }
            let exit = exit.id.clone();
            edits.push(Edit::SetSteps { exit, steps });
        }
        assert!(!edits.is_empty(), "no end of a key");
        stored::edit_layer(&mut settings, id, &Edit::Several { edits }, platform)
            .unwrap_or_else(|refused| panic!("the page takes the steps: {refused}"));
    }
    stored_and_read(settings, platform)
}

/// What tells the settings apart that [`each_with_a_model`] plays.
#[derive(Clone, Copy, PartialEq)]
struct Version {
    platform: KeyPlatform,
    library: KeyboardImplementation,
    /// The dictation begins in the defaults, else in [`WORK`].
    from_defaults: bool,
    asks: [bool; 2],
    starts: bool,
    drawn: bool,
}

impl Version {
    fn ways(self) -> [Option<&'static str>; 2] {
        match self.from_defaults {
            true => [None, Some(WORK)],
            false => [Some(WORK), None],
        }
    }

    /// Its settings, made once for all tests that play them.
    fn settings(self) -> AppSettings {
        type Slot = Arc<OnceLock<AppSettings>>;
        static MADE: Mutex<Vec<(Version, Slot)>> = Mutex::new(Vec::new());
        let slot = {
            let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
            match made.iter().find(|(version, _)| *version == self) {
                Some((_, slot)) => slot.clone(),
                None => {
                    made.push((self, Slot::default()));
                    made[made.len() - 1].1.clone()
                }
            }
        };
        slot.get_or_init(|| self.make()).clone()
    }

    fn make(self) -> AppSettings {
        let (on, ways) = ((self.platform, self.library), self.ways());
        let settings = held_only_here(on, ways, self.asks, self.starts, self.drawn);
        match self.drawn {
            true => drawn_against_the_lists(settings, self.platform, ways, self.asks),
            false => settings,
        }
    }
}

/// What `check` finds wrong in each way by the rules of each system, whether the
/// key only starts in front or is none there; `models`: which of the two profiles
/// has a language model, by its mode or, `drawn`, by the boxes of its workflow.
/// How many cases it played.
#[must_use]
fn each_with_a_model(
    models: &[[bool; 2]],
    drawn: &[bool],
    check: impl Fn(&Desk, [Option<&str>; 2], [bool; 2]) -> Option<String>,
) -> usize {
    let (wrong, played) = (RefCell::new(Vec::new()), Cell::new(0));
    for platform in SYSTEMS {
        each_way(|library, ways, starts, name| {
            // Those with a profile in common one after the other: its workflow
            // is kept (`app::workflow_for`).
            for (drawn, asks) in drawn
                .iter()
                .flat_map(|drawn| models.iter().map(move |asks| (*drawn, *asks)))
            {
                let version = Version {
                    platform,
                    library,
                    from_defaults: ways[0].is_none(),
                    asks,
                    starts,
                    drawn,
                };
                let desk = Desk::new(&version.settings(), platform, library);
                if let Some(what) = check(&desk, ways, asks) {
                    wrong.borrow_mut().push(format!(
                        "{platform:?}, {name}, drawn: {drawn}, starts: {starts}, a model: {asks:?}: {what}"
                    ));
                }
                played.set(played.get() + 1);
            }
        });
    }
    let (wrong, played) = (wrong.into_inner(), played.get());
    let all = wrong.join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {played} cases:\n{all}",
        wrong.len()
    );
    played
}

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// Why the profiles above end by the key they start with: on Linux, which hears
/// no end shortcut's own combination, nothing else would end what a tap of the
/// key leaves running, so a workflow a person changed starts nothing with it, and
/// the lists don't take such a key (`start_keys::still_starts`). Elsewhere it ends.
#[test]
fn a_start_key_without_an_end_linux_hears_starts_nothing_there() {
    for (platform, library) in SYSTEMS
        .iter()
        .flat_map(|one| LIBRARIES.map(|two| (*one, two)))
    {
        let apart = |values: &mut ProfileValues| {
            values.start_keys[0].shortcut = HERE.to_string();
            values.hold_keys.truncate(1);
            values.hold_keys[0].shortcut = HERE.to_string();
            values.end_keys[0].shortcut = ELSEWHERE.to_string();
        };
        let settings = two_profiles_on(platform, library, apart, |_| {});
        let own = vec![Edit::SetHoldMs { ms: HOLD_MS + 50 }];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, own, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        let records = desk.records();
        desk.release(HERE);
        let ended = desk.shared.app().ended.len();
        let hears = platform != KeyPlatform::Linux;
        let name = format!("{platform:?}, {}", library_name(library));
        assert_eq!((records, ended), (hears, usize::from(hears)), "{name}");
    }
}

/// What was sent, where that isn't `to` alone, reworked by the last where it is
/// `reworked`.
fn unless(found: Sent, to: &[&str], reworked: bool) -> Option<String> {
    let to = to.iter().map(|one| one.to_string()).collect();
    (found != Sent { to, reworked }).then(|| format!("{found:?}"))
}

/// Letting go of the key ends nothing in front, so all the profile it began in
/// says is that it ends the recording. Whether a language model gets the text is
/// the one's in front to say, and that one's gets it, once; no other does.
#[test]
fn a_text_whose_key_ends_nothing_in_front_goes_to_the_model_of_the_profile_in_front_alone() {
    let models = [[true, true], [false, true], [true, false], [false, false]];
    let played = each_with_a_model(
        &models,
        &[false, true],
        |desk, [began, front], [_, asks]| {
            let desk = held_into(desk, [began, front]);
            let to = [provider_of(front)];
            unless(
                sent(&desk, [began, front, front]),
                &to[..usize::from(asks)],
                asks,
            )
        },
    );
    assert_eq!(played, 192, "cases");
}

/// What is drawn after the text where it began stays away: no ↩ is pressed. The
/// text the end in front appends comes, and so does what was typed meanwhile. The paste
/// method is that of the profile in front, for "Paste Last Transcript" too.
#[test]
fn a_text_whose_key_ends_nothing_in_front_goes_in_as_the_profile_in_front_says() {
    use crate::profile_redo::{for_insert_outside_dictation, testing::FakeRedo};
    use crate::settings::PasteMethod;
    let models = [[true, true], [true, false]];
    let played = each_with_a_model(&models, &[true], |desk, [began, front], _| {
        let mut desk = desk.clone();
        let mut settings = desk.shared.app().settings.clone();
        let (here, there) = (PasteMethod::ShiftInsert, PasteMethod::CtrlShiftV);
        let of = |layer: Option<&str>| if layer == front { there } else { here };
        settings.paste_method = of(None);
        if let Some(defaults) = &mut settings.default_values {
            defaults.paste_method = of(None);
        }
        let work = settings.profiles.iter_mut().find(|one| one.id == WORK);
        work.expect("the other profile").values.paste_method = of(Some(WORK));
        desk = held_into(&desk, [began, front]);
        desk.shared.app().settings = settings.clone();
        let snapshot = ends_with(&desk, began, front);
        let steps = snapshot.carried.clone().expect("a drawn end");
        let does = |action: Action| steps.iter().any(|step| step.action == action);
        let types: Vec<_> = steps
            .iter()
            .filter_map(|step| step.text.as_deref())
            .collect();
        let entry = crate::history_versions::test_entry(Vec::new());
        let app = front.map_or(OTHER_APP, |_| WORKS_APP);
        let ports = FakeRedo::new(settings, Some(app), Some(snapshot.made_with(entry.id)));
        let later = for_insert_outside_dictation(&ports, &entry).expect("by application");
        let found = (
            (types, does(Action::SendKey), does(Action::AppendTyped)),
            (snapshot.values.paste_method, later.values.paste_method),
            (later.text, ports.take().len()),
        );
        let expected = ((vec![IN_FRONT], false, true), (there, there), (None, 0));
        (found != expected).then(|| format!("{found:?}"))
    });
    assert_eq!(played, 48, "cases");
}

/// Held and let go of in the profile it began in, drawn as it is: that one's
/// language model alone.
#[test]
fn a_text_that_stays_in_its_profile_goes_to_the_model_drawn_there() {
    let models = [[true, false], [false, true]];
    let played = each_with_a_model(&models, &[false, true], |desk, [began, _], [asks, _]| {
        let desk = held_into(desk, [began, began]);
        let to = [provider_of(began)];
        unless(sent(&desk, [began; 3]), &to[..usize::from(asks)], asks)
    });
    assert_eq!(played, 96, "cases");
}

/// An instruction key that has none of its press in front: the spoken
/// instruction still goes to the language model there, unless that profile never
/// asks one.
#[test]
fn an_instruction_whose_key_is_none_in_front_goes_to_the_model_there() {
    each_way(|library, [began, front], never, name| {
        let instructs = |values: &mut ProfileValues, shortcut: &str, mode: PostProcessMode| {
            values.instruction_keys.truncate(1);
            values.instruction_keys[0].shortcut = shortcut.to_string();
            values.post_process_mode = mode;
        };
        let mode = match never {
            true => PostProcessMode::Never,
            false => PostProcessMode::WithInstructionKey,
        };
        let of = |values: &mut ProfileValues, layer: Option<&str>| {
            let on_request = PostProcessMode::WithInstructionKey;
            match layer == front {
                true => instructs(values, ELSEWHERE, mode),
                false => instructs(values, HERE, on_request),
            }
        };
        let settings = two_profiles(
            library,
            |values| of(values, None),
            |values| of(values, Some(WORK)),
        );
        let key = values(&settings, began).instruction_keys[0].id.clone();
        let ended = (EndChoice::Instruction(key), None, None);
        let snapshot = ends_by(&settings, ended, [began, front], true, "");
        let profile = front.unwrap_or(DEFAULT_PROFILE_ID);
        let found = (&*snapshot.profile_id, snapshot.instruction_key);
        assert_eq!(found, (profile, true), "{name}");
        assert_eq!(snapshot.post_process, !never, "{name}");
    });
}

/// Letting go of the key throws the recording away in front: it was held
/// elsewhere, and its text comes all the same.
#[test]
fn a_text_whose_key_throws_away_in_front_comes() {
    each_way(|library, ways, _, name| {
        let start = exit(REST_, On::Press, HERE, TWO);
        let throws = exit(TWO, On::Release, HERE, REST_);
        let there = vec![
            doing(start, &[Action::StartRecording]),
            doing(throws, &[Action::DiscardRecording]),
        ];
        let settings = drawn_in_both(library, ways, [held(HERE, false), there]);
        let desk = Desk::new(&settings, KeyPlatform::current(), library);
        let desk = held_into(&desk, ways);
        assert_eq!(desk.shared.app().ended.len(), 1, "{name}");
    });
}

/// A profile in front all of whose ends of a key are drawn anew, like none of the
/// lists: none of them says it for an end without a key (`workflow::stored`'s
/// `no_exit`), so the text goes in as it was spoken, to nobody.
#[test]
fn a_text_goes_to_nobody_where_the_profile_in_front_has_nothing_but_ends_of_its_own() {
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let drawn = [held(HERE, !asks), held(ELSEWHERE, asks)];
        let settings = asking_apart(drawn_in_both(library, ways, drawn));
        let platform = KeyPlatform::current();
        let kept = app::workflow_for(rules(), &keys_of(&settings, front), platform, library);
        let listed = kept.made.workflow.exits.iter().filter(|exit| {
            let own = matches!(
                kept.made.origins.get(&exit.id),
                Some(Origin::Ends(EndChoice::OfBox(_)))
            );
            let ends = exit.steps.iter().any(|step| step.action == Action::Insert);
            exit.on != On::Command && ends && !own
        });
        let gone = listed
            .map(|exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            })
            .collect();
        let layer = front.unwrap_or(DEFAULT_PROFILE_ID);
        let settings = edited(&settings, layer, gone, platform);
        let desk = held_into(&Desk::new(&settings, platform, library), ways);
        let found = unless(sent(&desk, [began, front, front]), &[], false);
        assert_eq!(found, None, "{name}");
    });
}

/// Ended in the profile it began in, with the other one in front only as the
/// text goes in: it is made once more for that one, as ever.
#[test]
fn a_text_that_goes_into_another_profile_after_its_end_is_made_again_for_that() {
    let models = [[true, true], [true, false], [false, true]];
    let played = each_with_a_model(&models, &[false], |desk, [began, front], [here, there]| {
        let desk = held_into(desk, [began, began]);
        let to: Vec<_> = [(here, began), (there, front)]
            .into_iter()
            .filter(|(asks, _)| *asks)
            .map(|(_, layer)| provider_of(layer))
            .collect();
        unless(sent(&desk, [began, began, front]), &to, there)
    });
    assert_eq!(played, 72, "cases");
}

/// The recording [`HERE`] held in `ways[0]` made, by the rules of each system, where
/// `ways[1]` has an end of its own on `there` under the same number, which asks a
/// language model where the one here doesn't, or none drawn: it follows the defaults'
/// workflow, or is the defaults with the lists'. What `check` finds wrong with it.
fn each_ended_here(
    there: Option<&str>,
    check: impl Fn(&Desk, [Option<&str>; 2], bool) -> Option<String>,
) {
    let drawn = |asks: bool| {
        let its = there.map_or_else(Vec::new, |key| held(key, !asks));
        [held(HERE, asks), its]
    };
    each_drawn(|_| (), PostProcessMode::WithInstructionKey, drawn, check);
}

/// [`each_ended_here`] with what `drawn` makes of whether one asks in the profile it
/// was dictated in and in the other one, both with `mode` and what `set` says.
fn each_drawn(
    set: impl Fn(&mut ProfileValues),
    mode: PostProcessMode,
    drawn: impl Fn(bool) -> [Vec<Edit>; 2],
    check: impl Fn(&Desk, [Option<&str>; 2], bool) -> Option<String>,
) {
    let wrong = std::cell::RefCell::new(Vec::new());
    for platform in SYSTEMS {
        each_way(|library, ways, asks, name| {
            let [began, front] = ways;
            let with_mode = |values: &mut ProfileValues| {
                values.post_process_mode = mode;
                set(values);
            };
            let settings = two_profiles_on(platform, library, with_mode, with_mode);
            let drawn = drawn(asks);
            let settings = asking_apart(drawn_on(platform, settings, ways, drawn));
            let desk = held_into(&Desk::new(&settings, platform, library), [began, began]);
            if let Some(what) = check(&desk, [began, front], asks) {
                wrong
                    .borrow_mut()
                    .push(format!("{platform:?}, {mode:?}, {name}: {what}"));
            }
        });
    }
    assert_eq!(wrong.into_inner(), Vec::<String>::new());
}

/// "Paste Last Transcript" in the application of the other profile, whose end of the
/// same number lies on another key: nobody took that one, so it says nothing of the
/// text. One that asked nobody goes to nobody, and one that was reworked is reworked
/// by the model there.
#[test]
fn a_text_put_in_later_is_none_of_another_key_s_end_of_its_number() {
    each_ended_here(Some(ELSEWHERE), |desk, [began, front], asks| {
        let to = [provider_of(began), provider_of(front)];
        let to = &to[..2 * usize::from(asks)];
        unless(sent(desk, [began, began, front]), to, asks)
    });
}

/// On the same key it is the same end, and says there what is drawn there.
#[test]
fn a_text_put_in_later_goes_as_its_own_key_s_end_there_says() {
    each_ended_here(Some(HERE), |desk, [began, front], asks| {
        let to = if asks { began } else { front };
        unless(sent(desk, [began, began, front]), &[provider_of(to)], !asks)
    });
}

/// Put in a second time in the same application, it stays as it was made again for it:
/// what remembers that still knows whose end it was.
#[test]
fn a_text_put_in_twice_there_is_made_again_once() {
    each_ended_here(Some(ELSEWHERE), |desk, [began, front], asks| {
        let now = desk.shared.app().settings.clone();
        let (snapshot, entry, ports) = put_in(desk, [began, began, front], &now);
        let put_in =
            || crate::profile_redo::for_insert(&ports, &entry, &snapshot.settings, &|_| {});
        let texts = [put_in(), put_in()].map(|insert| insert.expect("by application").text);
        let again = [texts[0].is_some(), texts[1].is_some()];
        (again != [asks, false]).then(|| format!("{texts:?}"))
    });
}

/// Put in later where it was dictated, whatever is drawn elsewhere: as it is.
#[test]
fn a_text_put_in_later_where_it_was_dictated_stays_as_it_is() {
    each_ended_here(Some(ELSEWHERE), |desk, [began, _], asks| {
        let to = [provider_of(began)];
        unless(sent(desk, [began; 3]), &to[..usize::from(asks)], asks)
    });
}

/// Both profiles follow one workflow, or the one in front has the lists' alone: nothing
/// there says otherwise than the end it was dictated with.
#[test]
fn a_text_put_in_later_goes_as_it_ended_where_nothing_is_drawn_in_front() {
    each_ended_here(None, |desk, [began, front], asks| {
        let to = [provider_of(began), provider_of(front)];
        let to = &to[..2 * usize::from(asks)];
        unless(sent(desk, [began, began, front]), to, asks)
    });
}

/// A hold shortcut of the lists is the one of its id in the other profile, on whichever
/// key, drawn against the lists or not.
#[test]
fn a_held_key_s_text_put_in_later_goes_as_the_hold_shortcut_of_its_id_there_says() {
    let models = [[true, true], [true, false], [false, true], [false, false]];
    let played = each_with_a_model(&models, &[true], |desk, [began, front], [here, there]| {
        let desk = held_into(desk, [began, began]);
        let to = [(here, began), (there, front)].into_iter();
        let to = to.filter(|(asks, _)| *asks);
        let to: Vec<_> = to.map(|(_, layer)| provider_of(layer)).collect();
        unless(sent(&desk, [began, began, front]), &to, there)
    });
    assert_eq!(played, 96, "cases");
}

/// Its end lies on another key since, in the profile it was dictated in: the text goes
/// in as it is, and nobody is asked. Neither the provider its end names itself nor the
/// profile's, and none where the profile always asks one and its end didn't.
#[test]
fn a_text_whose_end_lies_on_another_key_since_stays_as_it_is_in_its_profile() {
    const OWN: &str = "groq";
    let drawn = |asks: bool| {
        let mut here = held(HERE, asks);
        for edit in &mut here {
            let Edit::AddExit { steps, .. } = edit else {
                unreachable!()
            };
            let mut steps = steps.iter_mut();
            if let Some(step) = steps.find(|step| step.action == Action::PostProcess) {
                let provider = ("post_process_provider_id".to_string(), OWN.into());
                step.values = [provider].into();
            }
        }
        [here, Vec::new()]
    };
    for mode in [PostProcessMode::WithInstructionKey, PostProcessMode::Always] {
        each_drawn(
            |_| (),
            mode,
            drawn,
            |desk, [began, _], asks| {
                let then = desk.shared.app().settings.clone();
                let now = on_another_key(&then, began);
                let to = &[OWN][..usize::from(asks)];
                unless(sent_with(desk, [began; 3], &now), to, asks)
            },
        );
    }
}

/// `settings` after every exit on [`HERE`] in `layer` was put on [`ELSEWHERE`].
fn on_another_key(settings: &AppSettings, layer: Option<&str>) -> AppSettings {
    let platform = KeyPlatform::current();
    let library = settings.keyboard_implementation;
    let kept = app::workflow_for(rules(), &keys_of(settings, layer), platform, library);
    let exits = kept.made.workflow.exits.iter();
    let exits = exits.filter(|exit| exit.keys.as_deref() == Some(HERE));
    let change = Edit::ChangeKey {
        exits: exits.map(|exit| exit.id.clone()).collect(),
        keys: ELSEWHERE.to_string(),
    };
    let id = layer.unwrap_or(DEFAULT_PROFILE_ID);
    let now = edited(settings, id, vec![change], platform);
    let was = own_end_on(settings, layer, HERE);
    assert_eq!(own_end_on(&now, layer, ELSEWHERE), was, "its number");
    now
}

/// A text that asked nobody goes to nobody in a profile that always asks a language
/// model either: not where the end of its number lies on another key and asks nobody
/// itself, and not where there is none of its number.
#[test]
fn a_text_that_asked_nobody_goes_to_nobody_in_a_profile_that_always_asks() {
    let drawn = |numbered: bool| {
        let its = numbered.then(|| held(ELSEWHERE, false));
        [held(HERE, false), its.unwrap_or_default()]
    };
    let always = PostProcessMode::Always;
    each_drawn(
        |_| (),
        always,
        drawn,
        |desk, [began, front], _| unless(sent(desk, [began, began, front]), &[], false),
    );
}

/// One that was reworked is reworked there by the model of that profile.
#[test]
fn a_reworked_text_is_reworked_in_a_profile_that_always_asks() {
    let drawn = |numbered: bool| {
        let its = numbered.then(|| held(ELSEWHERE, false));
        [held(HERE, true), its.unwrap_or_default()]
    };
    let always = PostProcessMode::Always;
    each_drawn(
        |_| (),
        always,
        drawn,
        |desk, [began, front], _| {
            let to = [provider_of(began), provider_of(front)];
            unless(sent(desk, [began, began, front]), &to, true)
        },
    );
}

/// Nor is it asked about the names of the word lists, where the end the text was
/// dictated with doesn't and the profile in front does.
#[test]
fn a_text_that_asked_nobody_isn_t_checked_for_names_in_front() {
    let on_request = PostProcessMode::WithInstructionKey;
    each_drawn(
        |values| values.word_list_llm_check = true,
        on_request,
        |_| [held(HERE, false), Vec::new()],
        |desk, [began, front], _| {
            let now = desk.shared.app().settings.clone();
            let (snapshot, entry, ports) = put_in(desk, [began, began, front], &now);
            assert!(!snapshot.values.word_list_llm_check, "its end checks none");
            let insert =
                crate::profile_redo::for_insert(&ports, &entry, &snapshot.settings, &|_| {});
            let text = insert.expect("by application").text;
            text.map(|text| format!("made again: {text}"))
        },
    );
}

/// Transcribed again for the profile in front, it is remembered as one that asked
/// nobody, whatever that profile always does: put in elsewhere, it still asks nobody.
#[test]
fn a_text_that_asked_nobody_is_remembered_so_after_its_recording_is_transcribed_again() {
    let drawn = |_| [held(HERE, false), held(ELSEWHERE, false)];
    each_drawn(
        |_| (),
        PostProcessMode::Always,
        drawn,
        |desk, [began, front], _| {
            let mut now = desk.shared.app().settings.clone();
            let work = now.profiles.iter_mut().find(|one| one.id == WORK);
            work.expect("the other profile").values.selected_language = "fr".to_string();
            let (snapshot, entry, ports) = put_in(desk, [began, began, front], &now);
            let insert =
                crate::profile_redo::for_insert(&ports, &entry, &snapshot.settings, &|_| {});
            let again = insert.expect("by application").text.is_some();
            assert_eq!(again, front == Some(WORK), "another language");
            use crate::profile_redo::RedoPorts;
            let made = ports.made_with(entry.id).expect("the last dictation");
            (made.post_processed != Some(false)).then(|| format!("{:?}", made.post_processed))
        },
    );
}

/// Put in a second time, in a third profile: made again for the one before, the text
/// still knows by which of the end's keys it ended, and what the third has drawn on
/// that key says what becomes of it. Here that asks nobody.
#[test]
fn a_text_made_again_for_an_end_on_several_keys_goes_on_as_the_key_that_ended_it() {
    use crate::profile_redo::{for_insert, testing::FakeRedo, RedoPorts};
    const THIRD: &str = "third";
    const THIRDS_APP: &str = "org.example.third";
    for library in LIBRARIES {
        let platform = KeyPlatform::current();
        let mut settings = asking_on_request(library);
        let mut third = crate::profiles::profile_for_test(&settings, THIRD, "Third", |values| {
            values.post_process_provider_id = "groq".to_string();
        });
        third.apps = vec![THIRDS_APP.to_string()];
        settings.profiles.push(third);
        // Another end than the dictation's: it asks nobody either, and presses a key.
        let mut another = held(HERE, false);
        let Edit::AddExit { steps, .. } = &mut another[1] else {
            unreachable!()
        };
        steps.push(WorkflowStep {
            key: Some("tab".to_string()),
            ..WorkflowStep::of(Action::SendKey)
        });
        let drawn = [
            (THIRD, another),
            (WORK, held(HERE, true)),
            (DEFAULT_PROFILE_ID, held(HERE, false)),
        ];
        for (layer, edits) in drawn {
            settings = edited(&settings, layer, edits, platform);
        }
        let end = own_end_on(&settings, Some(WORK), HERE);
        let several = Edit::SetKeys {
            exit: Some(end),
            keys: vec![ELSEWHERE.to_string(), HERE.to_string()],
        };
        let settings = edited(&settings, WORK, vec![several], platform);
        let desk = held_into(&Desk::new(&settings, platform, library), [None, None]);
        let (snapshot, entry, ports) = put_in(&desk, [None, None, Some(WORK)], &settings);
        assert!(!snapshot.post_process, "its own end asks nobody");
        let insert = for_insert(&ports, &entry, &snapshot.settings, &|_| {});
        assert!(insert.expect("by application").text.is_some(), "reworked");

        let made = ports.made_with(entry.id).expect("the last dictation");
        let polished = crate::history_versions::test_version(
            "Hallo.",
            crate::history_versions::VersionAuthor::Ai,
        );
        let mut entry = entry;
        entry.versions.push(polished);
        let ports = FakeRedo::new(settings.clone(), Some(THIRDS_APP), Some(made));
        let insert = for_insert(&ports, &entry, &snapshot.settings, &|_| {});
        let text = insert.expect("by application").text;
        let name = library_name(library);
        assert_eq!(text.as_deref(), Some("hallo"), "{name}: as it was spoken");
    }
}
