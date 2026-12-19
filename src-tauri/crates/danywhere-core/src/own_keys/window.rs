//! Where a text went in, so that a key DanyWhere sends after a wait goes
//! only there (`FrontWindow::still`).

use std::sync::Arc;

/// Where a text went in, as the platform names it, so that a key DanyWhere
/// sends after a wait goes only there ([`FrontWindow::still`]).
#[derive(Debug, Clone)]
pub struct FrontWindow {
    /// What the system names as in front: macOS the application's process,
    /// Windows the foreground window, X11 the active window.
    pub front: String,
    /// Inside it, the window with the keyboard focus, where the system says
    /// (macOS: the application's `AXFocusedWindow`, through Accessibility);
    /// `None` where it doesn't, or the application didn't answer in time.
    pub focused: Option<FocusedWindow>,
}

impl FrontWindow {
    /// `front` alone: the system says nothing of a window inside it.
    pub fn named(front: impl Into<String>) -> Self {
        Self {
            front: front.into(),
            focused: None,
        }
    }

    /// `front` with the window inside it that has the keyboard focus.
    pub fn with_focus(front: impl Into<String>, focused: FocusedWindow) -> Self {
        Self {
            front: front.into(),
            focused: Some(focused),
        }
    }

    /// Whether `now` is still this place: the same front, and the same
    /// focused window where it is known both times. Where the application
    /// didn't say either time, the front alone decides: the key then goes
    /// into the application the text went into, as before DanyWhere
    /// compared windows, rather than stay away from a window that never
    /// changed.
    pub fn still(&self, now: &FrontWindow) -> bool {
        self.front == now.front
            && match (&self.focused, &now.focused) {
                (Some(then), Some(now)) => then.same_as(now),
                _ => true,
            }
    }
}

/// Where a text went in, as a key after it gets it: the window, taken right
/// before the text went in, and whether the text's way paused since in a
/// way the person could switch windows in (`paused`): the receipt-sequenced
/// paste waits for the application to read the text and for its reads to
/// go quiet, "Forward Typed Keys" pastes the keys typed meanwhile, the
/// input method waits for its answer, a paste script of the person's own
/// runs as long as it takes ([`Place::before_a_script`]). Such a pause
/// counts as a wait for the modifier keys does: the key goes out only into
/// the same place ([`FrontWindow::still`]).
#[derive(Debug, Clone, Default)]
pub struct Place {
    pub window: Option<FrontWindow>,
    pub paused: bool,
}

impl Place {
    /// `window`, taken right before the text went in, the key following at
    /// once: a paste or typing and its short wait.
    pub fn right_before(window: Option<FrontWindow>) -> Self {
        Self {
            window,
            paused: false,
        }
    }

    /// `window`, taken right before a paste script of the person's own
    /// put the text in: its time is a pause, since nothing says how long
    /// it runs and the person may switch windows meanwhile. Where the
    /// system names no window (Wayland) the key goes out at once after the
    /// script, as before, rather than never: there is nothing to compare,
    /// and such a script is a usual way there.
    pub fn before_a_script(window: Option<FrontWindow>) -> Self {
        Self {
            paused: window.is_some(),
            window,
        }
    }

    /// `window`, taken before the text went in, with a pause since in
    /// which the person could switch windows.
    pub fn before_a_pause(window: Option<FrontWindow>) -> Self {
        Self {
            window,
            paused: true,
        }
    }
}

impl From<Option<FrontWindow>> for Place {
    fn from(window: Option<FrontWindow>) -> Self {
        Self::right_before(window)
    }
}

/// A window with the keyboard focus as the platform holds it (macOS: an
/// `AXUIElement`), which only the platform can compare ([`SameWindow`]).
#[derive(Clone)]
pub struct FocusedWindow(Arc<dyn SameWindow>);

/// How the platform tells whether two focused windows are one
/// ([`FocusedWindow`]).
pub trait SameWindow: Send + Sync + 'static {
    /// Whether `other` is the same window; `other` may be of another kind.
    fn same_as(&self, other: &dyn SameWindow) -> bool;
    /// For the platform to find its own kind in `other`.
    fn as_any(&self) -> &dyn std::any::Any;
}

impl FocusedWindow {
    pub fn new(window: impl SameWindow) -> Self {
        Self(Arc::new(window))
    }

    /// A window the platform names by a string: equal names, one window.
    pub fn named(name: impl Into<String>) -> Self {
        Self::new(Named(name.into()))
    }

    pub fn same_as(&self, other: &FocusedWindow) -> bool {
        self.0.same_as(other.0.as_ref())
    }
}

impl std::fmt::Debug for FocusedWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FocusedWindow")
    }
}

/// A focused window named by a string ([`FocusedWindow::named`]).
struct Named(String);

impl SameWindow for Named {
    fn same_as(&self, other: &dyn SameWindow) -> bool {
        other
            .as_any()
            .downcast_ref::<Named>()
            .is_some_and(|other| other.0 == self.0)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
