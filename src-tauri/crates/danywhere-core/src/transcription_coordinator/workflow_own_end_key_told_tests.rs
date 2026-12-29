//! Keys of their own as another app's hold on the keyboard leaves them:
//! what the overlay says of each against what the key does, a key that
//! comes widened to either side or as another box's binding, and keys that
//! are down before a recording begins or never heard going up.

use super::*;
use crate::key_lock::{way_out, Does, KeyLock};
use crate::key_sides::same_press;

const LOCKED: (KeyPlatform, KeyboardImplementation) =
    (KeyPlatform::Macos, KeyboardImplementation::Tauri);

fn on_macos() -> bool {
    systems_changed_here().contains(&KeyPlatform::Macos)
}

/// `keys` as the fallback asks the system for them: either side.
fn widened(keys: &str) -> String {
    keys.replace("_left", "").replace("_right", "")
}

/// What the fallback registers during a recording, by whether it gets
/// through, as `secure_input::plan_fallback_binding` and the registration
/// decide it.
fn through_the_fallback(
    settings: &AppSettings,
) -> (BTreeMap<String, ShortcutBinding>, Vec<String>) {
    let (platform, library) = LOCKED;
    let kept = workflow_for(rules_decide(), settings, platform, library);
    let starting =
        crate::start_keys::bindings_to_register(&settings.start_keys, &settings.hold_keys);
    let wanted = registered_now(starting, settings, true, REST, platform, library, &kept);
    let gets_through = |one: &ShortcutBinding| {
        let keys = widened(&one.current_binding);
        key_registration(&one.id, &keys, platform, library).registers()
            && library_takes(&keys, library)
    };
    let stopped = wanted
        .values()
        .filter(|one| !gets_through(one))
        .map(|one| one.id.clone())
        .collect();
    (wanted, stopped)
}

