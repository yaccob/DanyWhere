//! A start key pressed while the dictation before it is still worked on: it
//! is remembered, and means what it means where it was pressed. Also where
//! the profile changes before the key goes up, to one that has no such
//! key: the application in front changes, or the person picks another
//! profile, which is the same to the shortcuts. The key's release still
//! comes, so nothing goes on without it.

use super::*;

/// A key that only the profile it is pressed in has.
const ONLY_HERE: &str = "ctrl+f7";

/// How the key drives the recording it starts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    /// The factory's start and hold key: a tap runs on.
    Either,
    /// A box records while it is held.
    Held,
    /// Held for a spoken instruction.
    Instructs,
    /// A box records until another key ends it.
    Tapped,
    /// The same, and letting go of it leads on within that recording.
    LeadsOn,
}

impl Key {
    /// Whether its recording runs on without it, however long it was held.
    fn needs_no_hold(self) -> bool {
        matches!(self, Key::Tapped | Key::LeadsOn)
    }
}

/// The profile the key is pressed in has it, the other one hasn't; `states`:
/// which of the two have a circle without a recording beside rest.
fn settings_with(
    key: Key,
    pressed_in: &str,
    other: &str,
    states: (bool, bool),
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let factory = factory(platform, library);
    let known = known(&factory, platform);
    let new = Target::New(5);
    let let_go = |like: &Exit| {
        let Edit::AddExit {
            from,
            keys,
            ms,
            to,
            steps,
            like,
            ..
        } = ending(new, ONLY_HERE, REST_, like)
        else {
            unreachable!()
        };
        Edit::AddExit {
            from,
            on: On::Release,
            keys,
            ms,
            to,
            steps,
            like,
        }
    };
    let starts = |action| doing(exit(REST_, On::Press, ONLY_HERE, new), &[action]);
    let mut here = match key {
        Key::Either => vec![Edit::RenameKey {
            from: known.key.clone(),
            to: ONLY_HERE.to_string(),
        }],
        Key::Held => vec![starts(Action::StartRecording), let_go(&known.end)],
        Key::Instructs => {
            let spoken = spoken_end(&factory, platform).expect("an instruction's end");
            vec![starts(Action::StartInstruction), let_go(&spoken)]
        }
        Key::Tapped => vec![doing(
            exit(REST_, On::Press, ONLY_HERE, Target::Circle(known.free)),
            &[Action::StartRecording],
        )],
        Key::LeadsOn => vec![
            starts(Action::StartRecording),
            exit(new, On::Release, ONLY_HERE, Target::Circle(known.free)),
        ],
    };
    let switch = [
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, REST_),
    ];
    if states.0 {
        here.extend(switch.clone());
    }
    let mut there = vec![Edit::SetHoldMs { ms: 700 }];
    if states.1 {
        there.extend(switch);
    }
    let settings = edited(&factory, WORK, vec![Edit::SetHoldMs { ms: 600 }], platform);
    let settings = edited(&settings, other, there, platform);
    let settings = edited(&settings, pressed_in, here, platform);
    // A key of the lists renamed in the defaults goes along into a profile
    // that has it from there: there it gets its name back.
    let has_it = |settings: &AppSettings| {
        let profile = settings.profiles.iter().find(|one| one.id == other);
        let keys = crate::app_profiles::with_values(settings, profile.map(|one| &one.values));
        let mut exits = exits(&keys, platform).into_iter();
        exits.any(|exit| exit.keys.as_deref() == Some(ONLY_HERE))
    };
    if !has_it(&settings) {
        return settings;
    }
    let back = Edit::RenameKey {
        from: ONLY_HERE.to_string(),
        to: known.key,
    };
    let settings = edited(&settings, other, vec![back], platform);
    assert!(!has_it(&settings), "only the one profile has the key");
    settings
}

