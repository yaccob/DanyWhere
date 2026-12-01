//! DanyWhere: reading the selection without Accessibility, the mode a Mac
//! runs in when it may not grant DanyWhere the permission (sidecar note
//! `2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen`). Two ways,
//! neither of which needs the permission:
//!
//! - iTerm2 tells the selection of its focused session by Apple event (its
//!   session variable `selection`), with the Automation permission
//!   DanyWhere already asks for its window titles.
//! - Every other application's focused text field tells its selection to
//!   DanyWhere's input method (`InputMethod::selection`), which needs the
//!   DanyWhere input source added.
//!
//! Measured on 2026-12-01: TextEdit's document and Safari's text field and
//! editable area gave the whole selection to the input method; read-only
//! text (a web page) gives none; iTerm2's terminal selection came only by
//! Apple event. No `cfg` here, so every system's tests run it.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::reader::FrontApp;
use super::{SelectedText, SelectionAnchor, SelectionSource, TextRange};
use crate::input_method::FieldSelection;

/// What reading a selection without Accessibility needs (macOS: NSWorkspace,
/// Secure Input, an Apple event to iTerm2, DanyWhere's input method).
pub(crate) trait FieldPlatform {
    /// The application in front.
    fn front_app(&self) -> Option<FrontApp>;
    /// Secure Input is on (a password field somewhere).
    fn secure_input(&self) -> bool;
    /// The selection of iTerm2's focused session, by Apple event; `None`
    /// when DanyWhere may not ask iTerm2 or it doesn't answer in time.
    fn iterm2_selection(&self) -> Option<String>;
    /// The focused text field's selection through DanyWhere's input method;
    /// `None` when it can't tell (no source, no link, no field).
    fn field_selection(&self) -> Option<FieldSelection>;
}