/// Drawings at random, with keys the system's shortcuts don't take at rest
/// (F9), not at all (fn) or without their side: in every circle whose
/// recording shows, an end that comes is never told, one that doesn't is
/// told, and nothing else is told as an end.
#[test]
fn the_overlay_tells_exactly_the_ends_that_dont_come() {
    if !on_macos() {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = lists(platform, library);
    let mut numbers = Numbers(0x0b5e_2026_1224);
    let starts = ["ctrl+f11", "f9", "f10", "fn+f8", "ctrl_left+f7"];
    let ends = [
        "f9",
        "f10",
        "ctrl+f12",
        "fn+f12",
        "fn+f8",
        "ctrl_left+f7",
        "ctrl_right+f6",
        "ctrl+f11",
        "ctrl+return",
    ];
    let likes = [
        Like::End("ctrl+return"),
        Like::End("ctrl+shift+return"),
        Like::Release("ctrl+x"),
        Like::Instruction,
    ];
    let (mut drawings, mut come, mut told, mut wrong) = (0, 0, 0, Vec::new());
    for _ in 0..60 {
        let mut circles: Vec<Circle> = Vec::new();
        for _ in 0..1 + numbers.below(3) {
            let start = starts[numbers.below(starts.len())];
            if circles.iter().any(|(other, _)| *other == start) {
                continue;
            }
            let mut boxes: Vec<(&'static str, Like)> = Vec::new();
            for _ in 0..1 + numbers.below(3) {
                let key = ends[numbers.below(ends.len())];
                if boxes.iter().all(|(other, _)| *other != key) {
                    boxes.push((key, likes[numbers.below(likes.len())]));
                }
            }
            circles.push((start, boxes));
        }
        let kept = kept_of(&settings, platform);
        let edit = drawing(&kept, &circles);
        let Ok(drawn) = edited(&settings, DEFAULT_PROFILE_ID, &edit, platform) else {
            continue;
        };
        drawings += 1;
        let kept = kept_of(&drawn, platform);
        let (wanted, stopped) = through_the_fallback(&drawn);
        let values = ProfileValues::from_settings(&drawn);
        let at_rest = crate::workflow::registration::starts_of(&values, &kept);
        let does = Does::of(&wanted, &kept, Some(REST));
        let lock = KeyLock::of(&wanted, &at_rest, &does, &stopped, None);
        let workflow = &kept.made.workflow;
        let phases = phases_of(workflow);
        let drawn_ends: Vec<&Exit> = workflow
            .exits
            .iter()
            .filter(|exit| exit.from != REST && exit.on == On::Press)
            .filter(|exit| !matches!(phases.get(&exit.from), Some(Phase::Idle | Phase::Secret)))
            .filter(|exit| matches!(kept.made.origins.get(&exit.id), Some(Origin::Ends(_))))
            .collect();
        for exit in &drawn_ends {
            let keys = exit.keys.as_deref().unwrap_or_default();
            let comes = wanted
                .values()
                .any(|one| !stopped.contains(&one.id) && same_press(&one.current_binding, keys));
            let is_told = lock.ends.iter().any(|told| same_press(told, keys));
            if comes {
                come += 1;
            } else {
                told += 1;
            }
            if comes == is_told {
                wrong.push(format!("{circles:?}: {keys} comes {comes}, told {is_told}"));
            }
        }
        for keys in &lock.ends {
            let ends_one = |exit: &&&Exit| same_press(exit.keys.as_deref().unwrap_or(""), keys);
            if !drawn_ends.iter().any(|exit| ends_one(&exit)) {
                wrong.push(format!("{circles:?}: {keys} is told and ends nothing"));
            }
        }
        let mut named: Vec<&String> = lock.ends.iter().chain(&lock.others).collect();
        let all = named.len();
        named.sort();
        named.dedup();
        if named.len() != all {
            wrong.push(format!(
                "{circles:?}: named twice: {:?} {:?}",
                lock.ends, lock.others
            ));
        }
        // The way out is open exactly while an end is told.
        if way_out(&stopped, &does, "start_key:start") == lock.ends.is_empty() {
            wrong.push(format!("{circles:?}: the way out and what is told differ"));
        }
    }
    eprintln!("{drawings} drawings, {come} ends come, {told} are told");
    assert!(drawings > 15 && come > 0 && told > 0);
    none_wrong("what the overlay says", drawings, &wrong);
}

/// A key drawn for one side comes for either side while another app holds
/// the keyboard (the system's shortcuts know no side), and it still finds
/// its box, not the entry's first one.
#[test]
fn a_key_widened_to_either_side_ends_by_its_box() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    if !on_macos() {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let lists = lists(platform, library);
    let mut wrong = Vec::new();
    let mut tried = 0;
    for like in ["ctrl+return", "ctrl+shift+return"] {
        for end in [
            "ctrl_left+f12",
            "ctrl_right+f12",
            "shift_left+f9",
            "option_left+f7",
        ] {
            let circles = [("ctrl+f11", vec![(end, Like::End(like))])];
            let settings = with_circles(&lists, &circles, platform);
            let mut keyboard = Keyboard::new(&settings, platform, library);
            keyboard.press("ctrl+f11");
            keyboard.release("ctrl+f11");
            let (wanted, _) = through_the_fallback(&settings);
            let binding = wanted.values().find(|one| one.current_binding == end);
            let binding = binding.unwrap_or_else(|| panic!("{end} isn't asked for"));
            let id = crate::end_keys::end_id_of(&binding.id).expect("an end's");
            tried += 1;
            keyboard.now += 500;
            keyboard.edge();
            let hold = Duration::from_millis(HOLD_MS);
            let at = keyboard.at();
            let effect = keyboard
                .state
                .on_end_key_edge(id, &widened(end), true, hold, at);
            keyboard.took(effect);
            keyboard.state.settle_follow();
            if keyboard.phase().0 {
                wrong.push(format!(
                    "{end} like {like} ends nothing: {:?}",
                    keyboard.did
                ));
            }
        }
    }
    none_wrong("keys widened to either side", tried, &wrong);
}

/// The same key ends the recording in one circle and goes on to the
/// instruction in another; there its release counts as its release, also
/// where the press came for either side and the release names its side.
#[test]
fn a_key_widened_to_either_side_is_up_once_it_is_let_go_of() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    if !on_macos() {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let key = "ctrl_left+f12";
    let circles = [
        ("ctrl+f8", vec![(key, Like::End("ctrl+return"))]),
        ("ctrl+f11", vec![(key, Like::Instruction)]),
    ];
    let settings = with_circles(&lists(platform, library), &circles, platform);
    let (wanted, _) = through_the_fallback(&settings);
    let binding = wanted.values().find(|one| one.current_binding == key);
    let id = crate::end_keys::end_id_of(&binding.expect("asked for").id).expect("an end's");
    let mut keyboard = Keyboard::new(&settings, platform, library);
    keyboard.press("ctrl+f11");
    keyboard.release("ctrl+f11");
    let hold = Duration::from_millis(HOLD_MS);
    for (combo, pressed) in [(widened(key).as_str(), true), (key, false)] {
        keyboard.until(keyboard.now + HOLD_MS + 200);
        keyboard.edge();
        let at = keyboard.at();
        let effect = keyboard.state.on_end_key_edge(id, combo, pressed, hold, at);
        keyboard.took(effect);
        keyboard.state.settle_follow();
    }
    assert_eq!(keyboard.did, ["start_recording", "start_instruction"]);
    assert!(
        !keyboard.state.instruction_key_down(),
        "it still counts as down"
    );
}

/// A workflow nobody changed registers nothing under a box's binding, on
/// any system, with either library, and nothing registered for a recording
/// stays registered at rest.
#[test]
fn a_workflow_nobody_changed_has_no_binding_of_a_box() {
    let (mut looked, mut wrong) = (0, Vec::new());
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            let mut numbers = Numbers(0x0b0c_2026_1224);
            let stored = stored_on(platform, library);
            let base = ProfileValues::from_settings(&stored);
            for _ in 0..150 {
                let mut settings = stored.clone();
                random_values(&mut numbers, &base).apply_to(&mut settings);
                let settings = settled(settings, platform);
                let kept = workflow_for(rules_decide(), &settings, platform, library);
                let of = |recording| registered(&settings, &kept, platform, library, recording);
                looked += 1;
                for one in of(true) {
                    if one.id.contains("#box:") {
                        wrong.push(format!("{platform:?} {library:?}: {}", one.id));
                    }
                }
                if platform == KeyPlatform::Linux && of(true) != of(false) {
                    wrong.push(format!("{library:?}: Linux registers more in a recording"));
                }
            }
        }
    }
    none_wrong("workflows nobody changed", looked, &wrong);
}