impl Desk {
    /// `combo` goes up; where it was taken off while down, nobody hears it.
    fn goes_up(&mut self, combo: &str) {
        if self.keys().iter().any(|key| identical_press(key, combo)) {
            return self.release(combo);
        }
        self.until(self.now + 5);
        self.down.retain(|down| down.combo != combo);
        self.until(self.now + RELEASE_GRACE.as_millis() as u64 + 1);
    }

    /// Whether a dictation begins and ends with the key as ever.
    fn dictates_with(&mut self, how: Key) -> bool {
        self.did();
        self.press(ONLY_HERE);
        let records = self.records();
        self.until(self.now + 2 * HOLD_MS);
        self.release(ONLY_HERE);
        let runs_on = self.records();
        if runs_on {
            self.command(Command::Cancel);
        }
        records && runs_on == how.needs_no_hold()
    }
}

/// [`settings_with`], made once for all the tests here: making the
/// workflows takes far longer than playing them.
fn kept_settings(
    key: Key,
    pressed_in: &str,
    other: &str,
    states: (bool, bool),
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<AppSettings> {
    static MADE: Mutex<BTreeMap<String, Arc<AppSettings>>> = Mutex::new(BTreeMap::new());
    let name = format!("{key:?} {pressed_in} {states:?} {platform:?} {library:?}");
    // A test that failed while making one leaves the others as they are.
    let mut made = MADE.lock().unwrap_or_else(|failed| failed.into_inner());
    let make = || {
        Arc::new(settings_with(
            key, pressed_in, other, states, platform, library,
        ))
    };
    made.entry(name).or_insert_with(make).clone()
}

/// Plays `each` with every kind of key, from each profile into the other,
/// with and without circles between recordings in either: the desk with a
/// dictation at work, the profile the key is in and the other one.
fn from_each_profile(
    each: impl Fn((Key, bool), &mut Desk, Option<&str>, Option<&str>) -> Vec<String>,
) {
    let wrong = std::cell::RefCell::new(Vec::new());
    let count = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for key in [
            Key::Either,
            Key::Held,
            Key::Instructs,
            Key::Tapped,
            Key::LeadsOn,
        ] {
            for (here, there) in [(None, Some(WORK)), (Some(WORK), None)] {
                for states in [(false, false), (true, false), (false, true), (true, true)] {
                    let id = |layer: Option<&'static str>| layer.unwrap_or(DEFAULT_PROFILE_ID);
                    let settings =
                        kept_settings(key, id(here), id(there), states, platform, library);
                    // A box's own key for an instruction as every other
                    // (`workflow::roles`).
                    let remembered = true;
                    let mut locks = vec![false];
                    if (platform, library)
                        == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
                    {
                        locks.push(true);
                    }
                    for locked in locks {
                        let mut desk = if locked {
                            Desk::locked(&settings)
                        } else {
                            Desk::new(&settings, platform, library)
                        };
                        // The dictation before it, in the other profile, by
                        // a command: not every key comes while another app
                        // holds the keys.
                        desk.profile(there);
                        desk.busy = true;
                        desk.commanded(crate::workflow::TOGGLE);
                        desk.commanded(crate::workflow::TOGGLE);
                        assert!(desk.state.stage == Stage::Processing, "{name}");
                        desk.profile(here);
                        desk.did();
                        desk.reached();
                        count.set(count.get() + 1);
                        let what = format!(
                            "{name}, locked {locked}, {key:?} in {}, states {states:?}",
                            id(here)
                        );
                        let differs = each((key, remembered), &mut desk, here, there);
                        wrong
                            .borrow_mut()
                            .extend(differs.into_iter().map(|one| format!("{what}: {one}")));
                    }
                }
            }
        }
    });
    let wrong = wrong.into_inner();
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        count.get(),
        wrong[..wrong.len().min(12)].join("\n")
    );
}

