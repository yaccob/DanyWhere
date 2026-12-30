//! A workflow a person changed on the page "Workflow" while another app
//! holds the keys (macOS Secure Input): the shortcuts come through the
//! system's (Tauri's) instead of handy-keys, and each key does what the
//! same workflow says, in the defaults and in a profile. What the system's
//! shortcuts can't have (a key without Ctrl, Alt or Cmd at rest, Fn) or don't
//! report then (a letter without Ctrl or Cmd) isn't registered; no key a
//! person took away comes back.

use super::*;
use crate::key_combo::rules::heard_under_secure_input;
use crate::workflow::edit::Target;
use crate::workflow::{Action, Step};

const WORK: &str = "profile_1795300000001";

/// The keys of the lists: two start shortcuts, a hold shortcut alone and an
/// end shortcut of its own beside the first start shortcut's.
fn lists() -> AppSettings {
    let mut lists = stored_on(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    lists.start_keys = vec![start("start", "ctrl+space"), start("gone", "alt+d")];
    lists.hold_keys = vec![end("x", "ctrl+x"), end("typed", "f7")];
    lists.end_keys = vec![end("press", "ctrl+space"), end("enter", "ctrl+return")];
    let mut settings = settled(lists, KeyPlatform::Macos);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles.push(work);
    stored::settle(&mut settings, KeyPlatform::Macos, None);
    settings
}

/// The keys that apply in `layer`.
fn keys_of_layer(settings: &AppSettings, layer: &str) -> AppSettings {
    let profile = settings.profiles.iter().find(|one| one.id == layer);
    crate::app_profiles::with_values(settings, profile.map(|one| &one.values))
}

fn exits(settings: &AppSettings, layer: &str) -> Vec<crate::workflow::Exit> {
    let now = keys_of_layer(settings, layer);
    KeptWorkflows::default()
        .of(&now, KeyPlatform::Macos, now.keyboard_implementation)
        .made
        .workflow
        .exits
        .clone()
}

/// The three changes in `layer`: the start box on ⌥D taken away, the end on
/// ⌃↩ moved to ⌃F10 (with `end_keys` another key) with its release, and a start
/// box added at rest on `added`, whose recording ends by the same key.
fn changed(layer: &str, end_keys: &str, added: &str) -> AppSettings {
    let mut settings = lists();
    let before = exits(&settings, layer);
    let gone = before
        .iter()
        .find(|exit| exit.from == REST && exit.keys.as_deref() == Some("alt+d"))
        .expect("the second start box");
    let mut edits: Vec<Edit> = before
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+return"))
        .map(|exit| Edit::SetEvent {
            exit: exit.id.clone(),
            on: exit.on.clone(),
            keys: Some(end_keys.to_string()),
        })
        .collect();
    let ends = before
        .iter()
        .find(|exit| {
            crate::workflow::complete::testing::rests(&before, exit.to)
                && exit.keys.as_deref() == Some("ctrl+return")
        })
        .expect("the end's box")
        .clone();
    edits.push(Edit::RemoveExit {
        exit: gone.id.clone(),
    });
    edits.push(Edit::AddExit {
        from: Target::Circle(REST),
        on: On::Press,
        keys: Some(added.to_string()),
        ms: None,
        to: Target::New(1),
        steps: vec![Step::of(Action::StartRecording)],
        like: None,
    });
    edits.push(Edit::AddExit {
        from: Target::New(1),
        on: On::Press,
        keys: Some(added.to_string()),
        ms: None,
        to: Target::Circle(REST),
        steps: ends.steps.clone(),
        like: Some(ends.id.clone()),
    });
    stored::edit_layer(
        &mut settings,
        layer,
        &Edit::Several { edits },
        KeyPlatform::Macos,
    )
    .expect("the page takes the changes");
    stored::settle(&mut settings, KeyPlatform::Macos, None);
    keys_of_layer(&settings, layer)
}

impl Keyboard {
    /// The keyboard while another app holds the keys: the run stays that
    /// of the settings' library, what is registered goes through Tauri's.
    pub(super) fn locked(settings: &AppSettings) -> Self {
        let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::Tauri);
        let through = workflow_for(rules_decide(), settings, platform, library);
        let on = |recording| {
            let mut keys = registered(settings, &through, platform, library, recording);
            keys.retain(|one| heard_under_secure_input(&one.current_binding));
            Rc::new(keys)
        };
        let free = Self::new(settings, platform, settings.keyboard_implementation);
        let desk = free.desk.is_some().then(|| {
            let mut desk = Desk::locked(settings);
            desk.tells_passes = true;
            Box::new(desk)
        });
        Self {
            desk,
            at_rest: on(false),
            recording: on(true),
            library,
            ..free
        }
    }

    /// `combo` down for `ms`, then up.
    fn hold(&mut self, combo: &str, ms: u64) {
        self.press(combo);
        self.until(self.now + ms);
        self.release(combo);
    }

    fn done(&mut self) -> Vec<String> {
        std::mem::take(&mut self.did)
    }
}

