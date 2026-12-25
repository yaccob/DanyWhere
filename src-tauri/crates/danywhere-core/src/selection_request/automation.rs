//! DanyWhere: the selection on request where the system asks the
//! application in front through an accessibility interface that gives
//! elements and their text patterns, as Windows' UI Automation does: the
//! rule that turns what the platform found into an answer
//! ([`SelectionAnswer`]), over a port ([`AutomationPort`]) that tests
//! replace.
//!
//! **What is asked, read-only.** The focused element of the window in
//! front: the selection of its text pattern (UI Automation's `TextPattern`,
//! or `TextPattern2`, `GetSelection`), else, for a simple edit field, its
//! value cut to its selected range; where the focused element has neither,
//! its parents' text pattern, up to [`PARENTS`] of them (a browser's
//! document around a focused link). No focus moves, no key is pressed,
//! nothing is copied.
//!
//! **The checks, in this order,** each ending the request with its reason:
//! no window in front (not given away), DanyWhere itself, an excluded
//! application, a program run as administrator while DanyWhere isn't
//! (Windows keeps it out of reach: [`NoSelection::RunsAsAdministrator`]),
//! then the focused element: a password field is never read
//! ([`NoSelection::SecretField`]), on every look.
//!
//! **Time,** by [`super::patience`], as on macOS: an application that gives
//! no element or no pattern yet (a browser or an Electron application
//! builds its tree only once a client asks, so a first press finds none)
//! is looked at again every `POLL` for up to `TREE_WAIT`, and the overlay
//! says that the selection is being read; an empty selection is looked at
//! again for `EMPTY_AGAIN`, `EMPTY_AGAIN_KNOWN` in an application read
//! before. Every look first checks that the same window is in front, and a
//! text read is taken only where it still is after the look (else
//! [`NoSelection::AppChanged`]); the focused element counts only inside
//! that window. The waits go by the port's clock, so looks that take their
//! time count too, and all of them end at `READ_LIMIT` from the request's
//! start. The call itself runs on a thread of its own with a limit
//! (the platform's), so an application that never answers holds up
//! neither the shortcuts nor the next press.
//!
//! **The clipboard as a way out.** Where the application gives nothing
//! (no pattern answered in the whole wait) or runs as administrator, the
//! clipboard's text is taken only where another program certainly put it
//! there since the last piece ([`ClipboardSince::Others`]), and the answer
//! says that it came from there ([`SelectionAnswer::FromClipboard`]); a
//! concealed copy (a password manager's) never, nor one DanyWhere or an
//! excluded application put there ([`NoSelection::ExcludedApp`]), nor,
//! while any application is excluded, one whose program can't be told
//! ([`ClipboardOwner`]). Else the answer asks to
//! copy first ([`NoSelection::CopyFirst`]), or names the administrator.
//! An application that answered "nothing selected" is believed, unless the
//! answer is an editor's stand-in's.
//!
//! **An editor's stand-in.** Monaco, the editor of VS Code and of the
//! editors built like it, draws its text itself and keeps the focus in an
//! empty field, which answers "nothing selected" whatever is selected; only
//! with its accessibility support switched on does it fill the field with
//! the lines around the cursor and their selection. The field is told by
//! the classes its page gives it ([`STAND_INS`]) and by holding no text of
//! its own ([`stands_in`]), never by the empty selection alone, and counts
//! as an application that gives nothing, whatever the document around it
//! answers. It ends every wait at once, since it is no tree still being
//! built. One that holds text is read and believed as any other field.
//!
//! Nothing here logs a text or a window's title.

use std::cell::Cell;
use std::sync::Mutex;
use std::time::Duration;

use super::patience::{self, AskedApps, Known};
use super::primary::ClipboardSince;
use super::{NoSelection, SelectionAnswer};
use crate::context_collection::NewPiece;
use crate::dictation_context;

/// How many parents of the focused element are asked for their text
/// pattern.
pub const PARENTS: usize = 8;

/// The fields that stand in for an editor's text, each by the classes it
/// carries all of, whatever others it has besides: Monaco's `EditContext`
/// and its text area, of which its setting `editor.editContext` chooses one.
const STAND_INS: &[&[&str]] = &[
    &["native-edit-context"],
    &["inputarea", "monaco-mouse-cursor-text"],
];

/// How much of a field's own text is read to tell whether it holds any:
/// more than a name is long.
const OWN_TEXT_CHARS: usize = 1000;

