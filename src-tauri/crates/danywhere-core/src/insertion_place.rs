//! DanyWhere: where a dictation's text is about to go in, for the log
//! (`InsertionPlace`): the identifier of the application in front and
//! whether a text field has the keyboard focus there, yes, no or not known.
//! Nothing else of the field is read: its role only, never its value, its
//! title or the window's, and nothing of it is stored or sent. What each
//! system can say:
//!
//! - macOS: the frontmost application's bundle identifier; with
//!   Accessibility the role of its focused element ([`text_field_of_role`]).
//!   Many applications don't name their text fields as such (terminals,
//!   Electron, web pages): their roles say "not known", never "no".
//! - Windows: the program file of the foreground window; a text field is
//!   not known.
//! - Linux: neither is known.

/// Whether a text field had the keyboard focus in the application in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldFocus {
    /// Its focused element has the role of a text field.
    Yes,
    /// Its focused element has a role that is never one: a window, a button,
    /// a list, a menu.
    No,
    /// The system didn't say, or named a role that may hold a text field
    /// or not (a web area, a group, a role of the application's own).
    NotKnown,
}

impl TextFieldFocus {
    /// The log's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::NotKnown => "not known",
        }
    }
}

/// Where a text is about to go in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InsertionPlace {
    /// The identifier of the application in front (macOS its bundle
    /// identifier, Windows its program file's name); `None` where the system
    /// doesn't say (Linux) or DanyWhere itself is in front.
    pub app_id: Option<String>,
    pub text_field: TextFieldFocus,
}

impl InsertionPlace {
    /// Nothing known.
    pub fn not_known() -> Self {
        Self {
            app_id: None,
            text_field: TextFieldFocus::NotKnown,
        }
    }

    /// The log's line: the identifier and the text field's focus, nothing
    /// else.
    pub fn log_line(&self) -> String {
        format!(
            "The text goes in now: application in front {}, a text field has the focus: {}",
            self.app_id
                .as_deref()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or("not known"),
            self.text_field.word()
        )
    }
}

/// The macOS Accessibility roles of a text field.
const TEXT_FIELD_ROLES: &[&str] = &["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];

/// The macOS Accessibility roles that are never a text field nor hold one
/// with the focus.
const NO_TEXT_FIELD_ROLES: &[&str] = &[
    "AXApplication",
    "AXWindow",
    "AXSheet",
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXPopUpButton",
    "AXMenuButton",
    "AXMenu",
    "AXMenuBar",
    "AXMenuBarItem",
    "AXMenuItem",
    "AXList",
    "AXTable",
    "AXOutline",
    "AXRow",
    "AXCell",
    "AXImage",
    "AXSlider",
    "AXToolbar",
    "AXTabGroup",
    "AXDisclosureTriangle",
];

/// Whether the focused element of the role `role` is a text field, by its
/// Accessibility role on macOS; `None`: no element, or the application
/// didn't answer.
pub fn text_field_of_role(role: Option<&str>) -> TextFieldFocus {
    match role {
        Some(role) if TEXT_FIELD_ROLES.contains(&role) => TextFieldFocus::Yes,
        Some(role) if NO_TEXT_FIELD_ROLES.contains(&role) => TextFieldFocus::No,
        _ => TextFieldFocus::NotKnown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roles_of_text_fields_say_yes() {
        for role in ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"] {
            assert_eq!(
                text_field_of_role(Some(role)),
                TextFieldFocus::Yes,
                "{role}"
            );
        }
    }

    #[test]
    fn roles_that_are_never_a_text_field_say_no() {
        for role in ["AXWindow", "AXButton", "AXList", "AXTable", "AXMenuItem"] {
            assert_eq!(text_field_of_role(Some(role)), TextFieldFocus::No, "{role}");
        }
    }

    /// Terminals, Electron and web pages name their fields otherwise: that
    /// is never "no".
    #[test]
    fn roles_that_may_hold_a_text_field_and_no_answer_say_not_known() {
        for role in [
            Some("AXWebArea"),
            Some("AXGroup"),
            Some("AXScrollArea"),
            Some("AXUnknown"),
            Some(""),
            None,
        ] {
            assert_eq!(
                text_field_of_role(role),
                TextFieldFocus::NotKnown,
                "{role:?}"
            );
        }
    }

    #[test]
    fn the_log_line_names_the_identifier_and_the_focus_only() {
        let place = InsertionPlace {
            app_id: Some("com.apple.TextEdit".to_string()),
            text_field: TextFieldFocus::Yes,
        };
        assert_eq!(
            place.log_line(),
            "The text goes in now: application in front com.apple.TextEdit, a text field has the focus: yes"
        );
        assert_eq!(
            InsertionPlace::not_known().log_line(),
            "The text goes in now: application in front not known, a text field has the focus: not known"
        );
        let place = InsertionPlace {
            app_id: Some(" ".to_string()),
            text_field: TextFieldFocus::No,
        };
        assert!(place
            .log_line()
            .ends_with("front not known, a text field has the focus: no"));
    }
}
