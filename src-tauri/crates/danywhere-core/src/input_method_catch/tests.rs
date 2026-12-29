use super::*;
use crate::accessibility_choice::testing::settings_without_accessibility;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{get_default_settings, KeyboardImplementation, PasteMethod};
use crate::workflow::edit::Edit;
use crate::workflow::{registration, stored, Action, Exit, On, Origin, Step};
use std::time::Duration;

fn end(id: &str, shortcut: &str, append_text: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        ..EndKey::default()
    }
}

/// The user's two ends of today (issue text): "Enter senden" and
/// "Shift-Enter senden", beside an end that appends a paragraph.
fn users_ends() -> Vec<EndKey> {
    vec![
        end("send", "return", "{Enter}"),
        end("send_line", "shift+return", "{Shift+Enter}"),
        end("paragraph", "option+return", "\\n\\n"),
    ]
}

fn without_accessibility(ends: Vec<EndKey>) -> AppSettings {
    let mut settings = settings_without_accessibility();
    settings.end_keys = ends;
    settings
}

/// The keys `end` presses are its own combination.
fn lets_own_key_through(end: &EndKey) -> bool {
    is_own_key(
        &end.shortcut,
        &append_text::for_value(&end.append_text).keys,
    )
}

/// The workflow of `settings` as macOS runs it without Accessibility.
fn kept(settings: &AppSettings) -> Kept {
    crate::workflow::make(
        &ProfileValues::from_settings(settings),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri,
    )
}

/// The shortcuts registered for `kept` during a recording.
fn registered(kept: &Kept) -> Vec<ShortcutBinding> {
    registration::recording_bindings_of(
        &kept.values,
        &kept.made,
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri,
    )
}

/// The ends caught in a recording that follows the workflow of `settings`.
fn caught(settings: &AppSettings, input_method_added: impl FnOnce() -> bool) -> Vec<CaughtEnd> {
    let kept = kept(settings);
    caught_ends(settings, &kept, &registered(&kept), input_method_added)
}

fn ids(caught: &[CaughtEnd]) -> Vec<&str> {
    caught.iter().map(|end| end.binding_id.as_str()).collect()
}

#[test]
fn return_and_tab_are_caught_with_their_modifiers() {
    assert_eq!(catch_key("return"), Some(CatchKey { code: 36, mods: 0 }));
    assert_eq!(catch_key("enter"), Some(CatchKey { code: 36, mods: 0 }));
    assert_eq!(
        catch_key("shift+return"),
        Some(CatchKey {
            code: 36,
            mods: SHIFT
        })
    );
    assert_eq!(
        catch_key("option+shift+return"),
        Some(CatchKey {
            code: 36,
            mods: SHIFT | OPTION
        })
    );
    assert_eq!(
        catch_key("option+tab"),
        Some(CatchKey {
            code: 48,
            mods: OPTION
        })
    );
}

#[test]
fn command_and_control_keep_their_end_a_system_shortcut() {
    // Until the test stand shows that ⌘↩, ⌃↩ and ⌃⇥ reach the input
    // method, such an end stays a system shortcut, as before.
    assert_eq!(catch_key("command+return"), None);
    assert_eq!(catch_key("control+return"), None);
    assert_eq!(catch_key("control+tab"), None);
    assert_eq!(catch_key("command+option+return"), None);
    assert_eq!(catch_key("control_right+shift+return"), None);
    assert!(!lets_own_key_through(&end(
        "c",
        "command+return",
        "{Cmd+Enter}"
    )));
    assert!(!lets_own_key_through(&end(
        "d",
        "control+return",
        "{Ctrl+Enter}"
    )));
    let caught = caught(
        &without_accessibility(vec![
            end("cmd", "command+return", "{Cmd+Enter}"),
            end("ctrl", "control+return", "{Ctrl+Enter}"),
            end("send", "return", "{Enter}"),
        ]),
        || true,
    );
    assert_eq!(ids(&caught), [crate::end_keys::binding_id("send")]);
}

#[test]
fn either_side_of_a_modifier_is_the_same_chord_to_the_input_method() {
    assert_eq!(catch_key("shift_right+return"), catch_key("shift+return"));
    assert_eq!(catch_key("option_left+return"), catch_key("option+return"));
}