/// The key goes up while the dictation before it is still worked on: a hold
/// is over, nothing starts with the end of that work, the key is let go of,
/// typed in the other profile again, and works at once back in its own.
#[test]
fn a_hold_let_go_of_in_another_profile_during_the_work_starts_nothing() {
    from_each_profile(|(key, _), desk, here, there| {
        let mut wrong = Vec::new();
        desk.press(ONLY_HERE);
        desk.profile(there);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.goes_up(ONLY_HERE);
        if desk.keys().iter().any(|one| one == ONLY_HERE) {
            wrong.push("still registered in the other profile".to_string());
        }
        desk.busy = false;
        desk.finish();
        if key.needs_no_hold() {
            // A start that needs no hold is one all the same.
            if !desk.records() {
                wrong.push("the tapped start is gone".to_string());
            }
            desk.command(Command::Cancel);
        } else if desk.records() {
            wrong.push("a recording runs with no key down".to_string());
            desk.command(Command::Cancel);
        }
        desk.reached();
        desk.tap(ONLY_HERE);
        if desk.reached() != [ONLY_HERE] {
            wrong.push("not typed in the other profile".to_string());
        }
        desk.profile(here);
        if !desk.dictates_with(key) {
            wrong.push("the next press is swallowed".to_string());
        }
        wrong
    });
}

/// The key is still down when that work ends: the recording it asked for
/// begins, and letting go of the key ends it.
#[test]
fn a_hold_let_go_of_in_another_profile_after_the_work_ends_its_recording() {
    from_each_profile(|(key, remembered), desk, here, there| {
        if key.needs_no_hold() {
            return Vec::new();
        }
        let mut wrong = Vec::new();
        desk.press(ONLY_HERE);
        desk.profile(there);
        desk.busy = false;
        desk.finish();
        if desk.records() != remembered {
            wrong.push("the remembered recording doesn't begin".to_string());
        }
        desk.until(desk.now + 2 * HOLD_MS);
        desk.goes_up(ONLY_HERE);
        let did = desk.did();
        if desk.records() {
            wrong.push(format!("the recording runs on without its key: {did:?}"));
            desk.command(Command::Cancel);
        } else if remembered && (did.len() != 2 || !did[1].starts_with("stop_recording")) {
            wrong.push(format!("not begun and ended once: {did:?}"));
        }
        if desk.keys().iter().any(|one| one == ONLY_HERE) {
            wrong.push("still registered in the other profile".to_string());
        }
        desk.profile(here);
        if !desk.dictates_with(key) {
            wrong.push("the next press is swallowed".to_string());
        }
        wrong
    });
}