/// Keys at random over drawings at random, with another app taking the
/// keyboard and letting go of it, keys down before the recording and keys
/// whose release nobody hears because nothing registers them any more: no
/// press both starts and ends a recording, starts and ends alternate, and
/// what is registered for a recording is gone at rest.
#[test]
fn each_recording_begins_once_and_ends_once() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    if !on_macos() {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = lists(platform, library);
    let mut numbers = Numbers(0x0ace_2026_1224);
    let (mut events, mut ended, mut wrong) = (0, 0, Vec::new());
    for round in 0..24 {
        let circles = random_circles(&mut numbers);
        let edit = drawing(&kept_of(&settings, platform), &circles);
        let Ok(drawn) = edited(&settings, DEFAULT_PROFILE_ID, &edit, platform) else {
            continue;
        };
        let free = Keyboard::new(&drawn, platform, library);
        let locked = Keyboard::locked(&drawn);
        for keyboard in [&free, &locked] {
            let at_rest: BTreeSet<&String> = keyboard.at_rest.iter().map(|one| &one.id).collect();
            for one in keyboard.recording.iter() {
                let for_a_recording = crate::end_keys::end_id_of(&one.id).is_some()
                    || crate::instruction_keys::instruction_id_of(&one.id).is_some();
                if for_a_recording && at_rest.contains(&one.id) {
                    wrong.push(format!("{circles:?}: {} stays at rest", one.id));
                }
            }
        }
        let mut keyboard = free.clone();
        let mut before: Vec<String> = Vec::new();
        for _ in 0..160 {
            events += 1;
            let wait = [0, 0, HOLD_MS + 50][numbers.below(3)];
            keyboard.until(keyboard.now + wait);
            let which = numbers.below(KEYS.len() + 1);
            let Some(key) = KEYS.get(which) else {
                let to = if keyboard.library == library {
                    &locked
                } else {
                    &free
                };
                keyboard.switch_to(to);
                keyboard.library = to.library;
                before.push(format!("to {:?}", to.library));
                continue;
            };
            let earlier = keyboard.did.len();
            if let Some(at) = keyboard.down.iter().position(|down| down.combo == *key) {
                let heard = keyboard.hears(key);
                let mine = keyboard.down[at].binding.clone();
                if heard.is_some() && heard == mine || keyboard.held_back.is_some() {
                    keyboard.release(key);
                    before.push(format!("{wait} ms, {key} up"));
                } else {
                    keyboard.down.remove(at);
                    before.push(format!("{wait} ms, {key} up unheard"));
                }
            } else {
                keyboard.press(key);
                before.push(format!("{wait} ms, {key}"));
                let new = &keyboard.did[earlier..];
                let starts = new.iter().any(|did| did.starts_with("start_recording"));
                if starts && new.iter().any(|did| did.starts_with("stop")) {
                    wrong.push(format!("round {round}: {key} starts and ends: {new:?}"));
                }
            }
        }
        let mut runs = false;
        for did in &keyboard.did {
            let begins = did == "start_recording" || did == "start_secret";
            let ends = did.starts_with("stop") || did == "discard_recording" || did == "cancel";
            if begins && runs || ends && !runs {
                let last = &before[before.len().saturating_sub(6)..];
                wrong.push(format!(
                    "round {round}: {did} while running {runs}, {last:?}"
                ));
                break;
            }
            runs = begins || runs && !ends;
            ended += usize::from(did.starts_with("stop"));
        }
        if runs != keyboard.phase().0 {
            wrong.push(format!(
                "round {round}: runs {runs}, phase {:?}",
                keyboard.phase()
            ));
        }
    }
    eprintln!("{events} keys, {ended} recordings ended");
    assert!(ended > 0);
    none_wrong("recordings", events, &wrong);
}
