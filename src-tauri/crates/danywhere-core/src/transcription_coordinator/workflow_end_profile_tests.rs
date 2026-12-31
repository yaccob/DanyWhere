//! A dictation's end is one of the profile it ends in, whichever profile its
//! key went down in: from the keyboard to what the end does with the text, the
//! way the app goes (`actions::stop_transcription`). The profile changes while
//! a start waits, and in the middle of a dictation.

use super::*;
use crate::app_profiles::{settle_at_end, CurrentDictation, DictationProfile};
use crate::dictation_snapshot::{build_at_end, DictationSnapshot, SnapshotInputs};
use crate::settings::PostProcessMode;
use crate::workflow::Origin;

#[path = "workflow_end_renamed_tests.rs"]
mod renamed;

const WORKS_APP: &str = "org.example.work";
const OTHER_APP: &str = "org.example.other";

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
    let platform = KeyPlatform::current();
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
    let stored = app.settings.clone();
    let (end, ended, followed) = app.ended.last().cloned().expect("a recording ended");
    let current = CurrentDictation::default();
    current.set(began.map(|id| DictationProfile {
        id: id.to_string(),
        values: values(&stored, began),
    }));
    let settled = settle_at_end(
        &stored,
        &current,
        Some(front.map_or(OTHER_APP, |_| WORKS_APP)),
        &crate::surface::testing::RecordingSurface::default(),
        &|_| {},
        &end,
    );
    build_at_end(
        SnapshotInputs {
            stored: &stored,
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
        false,
        settled.as_it_began,
    )
}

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
    [began, front]: [Option<&str>; 2],
    [here, there]: [Vec<Edit>; 2],
) -> AppSettings {
    let on_request = |values: &mut ProfileValues| {
        values.post_process_mode = PostProcessMode::WithInstructionKey;
    };
    let mut settings = two_profiles(library, on_request, on_request);
    let mut drawn = [(began, here), (front, there)];
    // The defaults' last: a profile that follows them would get them as well.
    drawn.sort_by_key(|(layer, _)| layer.is_none());
    for (layer, edits) in drawn {
        let layer = layer.unwrap_or(DEFAULT_PROFILE_ID);
        settings = edited(&settings, layer, edits, KeyPlatform::current());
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
/// front, so it ends as drawn in the one it began in, with the values of the one
/// in front.
#[test]
fn an_end_drawn_on_another_key_in_a_copy_is_another_end() {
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
        let mut desk = Desk::new(&settings, KeyPlatform::current(), library);
        desk.profile(began);
        desk.press(HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.profile(front);
        desk.release(HERE);
        assert_eq!(desk.differed(), 0, "{name}");
        let snapshot = ends_with(&desk, began, front);
        let (profile, end) = (front.unwrap_or(DEFAULT_PROFILE_ID), format!("box:{end}"));
        assert_eq!(does(&snapshot), (profile, &*end, asks, asks), "{name}");
        let to = [provider_of(front)];
        let found = sent(&desk, [began, front, front]);
        assert_eq!(
            unless(found, &to[..usize::from(asks)], asks),
            None,
            "{name}"
        );
    });
}

/// The same where the start waited in the one and begins in the other, whose
/// dictation it is: no end there is the key's, so the text goes in as it was
/// spoken, to no language model the key's own end doesn't send it to, and no
/// key is pressed.
#[test]
fn a_start_that_waits_ends_as_no_other_key_of_the_profile_it_begins_in() {
    each_way(|library, ways, asks, name| {
        let [pressed_in, front] = ways;
        let settings = drawn_in_both(library, ways, [held(HERE, asks), held(ELSEWHERE, !asks)]);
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
/// go of the key ends nothing in the profile in front, so it ends the recording
/// as drawn in the one that began in, with the values of the one in front.
#[test]
fn an_end_drawn_at_another_event_in_front_ends_as_drawn_where_it_began() {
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
        let (profile, end) = (front.unwrap_or(DEFAULT_PROFILE_ID), format!("box:{end}"));
        assert_eq!(does(&snapshot), (profile, &*end, asks, asks), "{name}");
        let to = [provider_of(front)];
        let found = sent(&desk, [began, front, front]);
        assert_eq!(
            unless(found, &to[..usize::from(asks)], asks),
            None,
            "{name}"
        );
    });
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

/// What becomes of the last recording at `desk`, begun in the profile `began`
/// and ended with `front` in front, where its text goes in with `into` in front.
fn sent(desk: &Desk, [began, front, into]: [Option<&str>; 3]) -> Sent {
    use crate::history_versions::{test_entry, test_version, VersionAuthor};
    use crate::profile_redo::testing::{FakeRedo, RedoCall};
    let snapshot = ends_with(desk, began, front);
    let (mut to, mut versions) = (Vec::new(), Vec::new());
    versions.push(test_version("hallo", VersionAuthor::Transcription));
    if snapshot.post_process {
        to.push(snapshot.settings.post_process_provider_id.clone());
        versions.push(test_version("Hallo.", VersionAuthor::Ai));
    }
    let entry = test_entry(versions);
    let stored = desk.shared.app().settings.clone();
    let app = into.map_or(OTHER_APP, |_| WORKS_APP);
    let ports = FakeRedo::new(stored, Some(app), Some(snapshot.made_with(entry.id)));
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
    library: KeyboardImplementation,
    [began, _]: [Option<&str>; 2],
    [here, there]: [bool; 2],
    starts: bool,
) -> AppSettings {
    let keys = |values: &mut ProfileValues, holds: bool, asks: bool| {
        values.post_process_mode = match asks {
            true => PostProcessMode::Always,
            false => PostProcessMode::Never,
        };
        let start = if holds || starts { HERE } else { ELSEWHERE };
        values.start_keys[0].shortcut = start.to_string();
        values.hold_keys.truncate(1);
        values.hold_keys[0].shortcut = if holds { HERE } else { ELSEWHERE }.to_string();
    };
    let holds = began.is_none();
    let (defaults, work) = if holds { (here, there) } else { (there, here) };
    let settings = two_profiles(
        library,
        |values| keys(values, holds, defaults),
        |values| keys(values, !holds, work),
    );
    asking_apart(settings)
}

/// What `check` finds wrong in each way, whether the key only starts in front or
/// is none there; `models`: which of the two profiles has a language model.
fn each_with_a_model(
    models: &[[bool; 2]],
    check: impl Fn(&Desk, [Option<&str>; 2], [bool; 2]) -> Option<String>,
) {
    let wrong = std::cell::RefCell::new(Vec::new());
    for &asks in models {
        each_way(|library, ways, starts, name| {
            let settings = held_only_here(library, ways, asks, starts);
            let desk = Desk::new(&settings, KeyPlatform::current(), library);
            if let Some(what) = check(&desk, ways, asks) {
                wrong.borrow_mut().push(format!(
                    "{name}, starts: {starts}, a model: {asks:?}: {what}"
                ));
            }
        });
    }
    assert_eq!(wrong.into_inner(), Vec::<String>::new());
}

/// What was sent, where that isn't `to` alone, reworked by the last where it is
/// `reworked`.
fn unless(found: Sent, to: &[&str], reworked: bool) -> Option<String> {
    let to = to.iter().map(|one| one.to_string()).collect();
    (found != Sent { to, reworked }).then(|| format!("{found:?}"))
}

/// Letting go of the key ends nothing in front, so the recording ends by the
/// workflow it began in; its text is the profile's in front, once: that one's
/// language model gets it and no other, whether the first has one or not.
#[test]
fn a_text_that_ends_as_it_began_goes_to_the_model_of_the_profile_in_front_alone() {
    each_with_a_model(&[[true, true], [false, true]], |desk, [began, front], _| {
        let desk = held_into(desk, [began, front]);
        unless(
            sent(&desk, [began, front, front]),
            &[provider_of(front)],
            true,
        )
    });
}

/// The same where the profile in front has no language model: nobody gets it.
#[test]
fn a_text_that_ends_as_it_began_goes_to_nobody_where_the_profile_in_front_has_no_model() {
    each_with_a_model(&[[true, false]], |desk, [began, front], _| {
        let desk = held_into(desk, [began, front]);
        unless(sent(&desk, [began, front, front]), &[], false)
    });
}

/// The end's own paste method is the dictation's, where that ends as it began,
/// too. "Paste Last Transcript" after it takes the one of the profile in front.
#[test]
fn a_text_that_ends_as_it_began_goes_in_as_its_own_step_says() {
    use crate::profile_redo::{for_insert, for_insert_outside_dictation, testing::FakeRedo};
    use crate::settings::PasteMethod;
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let mut here = held(HERE, asks);
        let Some(Edit::AddExit { steps, .. }) = here.last_mut() else {
            unreachable!()
        };
        let insert = steps.iter_mut().find(|step| step.action == Action::Insert);
        let own = &mut insert.expect("its text goes in").values;
        own.insert("paste_method".to_string(), "shift_insert".into());
        let settings = drawn_in_both(library, ways, [here, held(ELSEWHERE, !asks)]);
        let desk = held_into(&Desk::new(&settings, KeyPlatform::current(), library), ways);
        let snapshot = ends_with(&desk, began, front);
        let entry = crate::history_versions::test_entry(Vec::new());
        let app = front.map_or(OTHER_APP, |_| WORKS_APP);
        let made = snapshot.made_with(entry.id);
        let ports = FakeRedo::new(settings.clone(), Some(app), Some(made));
        let at_its_end = for_insert(&ports, &entry, &snapshot.settings, &|_| {});
        let goes_with = at_its_end.map_or(snapshot.values.paste_method, |insert| {
            insert.values.paste_method
        });
        assert_eq!(goes_with, PasteMethod::ShiftInsert, "{name}");
        let later = for_insert_outside_dictation(&ports, &entry).map(|insert| insert.values);
        assert_eq!(later, Some(values(&settings, front)), "{name}");
        assert!(ports.take().is_empty(), "{name}: nobody is asked");
    });
}

/// Ended in the profile it began in, with the other one in front only as the
/// text goes in: it is made once more for that one, as ever.
#[test]
fn a_text_that_goes_into_another_profile_after_its_end_is_made_again_for_that() {
    let models = [[true, true], [true, false], [false, true]];
    each_with_a_model(&models, |desk, [began, front], [here, there]| {
        let desk = held_into(desk, [began, began]);
        let to: Vec<_> = [(here, began), (there, front)]
            .into_iter()
            .filter(|(asks, _)| *asks)
            .map(|(_, layer)| provider_of(layer))
            .collect();
        unless(sent(&desk, [began, began, front]), &to, there)
    });
}