/// A key held during the work on the text before starts and ends, once that
/// is done, what it starts and ends at rest.
#[test]
fn a_remembered_hold_starts_and_ends_what_it_does_at_rest() {
    from_each_profile(|(key, _), desk, _, _| {
        if key.needs_no_hold() {
            return Vec::new();
        }
        desk.press(ONLY_HERE);
        desk.busy = false;
        desk.finish();
        desk.until(desk.now + 2 * HOLD_MS);
        desk.goes_up(ONLY_HERE);
        let remembered = desk.did();
        desk.finish();
        desk.until(desk.now + 2 * HOLD_MS);
        desk.did();
        desk.press(ONLY_HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.goes_up(ONLY_HERE);
        let at_rest = desk.did();
        if remembered.last() == at_rest.last() && !desk.records() {
            return Vec::new();
        }
        vec![format!("{remembered:?}, at rest {at_rest:?}")]
    });
}

/// The same where the profile changes only once that recording runs.
#[test]
fn a_remembered_hold_ends_with_its_key_though_the_profile_changes_in_it() {
    from_each_profile(|(key, remembered), desk, here, there| {
        if key.needs_no_hold() {
            return Vec::new();
        }
        let mut wrong = Vec::new();
        desk.press(ONLY_HERE);
        desk.busy = false;
        desk.finish();
        desk.profile(there);
        desk.until(desk.now + 2 * HOLD_MS);
        desk.goes_up(ONLY_HERE);
        let did = desk.did();
        if desk.records() || did.len() != if remembered { 2 } else { 0 } {
            wrong.push(format!("not begun and ended once: {did:?}"));
            desk.command(Command::Cancel);
        }
        desk.profile(here);
        if !desk.dictates_with(key) {
            wrong.push("the next press is swallowed".to_string());
        }
        wrong
    });
}

/// A start key let go of again before its hold time is a tap in the other
/// profile too: its recording runs on until an end.
#[test]
fn a_tap_let_go_of_in_another_profile_starts_and_runs_on() {
    from_each_profile(|(key, _), desk, _, there| {
        if key != Key::Either && !key.needs_no_hold() {
            return Vec::new();
        }
        let mut wrong = Vec::new();
        desk.press(ONLY_HERE);
        desk.profile(there);
        desk.goes_up(ONLY_HERE);
        desk.busy = false;
        desk.finish();
        desk.until(desk.now + 2 * HOLD_MS);
        let locked = desk.state.is_recording_locked();
        if !locked || desk.did() != [STARTS] {
            wrong.push("a tap doesn't start a recording that runs on".to_string());
        }
        if !a_key_ends_it(desk) {
            wrong.push("no key ends it".to_string());
        }
        wrong
    });
}

/// A profile's workflow may have a hold time of its own: what a press
/// remembered during the work before it is, a tap or a hold, goes by that
/// one, let go of during that work or once its recording runs.
#[test]
fn a_remembered_press_is_a_hold_from_its_workflows_hold_time_on() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let own_ms = 3 * HOLD_MS;
        let own = vec![Edit::SetHoldMs { ms: own_ms }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let key = known(&settings, platform).key;
        for (ms, is_hold) in [(2 * HOLD_MS, false), (own_ms + 50, true)] {
            for during in [true, false] {
                let name = format!("{name}, {ms} ms, let go of during the work: {during}");
                let mut desk = Desk::new(&settings, platform, library);
                desk.profile(Some(WORK));
                desk.busy = true;
                desk.tap(&key);
                desk.tap(&key);
                desk.did();
                desk.press(&key);
                if !during {
                    desk.finish();
                }
                desk.until(desk.now + ms);
                desk.release(&key);
                if during {
                    desk.finish();
                }
                assert_eq!(desk.records(), !is_hold, "{name}");
                assert_eq!(
                    desk.did().len(),
                    [1, 2 * usize::from(!during)][usize::from(is_hold)],
                    "{name}"
                );
            }
        }
    });
}

/// A box that records while its key is held ends as drawn however soon the
/// key goes up: a remembered press of it is never discarded as too short.
#[test]
fn a_remembered_press_of_a_held_box_ends_as_drawn_however_short() {
    from_each_profile(|(key, _), desk, _, _| {
        if key != Key::Held {
            return Vec::new();
        }
        desk.press(ONLY_HERE);
        desk.busy = false;
        desk.finish();
        desk.release(ONLY_HERE);
        let did = desk.did();
        let ended = did.len() == 2 && did[1].starts_with("stop_recording");
        (!ended).then(|| format!("{did:?}")).into_iter().collect()
    });
}

/// A key pressed in the other profile means nothing in this one, whose
/// keys apply again for the first time while a press waits there: letting
/// go of it leads out of no circle here.
#[test]
fn a_key_of_a_press_that_waits_leads_nowhere_in_a_workflow_it_wasnt_pressed_in() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let key = known(&settings, platform).key;
        // Every release of the key that leads to rest leads to another state.
        let there = exits(&settings, platform);
        let waits = |circle: u32| crate::workflow::complete::testing::rests(&there, circle);
        let releases = there.iter().filter(|exit| {
            let to_rest = exit.to == REST && waits(exit.from);
            exit.on == On::Release && to_rest && exit.keys.as_ref() == Some(&key)
        });
        let mut edits: Vec<Edit> = releases
            .map(|release| Edit::SetTarget {
                exit: release.id.clone(),
                to: TWO,
            })
            .collect();
        if edits.is_empty() {
            // Nothing waits before rest where the coordinator decides.
            edits.push(exit(REST_, On::Release, &key, TWO));
        }
        edits.push(exit(TWO, On::Press, SWITCH, REST_));
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.profile(Some(WORK));
        desk.busy = true;
        desk.tap(&key);
        desk.tap(&key);
        desk.press(&key);
        desk.profile(None);
        desk.release(&key);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// While a press waits nothing else is taken, a hold time neither: the