/// The window in front, as the platform found it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FrontWindow {
    /// Its process: for a UWP app the app's own, not the frame's
    /// (`ApplicationFrameHost.exe`).
    pub pid: i32,
    /// The window itself (Windows: its handle), so that a read of another
    /// window of the same application is told apart; 0 where unknown.
    pub window: u64,
    /// Its program (Windows: the exe's file name), as excluded
    /// applications name it.
    pub app_id: String,
    /// Its application's name.
    pub app_name: String,
    /// The program of the frame it sits in, where that is another one
    /// (Windows: a UWP app's `ApplicationFrameHost.exe`, the name History
    /// and a dictation's context give such an app), which excluded
    /// applications may name too.
    pub frame: Option<String>,
    /// Its title, where known.
    pub window_title: Option<String>,
    /// It is DanyWhere's own.
    pub own: bool,
    /// It runs at a higher integrity level than DanyWhere (as
    /// administrator), so the system lets DanyWhere read nothing of it.
    pub out_of_reach: bool,
}

impl FrontWindow {
    /// Whether `excluded` names its application or the frame it sits in.
    pub fn is_excluded(&self, excluded: &[String]) -> bool {
        excluded_in_frame(
            &self.app_id,
            &self.app_name,
            self.frame.as_deref(),
            excluded,
        )
    }
}

/// Whether `excluded` names the application `app_id`, `app_name`, or the
/// program of the frame its window sits in: one rule for the window in
/// front and the program of a copy.
fn excluded_in_frame(
    app_id: &str,
    app_name: &str,
    frame: Option<&str>,
    excluded: &[String],
) -> bool {
    dictation_context::is_excluded_app(app_id, app_name, excluded)
        || frame.is_some_and(|frame| dictation_context::is_excluded_app(frame, frame, excluded))
}

/// Without the window's title.
impl std::fmt::Debug for FrontWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontWindow")
            .field("pid", &self.pid)
            .field("window", &self.window)
            .field("app_id", &self.app_id)
            .field("frame", &self.frame)
            .field("own", &self.own)
            .field("out_of_reach", &self.out_of_reach)
            .finish()
    }
}

/// What one way of reading an element gave.
#[derive(Clone, PartialEq, Eq)]
pub enum TextRead {
    /// The selected text, whole.
    Selected(String),
    /// The element answered: nothing is selected.
    Empty,
    /// The element has no such pattern, or it failed.
    NoAnswer,
}

/// Without the text.
impl std::fmt::Debug for TextRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Selected(text) => write!(f, "Selected({} chars)", text.chars().count()),
            Self::Empty => f.write_str("Empty"),
            Self::NoAnswer => f.write_str("NoAnswer"),
        }
    }
}

/// The clipboard as the way out: whether another program put its text
/// there since the last piece, and which program holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clipboard {
    pub since: ClipboardSince,
    pub owner: ClipboardOwner,
}

/// The program that put what the clipboard holds there, read in the same
/// moment as its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardOwner {
    /// Its program (Windows: the exe's file name) and name, as excluded
    /// applications name them; `own`: DanyWhere itself.
    Program {
        app_id: String,
        app_name: String,
        own: bool,
        /// The program of the frame its window sits in, where that is
        /// another one (Windows: a UWP app's `ApplicationFrameHost.exe`),
        /// which excluded applications may name too.
        frame: Option<String>,
    },
    /// Not known (a clipboard written without a window).
    Unknown,
}

/// What the rule needs of the platform. Each call answers within the
/// platform's own short limit.
pub trait AutomationPort {
    /// An element of the application's tree.
    type Element;
    /// The window in front.
    fn front(&self) -> Option<FrontWindow>;
    /// The focused element, where it lies in the window `front` (a web
    /// view's or a UWP app's content may belong to a process of its own).
    fn focused(&self, front: &FrontWindow) -> Option<Self::Element>;
    /// The element's parent, up to its window; none above it.
    fn parent(&self, element: &Self::Element) -> Option<Self::Element>;
    /// The element is marked as a password field.
    fn is_password(&self, element: &Self::Element) -> bool;
    /// The selection of the element's text pattern.
    fn text_selection(&self, element: &Self::Element) -> TextRead;
    /// A simple edit field's value cut to its selected range.
    fn edit_selection(&self, element: &Self::Element) -> TextRead;
    /// The classes the element's page or toolkit gave it, separated by
    /// blanks (UI Automation's `ClassName`; Chromium passes the HTML ones on).
    fn class_name(&self, element: &Self::Element) -> Option<String>;
    /// The element's name, as a screen reader says it.
    fn name(&self, element: &Self::Element) -> Option<String>;
    /// The text the element itself holds, selected or not, at most its
    /// first `most` characters; none where it can't be read.
    fn own_text(&self, element: &Self::Element, most: usize) -> Option<String>;
    /// The clipboard, as far as it is certain who put it there since the
    /// last piece, with the program that holds it.
    fn clipboard_since_last_piece(&self) -> Clipboard;
    /// Waits `duration`.
    fn pause(&self, duration: Duration);
    /// A clock that only goes forward, from any start.
    fn now(&self) -> Duration;
}

