//! The profile the pill names while a recording runs
//! (`app_profiles::shown_if_it_ended_now`) against the one the dictation
//! then ends with (`app_profiles::settle_at_end`), over random sequences of
//! keys while the application in front and the padlock change: a key held,
//! tapped or locked, an instruction key, a key that goes through to the
//! application where it is only tapped, a changed workflow, profiles without
//! the key that holds the recording, a profile fixed by hand.

use std::cell::RefCell;
use std::collections::HashMap;

use super::super::super::if_let_go::tests::changed;
use super::*;
use crate::app_profiles::testing::FixedFrontmost;
use crate::app_profiles::{
    choose_at_start, frontmost_if_choosing, settings_now, settle_at_end, shown_if_it_ended_now,
    shown_of, CurrentDictation, DictationProfile, OverlayProfile,
};
use crate::end_keys::EndChoice;
use crate::profiles::{Profile, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::surface::testing::RecordingSurface;

/// The applications that can be in front: one without a profile, and one
/// per profile.
const APPS: [&str; 5] = [
    "com.apple.TextEdit",
    "com.apple.mail",
    "com.apple.Notes",
    "com.apple.dt.Xcode",
    "com.apple.Terminal",
];

/// How many sequences each set of profiles runs with each keyboard library;
/// 80 compare some 11 000 ends and take minutes.
const SEQUENCES: usize = 3;

/// The user's keys in the defaults with a changed workflow, Mail without
/// the hold shortcuts `without` ([`changed`]), and a profile each with
/// macOS's factory keys, with the hold shortcut alone and with nothing on
/// ⌃Space; `active` in use.
fn settings(without: &[&str], active: &str) -> AppSettings {
    let mut settings = changed(without);
    for (id, app, values) in [
        ("notes", APPS[2], mac_factory()),
        ("code", APPS[3], mac_hold_only()),
        ("shell", APPS[4], mac_nothing_on_the_keys()),
    ] {
        let mut profile = Profile::new(id, id, values);
        profile.apps = vec![app.to_string()];
        settings.profiles.push(profile);
    }
    if active != DEFAULT_PROFILE_ID {
        crate::profiles::switch_to(&mut settings, active, false).expect("the profile is there");
    }
    settings
}

/// What is in front and whether that chooses the profile.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Now {
    app: usize,
    auto: bool,
}

/// The settings and the profiles' keys a sequence runs with.
struct World {
    /// The stored settings with choosing by application on and off.
    stored: [AppSettings; 2],
    /// The profiles' ids and the values whose keys apply in them.
    profiles: Vec<(String, ProfileValues)>,
    /// What [`World::names_and_ends`] found, by what it depends on.
    known: RefCell<HashMap<String, Names>>,
}

/// What a pill names of one dictation ([`World::names_and_ends`]).
#[derive(Debug, Clone)]
struct Names {
    /// While its recording runs.
    named: Option<OverlayProfile>,
    /// While its recording runs, the key that holds it left out of account.
    without_key: Option<OverlayProfile>,
    /// Once it ended.
    ends_with: Option<OverlayProfile>,
    /// It ends in another profile than it began in.
    another: bool,
}

impl World {
    fn new(without: &[&str], active: &str) -> Self {
        let on = settings(without, active);
        let mut off = on.clone();
        off.profile_auto_by_app = false;
        let mut world = Self {
            stored: [off, on],
            profiles: Vec::new(),
            known: RefCell::default(),
        };
        for app in 0..APPS.len() {
            let now = Now { app, auto: true };
            let id = world.id_of(now);
            if !world.profiles.iter().any(|(known, _)| *known == id) {
                let values = world.values_of(now);
                world.profiles.push((id, values));
            }
        }
        let fixed = Now {
            app: 0,
            auto: false,
        };
        let id = world.id_of(fixed);
        if !world.profiles.iter().any(|(known, _)| *known == id) {
            let values = world.values_of(fixed);
            world.profiles.push((id, values));
        }
        world
    }