/// circle it was made in stays until its recording begins.
#[test]
fn a_hold_time_waits_for_a_remembered_press() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let (three, recording) = (Target::New(3), Target::New(5));
        let start = exit(TWO, On::Press, "ctrl+f8", recording);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Time, SWITCH, three),
            exit(three, On::Press, ONLY_HERE, REST_),
            doing(start, &[Action::StartRecording]),
            ending(recording, "e", REST_, &known.end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        desk.did();
        desk.press(SWITCH);
        let two = desk.circle();
        assert_ne!(two, REST, "{name}");
        desk.tap("ctrl+f8");
        desk.until(desk.now + 2 * HOLD_MS);
        assert_eq!(desk.circle(), two, "{name}: a start waits");
        desk.busy = false;
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
        desk.tap("e");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), REST, "{name}: where the end leads");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// While a dictation is worked on: the switch works at once, a start is
/// remembered and means what it means in the circle it was pressed in, and
/// nothing else is taken until then.
#[test]
fn keys_while_a_dictation_is_worked_on() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        let stop = stopped(&known, &settings, platform);
        assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{name}");
        desk.tap(SWITCH);
        let two = desk.circle();
        assert_ne!(two, REST, "{name}: at once");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(SWITCH);
        desk.tap("ctrl+f8");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), two, "{name}: one is remembered");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [stop], "{name}");
        assert_eq!(desk.circle(), two, "{name}: back where it began");
        desk.finish();
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// A key remembered at rest goes through the workflow too, so its end leads
/// where it is drawn.
#[test]
fn a_start_remembered_at_rest_ends_where_its_box_leads() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            Edit::SetTarget {
                exit: known.end.id.clone(),
                to: TWO,
            },
            exit(TWO, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(&known.key);
        desk.did();
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [stopped(&known, &settings, platform)], "{name}");
        assert_ne!(desk.circle(), REST, "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// A start that waited in another profile is over by no key: its microphone
/// doesn't open, or Escape drops it. The circle of the profile whose keys
/// apply by then goes on at once: the hold time of a key held in it passes.
#[test]
fn a_hold_time_passes_once_a_start_of_another_profile_is_over() {
    everywhere(|platform, library, name| {
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let start = known(&settings, platform).key;
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Time, SWITCH, THREE),
            exit(THREE, On::Press, ONLY_HERE, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        for opens in [false, true] {
            let name = format!("{name}, the microphone opens: {opens}");
            let mut desk = Desk::new(&settings, platform, library);
            desk.busy = true;
            desk.commanded(crate::workflow::TOGGLE);
            desk.commanded(crate::workflow::TOGGLE);
            desk.press(SWITCH);
            let two = desk.circle();
            assert_ne!(two, REST, "{name}");
            desk.profile(Some(WORK));
            desk.tap(&start);
            desk.profile(None);
            desk.shared.app().opens = opens;
            desk.did();
            desk.finish();
            if library != KeyboardImplementation::None {
                assert_eq!(desk.did()[0], STARTS, "{name}");
            }
            if desk.records() {
                desk.escape();
            }
            desk.until(desk.now + 2 * HOLD_MS);
            assert_ne!(desk.circle(), two, "{name}: held for long");
            assert_ne!(desk.circle(), REST, "{name}");
        }
    });
}

// ---- the same key in both profiles, under ids of each -----------------------

/// The factory's keys, or its hold keys alone, in the defaults and in the
/// other profile, which has them under ids of its own, as one that made its
/// lists itself does.
fn with_ids_of_its_own(
    hold_keys_alone: bool,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let mut settings = factory(platform, library);
    settings.profiles.retain(|one| one.id != WORK);
    if hold_keys_alone {
        settings.start_keys.clear();
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        stored::settle(&mut settings, platform, None);
    }
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
        let starts = values.start_keys.iter_mut().map(|key| &mut key.id);
        for id in starts.chain(values.hold_keys.iter_mut().map(|key| &mut key.id)) {
            id.push_str("_there");
        }
    });
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// A desk with a dictation at work that commands began and ended.
fn while_one_is_worked_on(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Desk {
    let mut desk = Desk::new(settings, platform, library);
    desk.busy = true;
    desk.commanded(crate::workflow::TOGGLE);
    desk.commanded(crate::workflow::TOGGLE);
    desk.did();
    desk
}

/// The dictation is the profile's that applies as its recording begins, and
/// the app looks its end up there: letting go of the key ends it as that key
/// ends one there, not as no key does, which may send a text to a language
/// model the key's own end never sends.
#[test]
fn a_remembered_hold_ends_as_its_key_does_in_the_profile_its_dictation_is_of() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for alone in [false, true] {
            let settings = with_ids_of_its_own(alone, platform, library);
            let hold = settings.hold_keys[0].clone();
            // Where the profile changes, and the one the dictation is of.
            for (order, there) in [
                ("before it begins", true),
                ("before it begins and back", true),
                ("once it runs", false),
                ("never", false),
            ] {
                let name = format!("{name}, hold keys alone: {alone}, {order}");
                let mut desk = while_one_is_worked_on(&settings, platform, library);
                desk.press(&hold.shortcut);
                desk.until(desk.now + 2 * HOLD_MS);
                if there {
                    desk.profile(Some(WORK));
                }
                desk.finish();
                match order {
                    "before it begins and back" => desk.profile(None),
                    "once it runs" => desk.profile(Some(WORK)),
                    _ => {}
                }
                desk.release(&hold.shortcut);
                let id = format!("{}{}", hold.id, if there { "_there" } else { "" });
                let end = EndChoice::Held(id);
                let did = desk.did();
                assert_eq!(
                    did.last(),
                    Some(&format!("stop_recording as {end:?}")),
                    "{name}"
                );
                assert_eq!(desk.state.follow.differed, 0, "{name}");
            }
        }
    });
}