#[test]
fn what_the_input_method_cant_tell_is_never_caught() {
    // Fn is no modifier the input method compares; another key is no key an
    // "Append" value presses; what doesn't read is nothing.
    assert_eq!(catch_key("fn+return"), None);
    assert_eq!(catch_key("space"), None);
    assert_eq!(catch_key("control+space"), None);
    assert_eq!(catch_key("shift"), None);
    assert_eq!(catch_key("not a key"), None);
    assert_eq!(catch_key(""), None);
}

#[test]
fn an_end_lets_its_own_key_through_where_it_appends_exactly_that_key() {
    assert!(lets_own_key_through(&end("a", "return", "{Enter}")));
    assert!(lets_own_key_through(&end(
        "b",
        "shift+return",
        "{Shift+Enter}"
    )));
    assert!(lets_own_key_through(&end("e", "tab", "{Tab}")));
    // A text before the key goes in with the dictation.
    assert!(lets_own_key_through(&end("f", "return", " {Enter}")));
    // Either side of Shift is the person's ⇧↩.
    assert!(lets_own_key_through(&end(
        "g",
        "shift_left+return",
        "{Shift+Enter}"
    )));
}

#[test]
fn an_end_keeps_its_key_where_it_appends_another_or_none_or_two() {
    // Another key than its own: nothing can press it without Accessibility.
    assert!(!lets_own_key_through(&end("a", "return", "{Shift+Enter}")));
    assert!(!lets_own_key_through(&end("b", "shift+return", "{Enter}")));
    assert!(!lets_own_key_through(&end("c", "return", "{Tab}")));
    assert!(!lets_own_key_through(&end("d", "option+return", "{Enter}")));
    // No key: the person chose not to send.
    assert!(!lets_own_key_through(&end("e", "return", "")));
    assert!(!lets_own_key_through(&end("f", "return", "\\n")));
    // Two keys: the second couldn't be pressed.
    assert!(!lets_own_key_through(&end("g", "return", "{Enter}{Enter}")));
    // A key the input method can't catch.
    assert!(!lets_own_key_through(&end("h", "fn+return", "{Enter}")));
    // Braces written as text are no key press.
    assert!(!lets_own_key_through(&end("i", "return", "\\{Enter\\}")));
}

#[test]
fn without_accessibility_and_with_the_input_method_the_users_send_ends_are_caught() {
    let caught = caught(&without_accessibility(users_ends()), || true);
    assert_eq!(
        ids(&caught),
        [
            crate::end_keys::binding_id("send"),
            crate::end_keys::binding_id("send_line")
        ]
    );
    assert_eq!(caught[0].key, CatchKey { code: 36, mods: 0 });
    assert_eq!(caught[0].combination, "return");
    assert_eq!(
        caught[1].key,
        CatchKey {
            code: 36,
            mods: SHIFT
        }
    );
    assert_eq!(
        caught[0].binding_id,
        crate::end_keys::binding_id("send"),
        "the id the end is registered under during a recording"
    );
}

#[test]
fn with_accessibility_nothing_is_caught() {
    // The keys after the text are pressed as before.
    let mut settings = get_default_settings();
    settings.end_keys = users_ends();
    settings.paste_method = PasteMethod::CtrlV;
    assert!(caught(&settings, || true).is_empty());
}

#[test]
fn without_the_input_method_nothing_is_caught() {
    assert!(caught(&without_accessibility(users_ends()), || false).is_empty());
}

#[test]
fn where_the_input_method_doesnt_insert_nothing_is_caught() {
    // An external script pastes by its own means.
    let mut settings = without_accessibility(users_ends());
    settings.paste_method = PasteMethod::ExternalScript;
    assert!(caught(&settings, || true).is_empty());
}

#[test]
fn the_input_method_is_asked_only_where_an_end_would_be_caught() {
    // Asking it reads macOS's input sources.
    let asked = std::cell::Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        true
    };
    let mut settings = get_default_settings();
    settings.end_keys = users_ends();
    assert!(caught(&settings, ask).is_empty());
    assert!(caught(&without_accessibility(vec![end("e", "return", "")]), ask).is_empty());
    assert_eq!(asked.get(), 0);
    assert_eq!(caught(&without_accessibility(users_ends()), ask).len(), 2);
    assert_eq!(asked.get(), 1);
}

#[test]
fn the_hold_stays_within_what_the_input_method_takes() {
    const { assert!(HOLD_MS > 0 && HOLD_MS <= 10_000) };
}