    fn stored(&self, now: Now) -> &AppSettings {
        &self.stored[usize::from(now.auto)]
    }

    fn front(&self, now: Now) -> Option<String> {
        frontmost_if_choosing(self.stored(now), &FixedFrontmost::new(Some(APPS[now.app])))
    }

    fn start(&self, now: Now) -> Option<DictationProfile> {
        choose_at_start(self.stored(now), self.front(now).as_deref()).own
    }

    fn id_of(&self, now: Now) -> String {
        self.start(now).map_or_else(
            || self.stored(now).active_profile_id.clone(),
            |profile| profile.id,
        )
    }

    fn values_of(&self, now: Now) -> ProfileValues {
        ProfileValues::from_settings(&settings_now(self.stored(now), self.front(now).as_deref()))
    }

    /// What the pill names of a dictation begun with `start` while the key
    /// that holds its recording would end it by `asked`, and what once `end`
    /// ended it.
    fn names_and_ends(
        &self,
        now: Now,
        start: Option<&DictationProfile>,
        asked: &Option<EndChoice>,
        end: &EndChoice,
    ) -> Names {
        let start_id = start.map(|own| &own.id);
        let key = format!("{now:?} {start_id:?} {asked:?} {end:?}");
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        let (stored, front) = (self.stored(now), self.front(now));
        let named = |held: &Option<EndChoice>| {
            shown_if_it_ended_now(stored, start, front.as_deref(), || held.clone())
        };
        let current = CurrentDictation::default();
        current.set(start.cloned());
        settle_at_end(
            stored,
            &current,
            front.as_deref(),
            &RecordingSurface::default(),
            &|_| {},
            end,
        );
        let own = current.own();
        let found = Names {
            named: named(asked),
            without_key: named(&None),
            ends_with: shown_of(stored, own.as_ref()),
            another: own.as_ref().map(|own| &own.id) != start_id,
        };
        self.known.borrow_mut().insert(key, found.clone());
        found
    }

    fn index(&self, now: Now) -> usize {
        let id = self.id_of(now);
        self.profiles
            .iter()
            .position(|(known, _)| *known == id)
            .expect("every profile that can apply is known")
    }
}

/// How many recordings `today` began so far.
fn starts(today: &Today) -> usize {
    today
        .did()
        .iter()
        .filter(|did| matches!(did, Did::Start | Did::StartSecret))
        .count()
}

/// What was compared.
#[derive(Debug, Default)]
struct Counted {
    held: usize,
    tapped: usize,
    locked: usize,
    changes: usize,
    another_profile: usize,
    /// Where the name would be wrong without the key that holds the recording.
    by_the_key: usize,
    /// Where only the key that ends it later decides.
    by_a_later_key: usize,
    differ: Vec<String>,
}

