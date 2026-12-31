//! A dictation's end is one of the profile it ends in, whichever profile its
//! key went down in: from the keyboard to what the end does with the text, the
//! way the app goes (`actions::stop_transcription`). The profile changes while
//! a start waits, and in the middle of a dictation.

use super::*;
use crate::app_profiles::{settle_at_end, CurrentDictation, DictationProfile};
use crate::dictation_snapshot::{build_at_end, DictationSnapshot, SnapshotInputs};
use crate::settings::PostProcessMode;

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