/// The same where nothing waits: the two profiles' workflows are drawn
/// alike, and a key pressed in one is that one's, whichever applied before.
#[test]
fn a_hold_ends_as_its_key_does_in_the_profile_it_is_pressed_in() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for alone in [false, true] {
            let settings = with_ids_of_its_own(alone, platform, library);
            let hold = settings.hold_keys[0].clone();
            let mut desk = Desk::new(&settings, platform, library);
            for (layer, its) in [(None, ""), (Some(WORK), "_there"), (None, "")] {
                desk.profile(layer);
                desk.press(&hold.shortcut);
                desk.until(desk.now + 2 * HOLD_MS);
                desk.release(&hold.shortcut);
                let end = EndChoice::Held(format!("{}{its}", hold.id));
                let ended = format!("stop_recording as {end:?}");
                let name = format!("{name}, hold keys alone: {alone}, in {layer:?}");
                assert_eq!(desk.did().last(), Some(&ended), "{name}");
            }
            assert_eq!(desk.state.follow.differed, 0, "{name}");
        }
    });
}

/// A second tap takes a remembered start back, also in a profile that has
/// the key under another id; so does a command given again.
#[test]
fn a_remembered_start_is_taken_back_in_a_profile_with_other_ids() {
    everywhere(|platform, library, name| {
        let mut settings = with_ids_of_its_own(false, platform, library);
        let key = known(&settings, platform).key;
        for states in [false, true] {
            if states {
                let switch = [
                    exit(REST_, On::Press, SWITCH, TWO),
                    exit(TWO, On::Press, SWITCH, REST_),
                ];
                for layer in [WORK, DEFAULT_PROFILE_ID] {
                    settings = edited(&settings, layer, switch.to_vec(), platform);
                }
            }
            let ways = [false, true];
            let ways = ways.iter().flat_map(|by| (1..=3).map(move |n| (*by, n)));
            let ways = ways.flat_map(|(by, n)| [(by, n, None), (by, n, Some(WORK))]);
            for (command, taps, there) in ways {
                if library == KeyboardImplementation::None && !command {
                    continue;
                }
                let mut desk = while_one_is_worked_on(&settings, platform, library);
                assert_eq!(desk.shared.app().kept().has_states(), states, "{name}");
                for tap in 0..taps {
                    desk.profile([None, there][tap % 2]);
                    if command {
                        desk.commanded(crate::workflow::TOGGLE);
                    } else {
                        desk.tap(&key);
                    }
                }
                desk.finish();
                let name =
                    format!("{name}, states: {states}, by a command: {command}, {taps}, {there:?}");
                assert_eq!(desk.records(), taps % 2 == 1, "{name}");
            }
        }
    });
}