/// The ways the recording of `today` can end from `ms` on that `taken`
/// says, begun with `start`, against what its pill names then.
fn compare(
    world: &World,
    today: &Today,
    now: Now,
    start: Option<&DictationProfile>,
    ms: u64,
    down: &[&'static str],
    taken: impl FnMut(usize) -> Vec<usize>,
) -> Counted {
    let mut counted = Counted::default();
    let Some(ways) = today.ways_to_end(ms, down, taken) else {
        return counted;
    };
    for (way, end) in &ways.ends {
        match (ways.held, way == "let go") {
            (true, true) => counted.held += 1,
            (true, false) => counted.tapped += 1,
            (false, _) => counted.locked += 1,
        }
        let names = world.names_and_ends(now, start, &ways.asked, end);
        counted.another_profile += usize::from(names.another);
        counted.by_the_key += usize::from(names.without_key != names.ends_with);
        // A hold or instruction shortcut pressed again, or a command that
        // ends as one, means nothing in the profile of the application in
        // front: only that key, which nobody knows before it comes, keeps
        // the dictation in the profile it began in.
        let by_a_later_key = way != "let go"
            && matches!(end, EndChoice::Held(_) | EndChoice::Instruction(_))
            && !names.another;
        if names.named != names.ends_with && by_a_later_key {
            counted.by_a_later_key += 1;
        } else if names.named != names.ends_with {
            counted.differ.push(format!(
                "{now:?} from {:?}, {way} ({end:?}, asked {:?}): {names:?}",
                start.map(|own| &own.id),
                ways.asked,
            ));
        }
    }
    counted
}

#[test]
fn the_pill_names_the_profile_every_way_to_end_the_recording_ends_with() {
    let combos = [
        "ctrl+space",
        "ctrl+return",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "f5",
        "x",
    ];
    let mut numbers = Numbers(0x0911_5e1f);
    let mut all = Counted::default();
    for without in [
        &[][..],
        &["hold_ctrl_space"][..],
        &["hold_ctrl_space", "hold_ctrl_return"][..],
    ] {
        for active in [DEFAULT_PROFILE_ID, "notes"] {
            let world = World::new(without, active);
            let values: Vec<_> = (world.profiles.iter())
                .map(|(_, values)| values.clone())
                .collect();
            for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
                for _ in 0..SEQUENCES {
                    let mut now = Now {
                        app: numbers.below(APPS.len()),
                        auto: numbers.below(5) != 0,
                    };
                    // The profile that applies first is the one the harness
                    // starts with.
                    let mut today = Today::starting(
                        values[world.index(now)].clone(),
                        KeyPlatform::Macos,
                        library,
                        Leave::default(),
                    )
                    .only_ends();
                    today.feed(Switch(0, world.index(now)), &values);
                    let mut start = None;
                    let mut fed = Vec::new();
                    let mut down: Vec<&'static str> = Vec::new();
                    for key in random_keys(&mut numbers, &combos, true) {
                        let mut then = vec![(key, now)];
                        if numbers.below(2) == 0 {
                            let next = Now {
                                app: numbers.below(APPS.len()),
                                auto: now.auto ^ (numbers.below(6) == 0),
                            };
                            then.push((Switch(key.at() + 15, world.index(next)), next));
                            all.changes += 1;
                        }
                        for (key, next) in then {
                            let before = starts(&today);
                            today.feed(key, &values);
                            // A start that waited came before a change.
                            if starts(&today) != before {
                                start = world.start(now);
                            }
                            now = next;
                            fed.push(key);
                            match key {
                                Down(_, combo) => down.push(combo),
                                Up(_, combo) => down.retain(|held| *held != combo),
                                _ => {}
                            }
                            for later in [5, 200, 1000] {
                                let at = key.at() + later;
                                // Two of the ways at random; all of them would
                                // take minutes.
                                let two = |ways| vec![numbers.below(ways), numbers.below(ways)];
                                let counted =
                                    compare(&world, &today, now, start.as_ref(), at, &down, two);
                                all.held += counted.held;
                                all.tapped += counted.tapped;
                                all.locked += counted.locked;
                                all.another_profile += counted.another_profile;
                                all.by_the_key += counted.by_the_key;
                                all.by_a_later_key += counted.by_a_later_key;
                                all.differ.extend(counted.differ.into_iter().map(|differs| {
                                    format!("{library:?} {fed:?} +{later}: {differs}")
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "{} sequences: compared {} ends (let go {}, tapped first {}, locked {}), {} in another \
         profile than they began in, {} named by the key that holds them, {} left to a later \
         key, {} changes in front, {} differ",
        3 * 2 * 2 * SEQUENCES,
        all.held + all.tapped + all.locked,
        all.held,
        all.tapped,
        all.locked,
        all.another_profile,
        all.by_the_key,
        all.by_a_later_key,
        all.changes,
        all.differ.len(),
    );
    assert!(all.held > 50 && all.tapped > 20 && all.locked > 100);
    assert!(all.another_profile > 50 && all.by_the_key > 0);
    assert!(
        all.differ.is_empty(),
        "{} differences, the first ones:\n{}",
        all.differ.len(),
        (all.differ.iter().take(20).cloned().collect::<Vec<_>>()).join("\n")
    );
}