/// The answer to a request, from what `port` finds; `excluded`: the
/// applications excluded from context; `asked`: what earlier requests
/// learnt of the applications; `waiting`: called once when a wait the
/// person should hear of begins.
pub fn answer<P: AutomationPort>(
    port: &P,
    excluded: &[String],
    asked: &Mutex<AskedApps>,
    waiting: &dyn Fn(),
) -> SelectionAnswer {
    use NoSelection::*;
    let no = SelectionAnswer::None;
    let Some(front) = port.front() else {
        return no(NotGivenAway);
    };
    if front.own {
        return no(OwnApp);
    }
    if front.is_excluded(excluded) {
        return no(ExcludedApp);
    }
    if front.out_of_reach {
        return from_clipboard_or(port, excluded, RunsAsAdministrator);
    }
    let known = || {
        asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .known(front.pid, &front.app_id)
    };
    let note = |what: Known| {
        asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .note(front.pid, &front.app_id, what);
    };
    let read = Read {
        port,
        front: &front,
        started: port.now(),
        said: Cell::new(false),
        waiting,
    };
    let mut last = read.look();
    // A tree that isn't there yet: waited for, as `patience` says.
    if matches!(last, Looked::Nothing) {
        let before = known();
        match read.wait(patience::tree_wait(before), &mut last, |looked| {
            !matches!(looked, Looked::Nothing)
        }) {
            Waited::AppChanged => return no(AppChanged),
            Waited::Over => {
                note(Known::GaveNoTree);
                return from_clipboard_or(port, excluded, CopyFirst);
            }
            Waited::Got => {
                if before != Known::Read {
                    note(Known::GaveTree);
                }
            }
        }
    }
    // An empty selection, asked again for a while: it may not be filled in
    // yet.
    if matches!(last, Looked::Empty) {
        match read.wait(patience::empty_again(known()), &mut last, |looked| {
            matches!(looked, Looked::Text(_) | Looked::Secret | Looked::StandIn)
        }) {
            Waited::AppChanged => return no(AppChanged),
            Waited::Over | Waited::Got => {}
        }
    }
    // What was read is the checked window's only while it is still in
    // front: a switch during the last look may have read another one.
    if matches!(last, Looked::Text(_) | Looked::StandIn) && !read.still_in_front() {
        return no(AppChanged);
    }
    match last {
        Looked::Text(text) => {
            note(Known::Read);
            let name = dictation_context::clean_app_name(&front.app_name);
            let window_title = front
                .window_title
                .as_deref()
                .and_then(|raw| dictation_context::clean_window_title(raw, &name));
            SelectionAnswer::Text(NewPiece {
                text,
                app_name: Some(name),
                app_id: Some(front.app_id.clone()),
                window_title,
            })
        }
        Looked::Secret => no(SecretField),
        Looked::Empty => {
            note(Known::Read);
            no(NothingSelected)
        }
        // An editor that gives nothing, or a tree that came and went again.
        Looked::StandIn | Looked::Nothing => from_clipboard_or(port, excluded, CopyFirst),
    }
}

/// The clipboard's text where another program put it there since the last
/// piece, else `reason`: never what DanyWhere or an excluded application
/// put there, nor, while any application is excluded, what a program that
/// can't be told put there.
fn from_clipboard_or<P: AutomationPort>(
    port: &P,
    excluded: &[String],
    reason: NoSelection,
) -> SelectionAnswer {
    let Clipboard { since, owner } = port.clipboard_since_last_piece();
    match since {
        ClipboardSince::Others(text) if has_words(&text) => {
            match owner {
                ClipboardOwner::Program { own: true, .. } => return SelectionAnswer::None(reason),
                ClipboardOwner::Program {
                    app_id,
                    app_name,
                    frame,
                    ..
                } if excluded_in_frame(&app_id, &app_name, frame.as_deref(), excluded) => {
                    return SelectionAnswer::None(NoSelection::ExcludedApp)
                }
                ClipboardOwner::Unknown if !excluded.is_empty() => {
                    return SelectionAnswer::None(reason)
                }
                ClipboardOwner::Program { .. } | ClipboardOwner::Unknown => {}
            }
            SelectionAnswer::FromClipboard(NewPiece {
                text,
                app_name: None,
                app_id: None,
                window_title: None,
            })
        }
        ClipboardSince::Others(_)
        | ClipboardSince::Own
        | ClipboardSince::Unknown
        | ClipboardSince::Secret
        | ClipboardSince::Concealed => SelectionAnswer::None(reason),
    }
}