/// The selection in the application in front, read without Accessibility;
/// `None` for DanyWhere itself (`own_pid`), an `excluded` application,
/// while Secure Input is on, and where nothing is selected or can be read.
pub(crate) fn read<P: FieldPlatform>(
    platform: &P,
    own_pid: i32,
    excluded: &[String],
) -> Option<SelectedText> {
    let front = platform.front_app()?;
    if front.pid == own_pid {
        return None;
    }
    if crate::dictation_context::is_excluded_app(&front.id, &front.name, excluded) {
        log::debug!("Selection: the app in front is excluded; not read");
        return None;
    }
    if platform.secure_input() {
        log::debug!("Selection: Secure Input is on; not read");
        return None;
    }
    let name = crate::dictation_context::clean_app_name(&front.name);
    let app = (front.id.as_str(), name.as_str());
    if front.id == crate::title_query::ITERM2 {
        let text = platform.iterm2_selection()?;
        return SelectedText::new(
            &text,
            SelectionSource::AppleEvent,
            app,
            Some(SelectionAnchor {
                pid: front.pid,
                range: None,
                handle: None,
            }),
        );
    }
    let field = platform.field_selection()?;
    // The field must be the application's in front: during the activation
    // round DanyWhere's own window reports a field too.
    if let Some(client) = field.client.as_deref().filter(|client| *client != front.id) {
        log::debug!(
            "Selection: the input method's field belongs to {client}, not to {}; not read",
            front.id
        );
        return None;
    }
    let text = field.text?;
    SelectedText::new(
        &text,
        SelectionSource::InputMethod,
        app,
        Some(SelectionAnchor {
            pid: front.pid,
            range: field
                .range
                .map(|(location, length)| TextRange { location, length }),
            handle: None,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const OWN_PID: i32 = 1;

    struct Fake {
        front: Option<FrontApp>,
        secure: bool,
        iterm2: Option<String>,
        field: Option<FieldSelection>,
        iterm2_asked: Cell<usize>,
        field_asked: Cell<usize>,
    }

    impl Fake {
        fn with_front(id: &str, name: &str, pid: i32) -> Self {
            Fake {
                front: Some(FrontApp {
                    id: id.into(),
                    name: name.into(),
                    pid,
                }),
                secure: false,
                iterm2: None,
                field: None,
                iterm2_asked: Cell::new(0),
                field_asked: Cell::new(0),
            }
        }

        fn textedit() -> Self {
            Self::with_front("com.apple.TextEdit", "TextEdit", 4242)
        }

        fn iterm2() -> Self {
            Self::with_front(crate::title_query::ITERM2, "iTerm2", 5151)
        }

        fn asked(&self) -> (usize, usize) {
            (self.iterm2_asked.get(), self.field_asked.get())
        }
    }

    impl FieldPlatform for Fake {
        fn front_app(&self) -> Option<FrontApp> {
            self.front.clone()
        }

        fn secure_input(&self) -> bool {
            self.secure
        }

        fn iterm2_selection(&self) -> Option<String> {
            self.iterm2_asked.set(self.iterm2_asked.get() + 1);
            self.iterm2.clone()
        }

        fn field_selection(&self) -> Option<FieldSelection> {
            self.field_asked.set(self.field_asked.get() + 1);
            self.field.clone()
        }
    }

    fn field(
        client: Option<&str>,
        range: Option<(usize, usize)>,
        text: Option<&str>,
    ) -> FieldSelection {
        FieldSelection {
            client: client.map(str::to_string),
            range,
            text: text.map(str::to_string),
        }
    }

    #[test]
    fn a_text_fields_selection_comes_through_the_input_method() {
        let mut fake = Fake::textedit();
        fake.field = Some(field(
            Some("com.apple.TextEdit"),
            Some((6, 4)),
            Some("Welt"),
        ));

        let selection = read(&fake, OWN_PID, &[]).expect("a selection");

        assert_eq!(selection.text, "Welt");
        assert_eq!(selection.source, SelectionSource::InputMethod);
        assert_eq!(selection.app_id, "com.apple.TextEdit");
        assert_eq!(selection.app_name, "TextEdit");
        let anchor = selection.anchor.expect("an anchor");
        assert_eq!(anchor.pid, 4242);
        assert_eq!(
            anchor.range,
            Some(TextRange {
                location: 6,
                length: 4
            })
        );
        assert_eq!(fake.asked(), (0, 1), "iTerm2 isn't asked for another app");
    }

    #[test]
    fn iterm2s_selection_comes_by_apple_event() {
        let mut fake = Fake::iterm2();
        fake.iterm2 = Some("error: file not found".into());
        // The input method would tell the prompt, not the selection.
        fake.field = Some(field(Some(crate::title_query::ITERM2), Some((0, 0)), None));

        let selection = read(&fake, OWN_PID, &[]).expect("a selection");

        assert_eq!(selection.text, "error: file not found");
        assert_eq!(selection.source, SelectionSource::AppleEvent);
        assert_eq!(selection.anchor.expect("an anchor").range, None);
        assert_eq!(fake.asked(), (1, 0));
    }

    #[test]
    fn nothing_selected_is_no_selection() {
        let mut iterm2 = Fake::iterm2();
        iterm2.iterm2 = Some(String::new());
        assert!(read(&iterm2, OWN_PID, &[]).is_none());
        let iterm2 = Fake::iterm2();
        assert!(read(&iterm2, OWN_PID, &[]).is_none(), "not allowed to ask");

        let mut caret = Fake::textedit();
        caret.field = Some(field(Some("com.apple.TextEdit"), Some((3, 0)), None));
        assert!(read(&caret, OWN_PID, &[]).is_none());
        let mut without_text = Fake::textedit();
        without_text.field = Some(field(Some("com.apple.TextEdit"), Some((3, 9)), None));
        assert!(read(&without_text, OWN_PID, &[]).is_none());
        let no_field = Fake::textedit();
        assert!(read(&no_field, OWN_PID, &[]).is_none());
    }

    #[test]
    fn a_field_of_another_application_is_not_read() {
        // DanyWhere's own window reports a field during the activation round.
        let mut fake = Fake::textedit();
        fake.field = Some(field(
            Some("com.yaccob.danywhere"),
            Some((0, 5)),
            Some("Hallo"),
        ));
        assert!(read(&fake, OWN_PID, &[]).is_none());
        // A field that doesn't say whose it is counts as the one in front.
        fake.field = Some(field(None, Some((0, 5)), Some("Hallo")));
        assert!(read(&fake, OWN_PID, &[]).is_some());
    }

    #[test]
    fn danywhere_an_excluded_app_and_secure_input_are_never_asked() {
        let own = Fake::with_front("com.yaccob.danywhere", "DanyWhere", OWN_PID);
        assert!(read(&own, OWN_PID, &[]).is_none());
        assert_eq!(own.asked(), (0, 0));

        let mut excluded = Fake::with_front("com.1password.1password", "1Password", 77);
        excluded.field = Some(field(None, Some((0, 6)), Some("geheim")));
        assert!(read(&excluded, OWN_PID, &["1Password".to_string()]).is_none());
        assert_eq!(excluded.asked(), (0, 0));

        let mut secure = Fake::iterm2();
        secure.secure = true;
        secure.iterm2 = Some("geheim".into());
        assert!(read(&secure, OWN_PID, &[]).is_none());
        assert_eq!(secure.asked(), (0, 0));
    }
}
