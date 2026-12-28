//! The commands from outside in each circle of the workflow, the whole way
//! the app goes ([`Desk`]): a command does what its box in the circle the
//! dictation is in says, and where that circle has none, nothing.

use super::*;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

impl Desk {
    fn is_down(&self, combo: &str) -> bool {
        self.down.iter().any(|down| down.combo == combo)
    }

    /// The command `name` from outside, as `signal_handle` sends it.
    pub(in super::super) fn commanded(&mut self, name: &str) {
        let command = {
            let mut app = self.shared.app();
            let (kept, keys) = (app.kept(), app.keys());
            let values = ProfileValues::from_settings(&keys);
            let post_process = name == TOGGLE_POST_PROCESS;
            crate::workflow::commands::command(&kept, &values, post_process)
        };
        self.commanded_as(command);
    }

    /// `command`, read in whichever profile, as the coordinator gets it.
    fn commanded_as(&mut self, command: crate::workflow::commands::Command) {
        let name = command.name;
        let binding_id = command.binding_id.clone();
        let binding_id = binding_id.unwrap_or_else(|| name.to_string());
        self.comes_from_outside(binding_id, name, External::Command(command));
    }

    /// A toggle of DanyWhere's own field, as `signal_handle` sends it: the
    /// way every command went before the circle decided.
    pub(in super::super) fn toggled(&mut self, name: &str) {
        let kept = self.shared.app().kept();
        let post_process = name == TOGGLE_POST_PROCESS;
        let name = crate::workflow::commands::name_of(post_process);
        self.toggled_as(crate::workflow::commands::read(&kept.made, name));
    }

    /// [`Self::toggled`] with `command`, read in whichever profile.
    fn toggled_as(&mut self, command: crate::workflow::commands::Command) {
        match (command.binding_id, command.end) {
            (Some(binding_id), Some(end)) => {
                self.comes_from_outside(binding_id, command.name, External::Own(end));
            }
            _ => self.until(self.now + 40),
        }
    }

    fn comes_from_outside(&mut self, binding_id: String, name: &str, from: External) {
        self.until(self.now + 40);
        let input = InputEvent {
            binding_id,
            hotkey_string: name.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(from),
            received_at: self.at(),
            roles: Roles::default(),
        };
        self.command(Command::Input(input));
    }
}

const NAMES: [&str; 2] = [TOGGLE, TOGGLE_POST_PROCESS];