fn combos(bindings: &[ShortcutBinding]) -> BTreeSet<&str> {
    let keys = bindings.iter().map(|one| one.current_binding.as_str());
    keys.collect()
}

fn stop(end: EndChoice) -> String {
    format!("stop_recording as {end:?}")
}

fn key(id: &str) -> String {
    stop(EndChoice::Key(id.to_string()))
}

#[test]
fn a_changed_workflow_s_keys_are_registered_and_no_other() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    for layer in [DEFAULT_PROFILE_ID, WORK] {
        let settings = changed(layer, "ctrl+f10", "ctrl+f11");
        let keyboard = Keyboard::locked(&settings);
        assert_eq!(
            combos(&keyboard.at_rest),
            BTreeSet::from(["ctrl+f11", "ctrl+space", "ctrl+x"]),
            "{layer}: at rest"
        );
        let recording = combos(&keyboard.recording);
        for keys in ["ctrl+f10", "ctrl+f11", "ctrl+space", "ctrl+x"] {
            assert!(recording.contains(keys), "{layer}: {keys} in {recording:?}");
        }
        for keys in ["alt+d", "ctrl+return", "f7"] {
            assert!(
                !recording.contains(keys),
                "{layer}: {keys} in {recording:?}"
            );
        }
    }
}

#[test]
fn each_key_does_what_the_changed_workflow_says() {
    for layer in [DEFAULT_PROFILE_ID, WORK] {
        let settings = changed(layer, "ctrl+f10", "ctrl+f11");
        let free = Keyboard::new(
            &settings,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
        for mut keyboard in [free, Keyboard::locked(&settings)] {
            let way = format!("{layer} through {}", library_name(keyboard.library));
            // The box taken away: its key goes to the app in front.
            keyboard.hold("alt+d", 0);
            assert_eq!(keyboard.done(), Vec::<String>::new(), "{way}");
            assert_eq!(keyboard.reached, ["alt+d"], "{way}");
            // The end moved: its old key does nothing, its new one ends.
            keyboard.hold("ctrl+space", 0);
            assert_eq!(keyboard.done(), ["start_recording"], "{way}");
            keyboard.hold("ctrl+return", 0);
            keyboard.hold("alt+d", 0);
            assert_eq!(keyboard.done(), Vec::<String>::new(), "{way}");
            keyboard.hold("ctrl+f10", 0);
            assert_eq!(keyboard.done(), [key("enter")], "{way}");
            // The box added starts and ends.
            keyboard.hold("ctrl+f11", 0);
            assert_eq!(keyboard.done(), ["start_recording"], "{way}");
            keyboard.hold("ctrl+f11", 0);
            assert_eq!(keyboard.done(), [key("enter")], "{way}");
            assert_eq!(keyboard.differed(), 0, "{way}");
        }
    }
}

/// A hold shortcut alone hands its short press on through handy-keys, so
/// its recording starts secretly; the system's shortcuts take the key at
/// once, so the recording shows from the press on. Held it ends as the
/// hold shortcut, let go of too soon it is dropped, as without the lock. So
/// it is where the settings with a changed workflow came to another system.
#[test]
fn a_hold_shortcut_alone_records_and_ends_through_the_system_s_shortcuts() {
    let unchanged = keys_of_layer(&lists(), DEFAULT_PROFILE_ID);
    let settings = changed(DEFAULT_PROFILE_ID, "ctrl+f10", "ctrl+f11");
    let elsewhere =
        |platform| Keyboard::new(&settings, platform, KeyboardImplementation::HandyKeys);
    for (what, mut keyboard) in [
        ("locked, nothing changed", Keyboard::locked(&unchanged)),
        ("locked", Keyboard::locked(&settings)),
        ("on Windows", elsewhere(KeyPlatform::Windows)),
        ("on Linux", elsewhere(KeyPlatform::Linux)),
    ] {
        let held = || stop(EndChoice::Held("x".to_string()));
        keyboard.hold("ctrl+x", HOLD_MS + 100);
        assert_eq!(
            keyboard.done(),
            ["start_recording".to_string(), held()],
            "{what}"
        );
        keyboard.hold("ctrl+x", 0);
        assert_eq!(
            keyboard.done(),
            ["start_recording", "discard_recording"],
            "{what}"
        );
        // Held, and ended by an end shortcut meanwhile.
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        keyboard.press("ctrl+space");
        keyboard.release("ctrl+space");
        keyboard.release("ctrl+x");
        assert_eq!(
            keyboard.done(),
            ["start_recording".to_string(), key("press")],
            "{what}"
        );
        let difference = keyboard.last_difference();
        assert_eq!(keyboard.differed(), 0, "{what}: {difference:?}");
    }
}

/// An end's box and a start's box on keys the system's shortcuts can't
/// have: neither is registered, nothing of the lists takes their place, and
/// the start shortcuts that are left are the way out.
#[test]
fn a_key_the_system_s_shortcuts_can_t_have_is_not_replaced_by_the_lists() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    for layer in [DEFAULT_PROFILE_ID, WORK] {
        let settings = changed(layer, "fn+f10", "fn+f11");
        let mut keyboard = Keyboard::locked(&settings);
        assert_eq!(
            combos(&keyboard.at_rest),
            BTreeSet::from(["ctrl+space", "ctrl+x"]),
            "{layer}"
        );
        let recording = combos(&keyboard.recording);
        for keys in ["alt+d", "ctrl+return", "fn+f10", "fn+f11"] {
            assert!(
                !recording.contains(keys),
                "{layer}: {keys} in {recording:?}"
            );
        }
        keyboard.hold("ctrl+space", 0);
        keyboard.done();
        keyboard.hold("alt+d", 0);
        keyboard.hold("ctrl+return", 0);
        assert_eq!(keyboard.done(), Vec::<String>::new(), "{layer}");
        keyboard.hold("ctrl+space", 0);
        assert_eq!(keyboard.done(), [key("press")], "{layer}");
    }
}

