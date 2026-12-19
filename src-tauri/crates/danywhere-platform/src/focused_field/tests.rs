use super::atspi_ids::*;
use super::*;

fn states(of: &[u32]) -> Vec<u32> {
    let mut words = vec![0u32, 0u32];
    for state in of {
        words[(*state / 32) as usize] |= 1 << (state % 32);
    }
    words
}

fn focused(role: u32) -> Facts {
    Facts {
        locked: Some(false),
        focus: Some(FocusFacts {
            role,
            states: states(&[STATE_FOCUSED]),
            window_active: Some(true),
        }),
    }
}

const ROLE_TEXT: u32 = 61;
const ROLE_ENTRY: u32 = 79;

#[test]
fn a_focused_text_field_in_the_active_window_is_no_secret() {
    assert_eq!(look_of(&focused(ROLE_TEXT)), FieldLook::NotSecret);
    assert_eq!(look_of(&focused(ROLE_ENTRY)), FieldLook::NotSecret);
}

#[test]
fn a_password_field_is_a_secret_wherever_it_is() {
    assert_eq!(look_of(&focused(ROLE_PASSWORD_TEXT)), FieldLook::Secret);
    let mut inactive = focused(ROLE_PASSWORD_TEXT);
    inactive.focus.as_mut().unwrap().window_active = Some(false);
    assert_eq!(look_of(&inactive), FieldLook::Secret);
}

#[test]
fn a_locked_screen_is_a_secret_whatever_had_the_focus() {
    let mut locked = focused(ROLE_TEXT);
    locked.locked = Some(true);
    assert_eq!(look_of(&locked), FieldLook::Secret);
    assert_eq!(
        look_of(&Facts {
            locked: Some(true),
            focus: None
        }),
        FieldLook::Secret
    );
}

#[test]
fn in_doubt_the_field_is_unknown() {
    // Nobody said where the focus is.
    assert_eq!(look_of(&Facts::default()), FieldLook::Unknown);
    // A terminal, whose password prompts AT-SPI doesn't tell.
    assert_eq!(look_of(&focused(ROLE_TERMINAL)), FieldLook::Unknown);
    // The object lost the focus since (to an application AT-SPI doesn't
    // hear, say).
    let mut lost = focused(ROLE_TEXT);
    lost.focus.as_mut().unwrap().states = states(&[]);
    assert_eq!(look_of(&lost), FieldLook::Unknown);
    // Its window isn't the active one (the lock screen, a dialog of the
    // desktop, another application took the keyboard).
    for window in [Some(false), None] {
        let mut other = focused(ROLE_TEXT);
        other.focus.as_mut().unwrap().window_active = window;
        assert_eq!(look_of(&other), FieldLook::Unknown, "{window:?}");
    }
    // It is gone.
    let mut gone = focused(ROLE_TEXT);
    gone.focus.as_mut().unwrap().states = states(&[STATE_FOCUSED, STATE_DEFUNCT]);
    assert_eq!(look_of(&gone), FieldLook::Unknown);
}

#[test]
fn a_screen_saver_that_doesnt_answer_leaves_the_focus_to_decide() {
    let mut unsaid = focused(ROLE_TEXT);
    unsaid.locked = None;
    assert_eq!(look_of(&unsaid), FieldLook::NotSecret);
}

#[test]
fn states_are_read_from_both_words() {
    assert!(has(&[1 << STATE_FOCUSED, 0], STATE_FOCUSED));
    assert!(!has(&[0, 0], STATE_FOCUSED));
    assert!(has(&[0, 1], 32));
    assert!(!has(&[], STATE_ACTIVE));
}