// --- the test builds' delay of a held key's text (measuring HOLD_MS) ---

const DEV: &str = "com.pais.handy.dev";
const NOAX: &str = "com.pais.handy.noax";
const RELEASE: &str = "com.yaccob.danywhere";

#[test]
fn a_test_build_delays_a_held_keys_text_by_the_switch() {
    let ms = |value: &str| Some(std::ffi::OsString::from(value));
    assert_eq!(
        test_release_delay(NOAX, || ms("2500")),
        Duration::from_millis(2500)
    );
    assert_eq!(
        test_release_delay(DEV, || ms(" 300 ")),
        Duration::from_millis(300)
    );
    // Past what the input method holds: no more than that.
    assert_eq!(
        test_release_delay(NOAX, || ms("60000")),
        Duration::from_millis(10_000)
    );
    for unusable in ["", "-5", "zwei", "1.5"] {
        assert_eq!(
            test_release_delay(NOAX, || ms(unusable)),
            Duration::ZERO,
            "{unusable:?}"
        );
    }
    assert_eq!(test_release_delay(NOAX, || None), Duration::ZERO);
}

#[test]
fn any_other_build_never_reads_the_switch() {
    let read = std::cell::Cell::new(0);
    for identifier in [RELEASE, "com.example.other", ""] {
        let delay = test_release_delay(identifier, || {
            read.set(read.get() + 1);
            Some("2500".into())
        });
        assert_eq!(delay, Duration::ZERO, "{identifier}");
    }
    assert_eq!(read.get(), 0);
}

#[test]
fn the_hold_ends_before_the_application_in_front_stops_waiting() {
    // The test stand (2026-12-19, TextEdit): a key held 3 s came out as a
    // line break before the text, so TextEdit had stopped waiting for the
    // input method and handled the key itself. The hold ends well before.
    let hold = HOLD_MS;
    assert!(hold < 3000, "{hold} ms");
}

// --- the test builds' hold (finding how long an application waits) ---

#[test]
fn a_test_build_holds_as_long_as_its_switch_says() {
    let ms = |value: &str| Some(std::ffi::OsString::from(value));
    assert_eq!(test_hold_ms(NOAX, || ms("2500")), Some(2500));
    assert_eq!(test_hold_ms(DEV, || ms(" 800 ")), Some(800));
    // Past what the input method takes: no more than that.
    assert_eq!(test_hold_ms(NOAX, || ms("60000")), Some(10_000));
    for unusable in ["", "0", "-5", "zwei", "1.5"] {
        assert_eq!(test_hold_ms(NOAX, || ms(unusable)), None, "{unusable:?}");
    }
    assert_eq!(test_hold_ms(NOAX, || None), None);
}

#[test]
fn any_other_build_never_reads_the_hold_switch() {
    let read = std::cell::Cell::new(0);
    for identifier in [RELEASE, "com.example.other", ""] {
        let hold = test_hold_ms(identifier, || {
            read.set(read.get() + 1);
            Some("2500".into())
        });
        assert_eq!(hold, None, "{identifier}");
    }
    assert_eq!(read.get(), 0);
}

// --- which keys are registered, and what follows the text, says the
// workflow (a person's changed one too) ---

/// `settings` with `edits` made on the page "Workflow".
fn edited(mut settings: AppSettings, edits: Vec<Edit>) -> AppSettings {
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    let _ = stored::settle(&mut settings, KeyPlatform::Macos, None);
    stored::edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several { edits },
        KeyPlatform::Macos,
    )
    .expect("a change the page takes");
    let _ = stored::settle(&mut settings, KeyPlatform::Macos, None);
    assert!(
        !stored::from_lists_of(settings.workflow.as_ref().unwrap())
            .unwrap()
            .lossless,
        "the lists can't say it"
    );
    assert!(kept(&settings).runs);
    settings
}

/// The exits of `settings`' workflow that end a recording as the end `id`:
/// one out of a text recording, then one after a spoken instruction.
fn exits_of(settings: &AppSettings, id: &str) -> Vec<Exit> {
    let made = kept(settings).made;
    let ends = |exit: &&Exit| {
        made.origins.get(&exit.id) == Some(&Origin::Ends(EndChoice::Key(id.to_string())))
    };
    let spoken = |exit: &Exit| {
        exit.steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction)
    };
    let exits: Vec<&Exit> = made.workflow.exits.iter().filter(ends).collect();
    [false, true]
        .into_iter()
        .filter_map(|after| exits.iter().find(|exit| spoken(exit) == after))
        .map(|exit| (*exit).clone())
        .collect()
}