/// Two boxes drawn in two profiles may have one name: the other profile's
/// key is another key all the same, and takes nothing back.
#[test]
fn another_key_under_the_same_name_takes_no_remembered_start_back() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let free = Target::Circle(known(&settings, platform).free);
        let start = |keys| {
            doing(
                exit(REST_, On::Press, keys, free),
                &[Action::StartRecording],
            )
        };
        let settings = edited(&settings, WORK, vec![start("ctrl+f8")], platform);
        let settings = edited(
            &settings,
            DEFAULT_PROFILE_ID,
            vec![start(ONLY_HERE)],
            platform,
        );
        let mut desk = while_one_is_worked_on(&settings, platform, library);
        let named = |desk: &Desk, keys: &str| {
            let app = desk.shared.app();
            let mut all = app.registered.values();
            let one = all.find(|one| one.current_binding == keys);
            one.map(|one| one.id.clone())
        };
        let here = named(&desk, ONLY_HERE);
        desk.tap(ONLY_HERE);
        desk.profile(Some(WORK));
        assert!(here.is_some() && here == named(&desk, "ctrl+f8"), "{name}");
        desk.tap("ctrl+f8");
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
    });
}

/// The microphone doesn't open just as the key goes up, whose release waits
/// out its grace: the key is up all the same, and no profile keeps it.
#[test]
fn a_key_let_go_of_as_its_remembered_start_is_refused_is_let_go_of() {
    from_each_profile(|_, desk, _, there| {
        desk.shared.app().opens = false;
        desk.press(ONLY_HERE);
        desk.until(desk.now + 2 * HOLD_MS);
        let binding = desk.binding_of(ONLY_HERE).expect("heard");
        if key_registration(
            &binding.id,
            ONLY_HERE,
            desk.shared.app().platform,
            KeyboardImplementation::HandyKeys,
        ) == KeyRegistration::TapThrough
        {
            return Vec::new();
        }
        desk.edge(&binding, ONLY_HERE, false);
        desk.down.clear();
        desk.busy = false;
        desk.finish();
        desk.until(desk.now + 2 * RELEASE_GRACE.as_millis() as u64);
        desk.profile(there);
        let there = desk.keys().iter().any(|one| one == ONLY_HERE);
        there
            .then(|| "still registered in the other profile".to_string())
            .into_iter()
            .collect()
    });
}

