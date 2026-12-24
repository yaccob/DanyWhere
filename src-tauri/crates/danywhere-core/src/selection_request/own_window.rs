//! DanyWhere: the selection on request with one of DanyWhere's own windows in
//! front: the window itself says what is selected in the text field that has
//! the focus, on every system alike, and [`read_now`] turns that into the
//! answer; with any other application in front the system's reader
//! ([`SelectionOnRequest`]) answers as ever.
//!
//! **Why not through the system.** Its accessibility interface would ask
//! DanyWhere's own process, whose answer needs the main thread and, on macOS,
//! Accessibility; Linux's primary selection names no owner on Wayland and
//! holds a dictation DanyWhere wrote. The window knows what is selected in it
//! and which of its fields holds a key, and needs none of them.
//!
//! **Never a secret.** A field for a key or a password never hands its text
//! out: the window says [`WindowSelection::Secret`] in its place, also while
//! the key is shown (`src/lib/ownSelection.ts`), so the text never leaves the
//! page.
//!
//! **No standstill.** The window is asked by an event and answers by a
//! command ([`AskedSelections`]); the press's thread waits for it, never the
//! main thread, for at most [`ANSWER_WITHIN`], and holds no lock meanwhile. A
//! page that doesn't answer is "not given away".
//!
//! **The window of the press.** A press may wait for the read before it, for
//! seconds in a slow application. It takes nothing from a window of
//! DanyWhere's that the person went to in the meantime, and nothing from
//! another application where it was made in DanyWhere.
//!
//! **Only a text field.** With the focus elsewhere in the window, or nothing
//! selected in the field, nothing is taken from it. Linux's primary selection
//! may then still hold what the person highlighted in another application, and
//! is taken as with any window in front.

use std::sync::{mpsc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{NoSelection, SelectionAnswer, SelectionOnRequest};
use crate::context_collection::NewPiece;
use crate::dictation_context::is_excluded_app;
use crate::own_app::{own_window_title, OwnApp};

/// The longest a press waits for the window's answer. A page answers within
/// milliseconds; one that is busy or gone costs no more than this.
pub const ANSWER_WITHIN: Duration = Duration::from_millis(1000);

/// What a window of DanyWhere's own says of its selection.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WindowSelection {
    /// The text selected in the text field with the focus, whole.
    Selected { text: String },
    /// A text field has the focus, and nothing is selected in it.
    Nothing,
    /// A field for a key or a password has the focus.
    Secret,
    /// No text field has the focus.
    NoField,
}

/// Without the text.
impl std::fmt::Debug for WindowSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Selected { text } => write!(f, "Selected({} chars)", text.chars().count()),
            Self::Nothing => f.write_str("Nothing"),
            Self::Secret => f.write_str("Secret"),
            Self::NoField => f.write_str("NoField"),
        }
    }
}

/// DanyWhere's own windows, as a request asks them.
pub trait OwnWindows {
    /// The label of the one that has the focus, if one has it. Waits for no
    /// window.
    fn in_front(&self) -> Option<String>;
    /// What `window` has selected; `None` where it doesn't answer within
    /// [`ANSWER_WITHIN`].
    fn selection(&self, window: &str) -> Option<WindowSelection>;
    /// The title of `window`; `None` where it isn't told in a short time.
    fn title(&self, window: &str) -> Option<String>;
}

/// The label of DanyWhere's own window the person works in now, if one is in
/// front. Not a window that has the focus without the person's having gone
/// there ([`OwnApp::in_front`]): its text isn't the one they look at.
pub fn worked_in(own: &dyn OwnApp, windows: &dyn OwnWindows) -> Option<String> {
    windows.in_front().filter(|_| own.in_front())
}

/// The selection now: of DanyWhere's own window where one is in front, else
/// what `system` reads. `pressed_in` is the one that was in front at the
/// press, which may have waited for the read before it: where another one is
/// now, or one is only now, the person went on. The parameters after
/// `system` are [`SelectionOnRequest::read_now`]'s.
pub fn read_now(
    own: &dyn OwnApp,
    windows: &dyn OwnWindows,
    pressed_in: Option<&str>,
    system: &dyn SelectionOnRequest,
    excluded: &[String],
    accessibility_granted: bool,
    waiting: &dyn Fn(),
) -> SelectionAnswer {
    let no = SelectionAnswer::None;
    let in_front = || worked_in(own, windows);
    let front = in_front();
    if front.as_deref() != pressed_in {
        return no(NoSelection::AppChanged);
    }
    let Some(window) = front else {
        return system.read_now(excluded, accessibility_granted, waiting);
    };
    let (id, name) = (own.id(), own.name());
    if is_excluded_app(&id, &name, excluded) {
        return no(NoSelection::ExcludedApp);
    }
    let reason = match windows.selection(&window) {
        Some(WindowSelection::Selected { text }) if !text.trim().is_empty() => {
            let window_title = windows
                .title(&window)
                .and_then(|title| own_window_title(&title, &name));
            // The person went on while the window answered.
            if in_front().as_deref() != Some(window.as_str()) {
                return no(NoSelection::AppChanged);
            }
            system.piece_taken();
            return SelectionAnswer::Text(NewPiece {
                text,
                app_name: Some(name),
                app_id: Some(id),
                window_title,
            });
        }
        Some(WindowSelection::Secret) => return no(NoSelection::SecretField),
        Some(WindowSelection::Selected { .. } | WindowSelection::Nothing) => {
            NoSelection::NothingSelected
        }
        Some(WindowSelection::NoField) => NoSelection::OwnApp,
        None => NoSelection::NotGivenAway,
    };
    if system.keeps_old_selections() {
        let answer = system.read_now(excluded, accessibility_granted, waiting);
        if matches!(
            answer,
            SelectionAnswer::Text(_)
                | SelectionAnswer::None(NoSelection::MarkedSecret | NoSelection::ExcludedApp)
        ) {
            return answer;
        }
    }
    no(reason)
}

/// The requests to a window that wait for its answer: each has a number,
/// which the window's answer names, so that a late one counts for none.
#[derive(Default)]
pub struct AskedSelections(Mutex<Asked>);

#[derive(Default)]
struct Asked {
    last: u32,
    waiting: Option<(u32, mpsc::Sender<WindowSelection>)>,
}

impl AskedSelections {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks a window with `tell`, which gets the request's number, and waits
    /// for its answer for up to `limit`.
    pub fn ask(
        &self,
        tell: impl FnOnce(u32) -> Result<(), String>,
        limit: Duration,
    ) -> Option<WindowSelection> {
        let (answer, answered) = mpsc::channel();
        let number = {
            let mut asked = self.asked();
            asked.last = asked.last.wrapping_add(1);
            asked.waiting = Some((asked.last, answer));
            asked.last
        };
        let selection = match tell(number) {
            Ok(()) => answered.recv_timeout(limit).ok(),
            Err(error) => {
                log::warn!("Selection: a window of DanyWhere's own can't be asked: {error}");
                None
            }
        };
        let mut asked = self.asked();
        if asked.waiting.as_ref().is_some_and(|(it, _)| *it == number) {
            asked.waiting = None;
        }
        selection
    }

    /// The window's answer to the request `asked`.
    pub fn answer(&self, asked: u32, selection: WindowSelection) {
        let waiting = self.asked().waiting.take_if(|(it, _)| *it == asked);
        if let Some((_, answer)) = waiting {
            // Nobody waits any more where its limit is over.
            let _ = answer.send(selection);
        }
    }
}

#[cfg(test)]
mod tests;