/// Every box of `settings`' workflow whose key ends a recording as the end
/// `id`.
fn boxes_of(settings: &AppSettings, id: &str) -> Vec<Exit> {
    let made = kept(settings).made;
    let end = Origin::Ends(EndChoice::Key(id.to_string()));
    let mut boxes = made.workflow.exits;
    boxes.retain(|exit| exit.on != On::Command && made.origins.get(&exit.id) == Some(&end));
    boxes
}

/// `boxes` of `settings` delivering by `delivery`, changed one after another
/// as on the page, where a change is of one box alone.
fn boxes_delivering(settings: AppSettings, boxes: &[Exit], delivery: &[Step]) -> AppSettings {
    boxes.iter().fold(settings, |settings, exit| {
        let steps = delivering(exit, delivery);
        let exit = exit.id.clone();
        edited(settings, vec![Edit::SetStepsOfEnd { exit, steps }])
    })
}

/// The exit's steps with those that deliver replaced by `delivery`.
fn delivering(exit: &Exit, delivery: &[Step]) -> Vec<Step> {
    let frame = exit.steps.iter().take_while(|step| {
        !matches!(
            step.action,
            Action::Insert | Action::TypeText | Action::SendKey | Action::Clipboard
        )
    });
    frame.chain(delivery).cloned().collect()
}

/// `end` of `settings` delivering by `delivery` in every phase.
fn end_delivering(settings: AppSettings, id: &str, delivery: &[Step]) -> AppSettings {
    let edits = exits_of(&settings, id)
        .iter()
        .map(|exit| Edit::SetStepsOfEnd {
            exit: exit.id.clone(),
            steps: delivering(exit, delivery),
        })
        .collect();
    edited(settings, edits)
}

fn insert() -> Step {
    Step::of(Action::Insert)
}

fn send(key: &str) -> Step {
    Step::with_key(Action::SendKey, key)
}

#[test]
fn an_end_whose_enter_was_taken_away_in_the_workflow_isnt_caught() {
    // The list still says {Enter}; the exit the recording takes doesn't.
    let settings = end_delivering(without_accessibility(users_ends()), "send", &[insert()]);
    assert_eq!(
        ids(&caught(&settings, || true)),
        [crate::end_keys::binding_id("send_line")]
    );
}

#[test]
fn an_end_whose_enter_was_added_in_the_workflow_is_caught() {
    // At each of its boxes, since a change is of one box alone.
    let settings = without_accessibility(vec![end("plain", "return", "")]);
    let boxes = boxes_of(&settings, "plain");
    let settings = boxes_delivering(settings, &boxes, &[insert(), send("Enter")]);
    let caught = caught(&settings, || true);
    assert_eq!(ids(&caught), [crate::end_keys::binding_id("plain")]);
    assert_eq!(caught[0].key, CatchKey { code: 36, mods: 0 });
}

#[test]
fn a_key_is_caught_only_where_every_box_it_ends_a_recording_by_sends_it() {
    // The key is armed for the whole recording: caught for the one box, it
    // would go out where another one ends the recording without it.
    let settings = without_accessibility(vec![end("plain", "return", "")]);
    let boxes = boxes_of(&settings, "plain");
    let (last, others) = boxes.split_last().expect("a box");
    assert!(!others.is_empty(), "more than one box");
    let sends = [insert(), send("Enter")];
    let settings = boxes_delivering(settings, others, &sends);
    assert_eq!(ids(&caught(&settings, || true)), Vec::<&str>::new());
    let settings = boxes_delivering(settings, std::slice::from_ref(last), &sends);
    assert_eq!(caught(&settings, || true).len(), 1);
}