/// Every step of taking the boxes at rest down, one after the other, while
/// another app holds the keys: at rest exactly the keys of the boxes left
/// are registered, as far as the system's shortcuts have them, and during a
/// recording none that no box of the workflow has.
#[test]
fn whatever_boxes_are_taken_down_only_the_workflow_s_keys_are_registered() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let (mut steps, mut wrong) = (0, Vec::new());
    let changed = all_steps().iter().filter(|step| {
        step.platform == KeyPlatform::Macos
            && step.settings.keyboard_implementation == KeyboardImplementation::HandyKeys
    });
    for step in changed {
        steps += 1;
        let keyboard = Keyboard::locked(&step.settings);
        let workflow = &keyboard.kept.made.workflow;
        let boxes: BTreeSet<&str> = workflow
            .exits_from(REST)
            .filter(|exit| exit.on == On::Press)
            .filter_map(|exit| exit.keys.as_deref())
            .filter(|keys| crate::key_combo::registration::has_typing_guard(keys))
            .filter(|keys| heard_under_secure_input(keys))
            .collect();
        let at_rest = combos(&keyboard.at_rest);
        if at_rest != boxes {
            wrong.push(format!(
                "{}, {} gone: at rest {at_rest:?}, the boxes {boxes:?}",
                step.name, step.gone
            ));
        }
        for one in keyboard.recording.iter() {
            let keys = &one.current_binding;
            let named = workflow.exits.iter().any(|exit| {
                exit.on == On::Press
                    && exit.keys.as_deref().is_some_and(|named| {
                        // An instruction key with a held key's modifiers.
                        crate::key_sides::same_press(named, keys)
                            || crate::instruction_keys::is_while_holding(&one.id)
                    })
            });
            if !named {
                wrong.push(format!(
                    "{}, {} gone: {keys} of no box",
                    step.name, step.gone
                ));
            }
        }
    }
    // On Linux only its own workflows can be changed in a test.
    let changed_here = systems_changed_here().contains(&KeyPlatform::Macos);
    assert_eq!(steps > 0, changed_here);
    none_wrong("registered while the keys are held", steps, &wrong);
}