/// Whether `element`, whose text has no selection, only stands in for an
/// editor's text: it has the classes of one ([`STAND_INS`]) and gives no
/// text of its own, or no more than its name: Chromium answers with the
/// name for the text of an empty field, and there the editor says, in the
/// language it is shown in, that its text can't be reached.
fn stands_in<P: AutomationPort>(port: &P, element: &P::Element) -> bool {
    let marked = port.class_name(element).is_some_and(|classes| {
        STAND_INS.iter().any(|marks| {
            marks
                .iter()
                .all(|mark| classes.split_whitespace().any(|class| class == *mark))
        })
    });
    if !marked {
        return false;
    }
    // An embedded object's place (U+FFFC) is no text.
    let plain = |text: String| text.replace('\u{fffc}', "").trim().to_string();
    let own = port
        .own_text(element, OWN_TEXT_CHARS)
        .map(plain)
        .unwrap_or_default();
    own.is_empty() || port.name(element).map(plain) == Some(own)
}

/// Whether `text` holds anything but white space.
fn has_words(text: &str) -> bool {
    !text.trim().is_empty()
}

/// What one look at the focused element found.
enum Looked {
    /// A selected text with words.
    Text(String),
    /// A password field has the focus.
    Secret,
    /// An element answered: nothing selected (or white space only).
    Empty,
    /// The focus is in an editor's stand-in, which knows nothing of the
    /// editor's selection.
    StandIn,
    /// No focused element, or none of it and its parents answered.
    Nothing,
}

/// How a wait ended.
enum Waited {
    Got,
    Over,
    AppChanged,
}

/// One request's looks at `front`.
struct Read<'a, P: AutomationPort> {
    port: &'a P,
    front: &'a FrontWindow,
    /// When the request began, by the port's clock.
    started: Duration,
    /// The person was told that the read waits.
    said: Cell<bool>,
    waiting: &'a dyn Fn(),
}

impl<P: AutomationPort> Read<'_, P> {
    /// The focused element and, where it doesn't answer, its parents.
    fn look(&self) -> Looked {
        let Some(focused) = self.port.focused(self.front) else {
            return Looked::Nothing;
        };
        if self.port.is_password(&focused) {
            return Looked::Secret;
        }
        let found = |read: TextRead| match read {
            TextRead::Selected(text) if has_words(&text) => Some(Looked::Text(text)),
            TextRead::Selected(_) | TextRead::Empty => Some(Looked::Empty),
            TextRead::NoAnswer => None,
        };
        let own = found(self.port.text_selection(&focused))
            .or_else(|| found(self.port.edit_selection(&focused)));
        if !matches!(own, Some(Looked::Text(_))) && stands_in(self.port, &focused) {
            return Looked::StandIn;
        }
        if let Some(looked) = own {
            return looked;
        }
        let mut element = focused;
        for _ in 0..PARENTS {
            let Some(parent) = self.port.parent(&element) else {
                break;
            };
            if let Some(looked) = found(self.port.text_selection(&parent)) {
                return looked;
            }
            element = parent;
        }
        Looked::Nothing
    }

    /// Whether the window checked is still the one in front.
    fn still_in_front(&self) -> bool {
        self.port
            .front()
            .is_some_and(|now| now.pid == self.front.pid && now.window == self.front.window)
    }

    /// Looks again every `POLL` for up to `limit` (and no longer than
    /// `READ_LIMIT` since the request began), by the clock, so looks that
    /// take their time count too, as long as the same window is in front,
    /// until `enough` says so of what `last` now holds; a password field
    /// ends every wait.
    fn wait(&self, limit: Duration, last: &mut Looked, enough: impl Fn(&Looked) -> bool) -> Waited {
        if limit >= patience::SHOW_READING && !self.said.get() {
            self.said.set(true);
            (self.waiting)();
        }
        let from = self.port.now();
        loop {
            let after = self.port.now() + patience::POLL;
            if after > from + limit || after > self.started + patience::READ_LIMIT {
                return Waited::Over;
            }
            self.port.pause(patience::POLL);
            if !self.still_in_front() {
                return Waited::AppChanged;
            }
            let looked = self.look();
            // What a look found counts, but a tree that answered once
            // doesn't go back to nothing.
            if !(matches!(looked, Looked::Nothing) && !matches!(last, Looked::Nothing)) {
                *last = looked;
            }
            if matches!(last, Looked::Secret) || enough(last) {
                return Waited::Got;
            }
        }
    }
}

#[cfg(test)]
mod tests;
