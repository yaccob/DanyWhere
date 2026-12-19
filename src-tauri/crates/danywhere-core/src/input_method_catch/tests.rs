use super::*;
use crate::accessibility_choice::testing::settings_without_accessibility;
use crate::settings::{get_default_settings, PasteMethod};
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
    let caught = caught_ends(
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
    let caught = caught_ends(&without_accessibility(users_ends()), || true);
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
    assert!(caught_ends(&settings, || true).is_empty());
}

#[test]
fn without_the_input_method_nothing_is_caught() {
    assert!(caught_ends(&without_accessibility(users_ends()), || false).is_empty());
}

#[test]
fn where_the_input_method_doesnt_insert_nothing_is_caught() {
    // An external script pastes by its own means.
    let mut settings = without_accessibility(users_ends());
    settings.paste_method = PasteMethod::ExternalScript;
    assert!(caught_ends(&settings, || true).is_empty());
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
    assert!(caught_ends(&settings, ask).is_empty());
    assert!(caught_ends(&without_accessibility(vec![end("e", "return", "")]), ask).is_empty());
    assert_eq!(asked.get(), 0);
    assert_eq!(
        caught_ends(&without_accessibility(users_ends()), ask).len(),
        2
    );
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