/// Whatever comes between, a recording ends by its end shortcut: also where
/// another key goes down within the hold time of a hold shortcut alone, which
/// the workflow takes for typing.
#[test]
fn no_key_in_between_leaves_a_recording_without_an_end() {
    const HOLD: &str = "ctrl+x";
    const START: &str = "ctrl+space";
    const END: &str = "ctrl+f10";
    // Starts, and ends what it began.
    const ADDED: &str = "ctrl+f11";
    const LONG: u64 = HOLD_MS + 50;
    // Each key goes down, or up where it is down, so many ms after the last.
    let cases: [(&str, &[(u64, &str)]); 7] = [
        (
            "typed within the hold time",
            &[(0, HOLD), (0, START), (0, START), (0, HOLD)],
        ),
        (
            "the hold key up first",
            &[(0, HOLD), (0, START), (0, HOLD), (0, START)],
        ),
        (
            "another start past the hold time",
            &[(0, HOLD), (LONG, START), (0, HOLD), (0, START)],
        ),
        (
            "the added start within the hold time",
            &[(0, HOLD), (0, ADDED), (LONG, HOLD), (0, ADDED)],
        ),
        (
            "the hold key in a tapped recording",
            &[(0, START), (0, START), (0, HOLD), (LONG, HOLD)],
        ),
        (
            "the hold key beside the end key",
            &[(0, START), (LONG, END), (0, HOLD), (LONG, END)],
        ),
        (
            "the hold key in the added recording",
            &[(0, ADDED), (0, HOLD), (LONG, ADDED), (0, HOLD)],
        ),
    ];
    let settings = changed(DEFAULT_PROFILE_ID, END, ADDED);
    let locked = Keyboard::locked(&settings);
    for (what, steps) in cases {
        let mut began = false;
        // Let go of everything after each step, too.
        for until in 1..=steps.len() {
            let mut keyboard = locked.clone();
            for (wait, combo) in &steps[..until] {
                keyboard.until(keyboard.now + wait);
                if keyboard.down.iter().any(|down| down.combo == *combo) {
                    keyboard.release(combo);
                } else {
                    keyboard.press(combo);
                }
                began |= keyboard.phase().0;
            }
            for down in keyboard.down.clone() {
                keyboard.release(&down.combo);
            }
            // The recording the added box starts ends by its own key only.
            for ends in [END, ADDED] {
                if keyboard.phase().0 {
                    keyboard.hold(ends, 0);
                }
            }
            assert!(!keyboard.phase().0, "{what}: still recording after {until}");
        }
        assert!(began, "{what}: nothing was recorded");
    }
}