/// `settings` with the boxes of command `name` out of the circles
/// `removed` takes gone, as the page takes them away.
fn without(
    settings: &AppSettings,
    platform: KeyPlatform,
    name: &str,
    removed: impl Fn(u32) -> bool,
) -> AppSettings {
    let edits: Vec<Edit> = exits(settings, platform)
        .into_iter()
        .filter(|exit| exit.on == On::Command && exit.keys.as_deref() == Some(name))
        .filter(|exit| removed(exit.from))
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    assert!(!edits.is_empty());
    edited(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// A desk whose recording is in each circle a key leads to.
fn in_each_circle(settings: &AppSettings, platform: KeyPlatform) -> BTreeMap<u32, Desk> {
    let boxes = exits(settings, platform);
    let library = settings.keyboard_implementation;
    let mut found = BTreeMap::new();
    let mut open = vec![Desk::new(settings, platform, library)];
    for _ in 0..4 {
        for desk in std::mem::take(&mut open) {
            let at = desk.state.follow.circle().expect("in step");
            for exit in boxes.iter().filter(|exit| exit.from == at) {
                let keys = exit.keys.as_deref().unwrap_or_default();
                let mut next = desk.clone();
                match exit.on {
                    On::Press if desk.keys().iter().any(|one| one == keys) => next.press(keys),
                    On::Release if next.is_down(keys) => next.release(keys),
                    On::Time if next.is_down(keys) => next.until(next.now + HOLD_MS + 200),
                    _ => continue,
                }
                let circle = next.state.follow.circle().unwrap_or(REST);
                if next.records() && !found.contains_key(&circle) {
                    next.did();
                    found.insert(circle, next.clone());
                    open.push(next);
                }
            }
        }
    }
    found
}

/// Each system with each library that reports keys.
fn with_keys(check: impl Fn(KeyPlatform, &AppSettings, &str)) {
    everywhere(|platform, library, name| {
        if library != KeyboardImplementation::None {
            check(platform, &factory(platform, library), name);
        }
    });
}

#[test]
fn a_command_taken_away_in_one_circle_does_nothing_there_and_ends_in_the_others() {
    let looked_at = std::cell::Cell::new(0);
    with_keys(|platform, settings, system| {
        let circles: Vec<u32> = in_each_circle(settings, platform).into_keys().collect();
        assert!(circles.len() > 1, "{system}: {circles:?}");
        for name in NAMES {
            for gone in &circles {
                let changed = without(settings, platform, name, |from| from == *gone);
                for (circle, desk) in in_each_circle(&changed, platform) {
                    let what = format!("{system}: {name} gone in {gone}, in {circle}");
                    for other in NAMES {
                        let mut desk = desk.clone();
                        desk.commanded(other);
                        let stays = circle == *gone && name == other;
                        assert_eq!(desk.records(), stays, "{what}: {other}");
                        assert_eq!(desk.did().is_empty(), stays, "{what}: {other}");
                        if stays {
                            // The recording goes on as if nothing had come.
                            assert_eq!(desk.state.follow.circle(), Some(circle), "{what}");
                            desk.commanded(NAMES[usize::from(name == TOGGLE)]);
                            assert!(!desk.records(), "{what}: the other command ends it");
                            looked_at.set(looked_at.get() + 1);
                        }
                    }
                }
            }
        }
    });
    assert!(looked_at.get() > 0);
}

#[test]
fn a_command_left_only_at_rest_starts_and_ends_nothing() {
    with_keys(|platform, settings, system| {
        let changed = without(settings, platform, TOGGLE, |from| from != REST);
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        desk.commanded(TOGGLE);
        assert_eq!(desk.did(), ["start_recording"], "{system}");
        desk.commanded(TOGGLE);
        assert!(desk.records() && desk.did().is_empty(), "{system}");
        desk.commanded(TOGGLE_POST_PROCESS);
        assert!(!desk.records(), "{system}");
    });
}

#[test]
fn a_command_taken_away_at_rest_starts_nothing_and_ends_a_recording() {
    with_keys(|platform, settings, system| {
        let changed = without(settings, platform, TOGGLE, |from| from == REST);
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        desk.commanded(TOGGLE);
        assert!(!desk.records() && desk.did().is_empty(), "{system}");
        for (circle, mut desk) in in_each_circle(&changed, platform) {
            desk.commanded(TOGGLE);
            assert!(!desk.records(), "{system}: in {circle}");
        }
        // While a dictation is at work it isn't remembered as a start.
        let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
        desk.busy = true;
        desk.commanded(TOGGLE_POST_PROCESS);
        desk.commanded(TOGGLE_POST_PROCESS);
        desk.did();
        desk.commanded(TOGGLE);
        desk.finish();
        assert!(!desk.records() && desk.did().is_empty(), "{system}");
    });
}

/// A dictation begun while the one before was at work: the run doesn't
/// follow it, but its circle is known by what runs.
#[test]
fn a_command_taken_away_does_nothing_in_a_dictation_begun_while_another_was_at_work() {
    with_keys(|platform, settings, system| {
        let mut desk = Desk::new(settings, platform, settings.keyboard_implementation);
        desk.commanded(TOGGLE);
        let free = desk.state.follow.circle().expect("in step");
        for (gone, stays) in [(free, true), (REST, false)] {
            let changed = without(settings, platform, TOGGLE, |from| from == gone);
            let mut desk = Desk::new(&changed, platform, changed.keyboard_implementation);
            desk.busy = true;
            desk.commanded(TOGGLE_POST_PROCESS);
            desk.commanded(TOGGLE_POST_PROCESS);
            desk.commanded(TOGGLE_POST_PROCESS);
            if stays {
                // It wouldn't end the dictation remembered, so it doesn't
                // take it back either.
                desk.commanded(TOGGLE);
            }
            desk.finish();
            assert!(desk.records(), "{system}: the one remembered starts");
            desk.commanded(TOGGLE);
            assert_eq!(desk.records(), stays, "{system}: gone in {gone}");
            desk.commanded(TOGGLE_POST_PROCESS);
            assert!(!desk.records(), "{system}: gone in {gone}");
        }
    });
}

/// A held key keeps the keys in the profile it began in, while the app reads
/// a command in the one in use: the circle of the recording still decides,
/// and where it has the command, the end is the one read, as before.
#[test]
fn a_command_read_in_another_profile_goes_by_the_circle_of_the_recording() {
    with_keys(|platform, settings, system| {
        let library = settings.keyboard_implementation;
        let mut other = ProfileValues::from_settings(settings);
        other.start_keys[0].id = "another".to_string();
        let made = crate::workflow::from_lists(&other, HOLD_MS, platform, library);
        let circles: Vec<u32> = in_each_circle(settings, platform).into_keys().collect();
        for name in NAMES {
            let read = crate::workflow::commands::read(&made, name);
            assert!(read.binding_id.is_some() && read.end.is_some());
            for (circle, desk) in in_each_circle(settings, platform) {
                let mut desks = [desk.clone(), desk];
                desks[0].toggled_as(read.clone());
                desks[1].commanded_as(read.clone());
                let [before, now] = &mut desks;
                assert_eq!(seen(before), seen(now), "{system}: {name} in {circle}");
                assert!(!now.records(), "{system}: {name} in {circle}");
            }
            for gone in &circles {
                let changed = without(settings, platform, name, |from| from == *gone);
                let mut desk = in_each_circle(&changed, platform).remove(gone).unwrap();
                desk.commanded_as(read.clone());
                assert!(desk.records(), "{system}: {name} gone in {gone}");
                assert!(desk.did().is_empty(), "{system}: {name} gone in {gone}");
            }
        }
    });
}

/// Settings with `values` as the defaults and `other` as the second
/// profile's, stored as they are on `platform`.
fn holding(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    values: &ProfileValues,
    other: &ProfileValues,
) -> AppSettings {
    let mut settings = factory(platform, library);
    values.apply_to(&mut settings);
    settings.default_values = Some(values.clone());
    let work = settings.profiles.iter_mut().find(|one| one.id == WORK);
    work.expect("the second profile").values = other.clone();
    stored::settle(&mut settings, platform, None);
    settings
}

/// What there is to compare after a step.
fn seen(desk: &mut Desk) -> (Vec<String>, Vec<String>, bool, u32, Vec<String>) {
    let (did, reached) = (desk.did(), desk.reached());
    (did, reached, desk.records(), desk.circle(), desk.keys())
}

/// One step in both, the commands the way they went before
/// ([`Desk::toggled`]) in the first and the way they go now in the second;
/// what it was.
fn both(numbers: &mut Numbers, desks: &mut [Desk; 2], keys: &[String]) -> String {
    let key = keys[numbers.below(keys.len())].clone();
    let down = desks[0].is_down(&key);
    let waits = [20, HOLD_MS + 100][numbers.below(2)];
    match numbers.below(16) {
        0..=5 => {
            let name = NAMES[numbers.below(2)];
            desks[0].toggled(name);
            desks[1].commanded(name);
            name.to_string()
        }
        6..=10 => {
            for desk in desks {
                if down {
                    desk.release(&key);
                } else {
                    desk.press(&key);
                }
            }
            format!("{key} {}", if down { "up" } else { "down" })
        }
        11 | 12 => {
            for desk in desks {
                desk.until(desk.now + waits);
            }
            format!("{waits} ms")
        }
        13 => {
            for desk in desks {
                desk.escape();
            }
            "escape".to_string()
        }
        // With a key down the app keeps the profile (`app_profiles::HeldKey`),
        // which the desk doesn't.
        14 if !keys.iter().any(|key| desks[0].is_down(key)) => {
            let to = [None, Some(WORK)][numbers.below(2)];
            for desk in desks {
                desk.profile(to);
            }
            format!("profile {to:?}")
        }
        14 => "nothing".to_string(),
        _ => {
            let work = desks[0].state.stage == Stage::Processing;
            // A command remembered started outside the run before.
            let pending = &mut desks[0].state.pending_press;
            if let Some(pending) = pending.as_mut().filter(|_| work) {
                pending.command = None;
            }
            for desk in desks {
                if work {
                    desk.finish();
                } else {
                    desk.busy = !desk.busy;
                }
            }
            format!("the dictation at work: {}", !work)
        }
    }
}

/// Workflows nobody changed: every command does what it did before the
/// circle decided, in any order of commands, keys, waits, Escape, changes
/// of the profile and dictations at work.
#[test]
fn in_workflows_nobody_changed_the_commands_do_as_before() {
    let mut numbers = Numbers(657);
    let (mut commands, mut ended, mut compared) = (0, 0, 0);
    let here = crate::settings::system_platform();
    let each = workflow_proof::cases();
    let known = |of: &&workflow_proof::Case| here != KeyPlatform::Linux || of.platform == here;
    let each: Vec<_> = each.iter().filter(known).collect();
    for (nr, case) in each.iter().enumerate() {
        // Every case takes minutes; the ones left out differ in the lists.
        if !case.main && nr % 4 != 0 {
            continue;
        }
        // Another case's lists beside it, of the same system and library.
        let mut others = each.iter().cycle().skip(nr + 1);
        let other = others.find(|one| one.platform == case.platform && one.library == case.library);
        let other = other.expect("at least itself");
        let settings = holding(case.platform, case.library, &case.values, &other.values);
        let boxes = |values: &ProfileValues| {
            crate::workflow::from_lists(values, HOLD_MS, case.platform, case.library)
        };
        let mut keys: Vec<String> = [&case.values, &other.values]
            .into_iter()
            .flat_map(|values| boxes(values).workflow.exits)
            .filter(|exit| exit.on == On::Press)
            .filter_map(|exit| exit.keys)
            .filter(|keys| keys != crate::workflow::OTHER_KEY)
            .collect();
        keys.push("x".to_string());
        keys.sort();
        keys.dedup();
        let mut desk = Desk::new(&settings, case.platform, case.library);
        desk.may_be_taken_off = true;
        for _ in 0..2 {
            let mut desks = [desk.clone(), desk.clone()];
            let mut said = Vec::new();
            for _ in 0..30 {
                let recorded = desks[0].records();
                let step = both(&mut numbers, &mut desks, &keys);
                let by_command = NAMES.contains(&step.as_str());
                said.push(step);
                let [before, now] = &mut desks;
                assert_eq!(
                    seen(before),
                    seen(now),
                    "{} beside {}: {said:?}",
                    case.name,
                    other.name
                );
                compared += 1;
                commands += usize::from(by_command);
                ended += usize::from(by_command && recorded && !desks[0].records());
            }
        }
    }
    assert!(
        ended > 100,
        "{compared} steps, {commands} commands, {ended} ends"
    );
}

#[path = "workflow_commands_alone_tests.rs"]
mod alone;