#[test]
fn a_box_with_an_end_of_its_own_lets_its_key_through() {
    // Moved to ↩ in the workflow, which no list has then, and changed
    // otherwise: no box of the end is left there to go by.
    let settings = edited(
        without_accessibility(vec![end("send", "f5", "{Enter}")]),
        vec![
            Edit::RenameKey {
                from: "f5".to_string(),
                to: "return".to_string(),
            },
            Edit::SetHoldMs { ms: 700 },
        ],
    );
    let boxes = boxes_of(&settings, "send");
    let blank = Step::type_text(" ");
    let settings = boxes_delivering(settings, &boxes, &[insert(), blank, send("Enter")]);
    let caught = caught(&settings, || true);
    assert_eq!(caught.len(), 1, "{caught:?}");
    assert_eq!(caught[0].combination, "return");
    assert_eq!(caught[0].key, CatchKey { code: 36, mods: 0 });
}

#[test]
fn an_end_with_a_key_before_its_text_isnt_caught() {
    // Nothing presses that ⇥ without Accessibility, so what follows it
    // doesn't go out either.
    let settings = end_delivering(
        without_accessibility(users_ends()),
        "send",
        &[send("Tab"), insert(), send("Enter")],
    );
    assert_eq!(
        ids(&caught(&settings, || true)),
        [crate::end_keys::binding_id("send_line")]
    );
}

#[test]
fn an_end_moved_to_another_key_in_the_workflow_is_caught_by_that_key() {
    let moved = |ends: Vec<EndKey>, from: &str, to: &str| {
        edited(
            without_accessibility(ends),
            vec![
                Edit::RenameKey {
                    from: from.to_string(),
                    to: to.to_string(),
                },
                Edit::SetHoldMs { ms: 700 },
            ],
        )
    };
    // The lists stay at the last state they could say where the workflow
    // holds more than they can.
    let to_return = moved(vec![end("send", "f5", "{Enter}")], "f5", "return");
    let caught_there = caught(&to_return, || true);
    assert_eq!(ids(&caught_there), [crate::end_keys::binding_id("send")]);
    assert_eq!(caught_there[0].key, CatchKey { code: 36, mods: 0 });
    let away = moved(users_ends(), "return", "f5");
    assert_eq!(
        ids(&caught(&away, || true)),
        [crate::end_keys::binding_id("send_line")]
    );
}

#[test]
fn an_end_whose_key_another_shortcut_takes_isnt_caught() {
    // `shortcut::profile_sync` doesn't register it, so its press isn't the
    // end's.
    let settings = without_accessibility(users_ends());
    let kept = kept(&settings);
    let mut registered = registered(&kept);
    registered.retain(|binding| binding.id != crate::end_keys::binding_id("send"));
    assert_eq!(
        ids(&caught_ends(&settings, &kept, &registered, || true)),
        [crate::end_keys::binding_id("send_line")]
    );
}

#[test]
fn a_change_during_the_recording_waits_for_rest() {
    // The recording follows the workflow it began with.
    let before = without_accessibility(users_ends());
    let kept = kept(&before);
    let since = without_accessibility(vec![end("send", "return", "")]);
    assert_eq!(
        ids(&caught_ends(&since, &kept, &registered(&kept), || true)),
        [
            crate::end_keys::binding_id("send"),
            crate::end_keys::binding_id("send_line")
        ]
    );
}

#[test]
fn an_end_that_sends_only_without_a_spoken_instruction_isnt_caught() {
    // The key is armed for the whole recording: caught after an
    // instruction it would go out all the same.
    let mut settings = without_accessibility(users_ends());
    settings.instruction_keys = vec![end("say", "f6", "")];
    settings.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    let exits = exits_of(&settings, "send");
    assert_eq!(exits.len(), 2, "one per phase");
    assert_eq!(caught(&settings, || true).len(), 2);
    let settings = edited(
        settings,
        vec![Edit::SetStepsOfEnd {
            exit: exits[1].id.clone(),
            steps: delivering(&exits[1], &[insert()]),
        }],
    );
    assert_eq!(
        ids(&caught(&settings, || true)),
        [crate::end_keys::binding_id("send_line")]
    );
}

#[test]
fn a_workflow_with_an_error_catches_the_keys_of_the_lists() {
    // `shortcut::profile_sync` registers the lists' keys then.
    let settings = without_accessibility(users_ends());
    let kept = Kept {
        runs: false,
        ..kept(&settings)
    };
    let registered = registration::list_bindings(&kept.values, KeyPlatform::Macos);
    assert_eq!(
        ids(&caught_ends(&settings, &kept, &registered, || true)),
        [
            crate::end_keys::binding_id("send"),
            crate::end_keys::binding_id("send_line")
        ]
    );
}