/// A start key whose box starts a spoken instruction that another press
/// ends: remembered, it starts however long it was down, as it does at
/// rest.
#[test]
fn a_remembered_instruction_that_needs_no_hold_starts_however_long_it_was_held() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let key = known(&settings, platform).key;
        let spoken = spoken_end(&settings, platform).expect("an instruction's end");
        let all = exits(&settings, platform);
        let pressed = |exit: &&Exit| {
            exit.from == REST && exit.on == On::Press && exit.keys.as_ref() == Some(&key)
        };
        let first = all.iter().find(pressed).expect("its press").id.clone();
        let new = Target::New(5);
        let edits = vec![
            Edit::SetSteps {
                exit: first.clone(),
                steps: vec![WorkflowStep::of(Action::StartInstruction)],
            },
            ending(new, &key, REST_, &spoken),
            Edit::SetTarget {
                exit: first,
                to: new,
            },
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        for ms in [HOLD_MS / 3, 3 * HOLD_MS] {
            let mut desk = while_one_is_worked_on(&settings, platform, library);
            desk.press(&key);
            desk.until(desk.now + ms);
            desk.release(&key);
            desk.finish();
            assert_eq!(desk.did(), ["start_instruction"], "{name}, {ms} ms");
            assert!(desk.state.is_recording_locked(), "{name}, {ms} ms");
        }
    });
}

/// The first start key of the lists where letting go of it only leads on in
/// its recording, with no hold time in between: remembered, it starts however
/// long it was down, as it does at rest, and only the same press or its
/// command again takes it back.
#[test]
fn a_remembered_start_that_needs_no_hold_starts_however_long_it_was_held() {
    let wrong = std::cell::RefCell::new(Vec::new());
    let count = std::cell::Cell::new(0);
    let check = |platform: KeyPlatform, library: KeyboardImplementation, name: &str| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let Factory { key, free, .. } = known(&settings, platform);
        let all = exits(&settings, platform);
        let pressed = |exit: &&Exit| {
            exit.from == REST && exit.on == On::Press && exit.keys.as_ref() == Some(&key)
        };
        let first = all.iter().find(pressed).expect("its press").id.clone();
        let new = Target::New(5);
        let leads_on = vec![
            exit(new, On::Release, &key, Target::Circle(free)),
            Edit::SetTarget {
                exit: first,
                to: new,
            },
        ];
        let one = edited(&settings, DEFAULT_PROFILE_ID, leads_on, platform);
        let switch = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, REST_),
        ];
        let more = edited(&one, DEFAULT_PROFILE_ID, switch, platform);
        type Then = fn(&mut Desk, &str);
        let again: [(&str, bool, Then); 4] = [
            ("nothing else", true, |_, _| ()),
            ("its command while it is down", false, |desk, key| {
                desk.commanded(crate::workflow::TOGGLE);
                desk.release(key);
            }),
            ("its command", false, |desk, key| {
                desk.release(key);
                desk.commanded(crate::workflow::TOGGLE);
            }),
            ("a second press", false, |desk, key| {
                desk.release(key);
                desk.press(key);
            }),
        ];
        for (settings, states) in [(&one, false), (&more, true)] {
            for ms in [HOLD_MS / 3, 3 * HOLD_MS] {
                for (what, starts, then) in again {
                    let mut desk = while_one_is_worked_on(settings, platform, library);
                    assert_eq!(desk.shared.app().kept().has_states(), states, "{name}");
                    desk.press(&key);
                    desk.until(desk.now + ms);
                    then(&mut desk, &key);
                    if starts {
                        desk.release(&key);
                    }
                    desk.finish();
                    count.set(count.get() + 1);
                    let did = desk.did();
                    if did != vec![STARTS; usize::from(starts)] {
                        let states = if states { "with" } else { "without" };
                        wrong.borrow_mut().push(format!(
                            "{name}, {states} a second state, {ms} ms, then {what}: {did:?}"
                        ));
                    }
                }
            }
        }
    };
    DecidedBy::Coordinator.while_it_decides(|| everywhere(check));
    let wrong = wrong.into_inner();
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        count.get(),
        wrong.join("\n")
    );
}

#[path = "workflow_orders_tests.rs"]
mod orders;
