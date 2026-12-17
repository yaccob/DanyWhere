//! DanyWhere: the ways to read the selection of an application through
//! Accessibility, without the platform, over a [`SelectionPlatform`] that
//! tests replace (the platform package, WP-A). No `cfg` here, so every
//! system's tests run it; only macOS reads through it (`on_request`).
//!
//! The order, from the measurement of 2026-11-29 (sidecar note
//! `2026-11-29_2235_markierung-als-kontext`, "Ergebnis der Messung"):
//! `AXSelectedText`; empty: the text markers of the element, else of the
//! web area above it (Safari pages, Mail) ([`look_up`]). Where an
//! application has no focused element (Chromium, Electron), `on_request`
//! asks it for its accessibility tree first.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::time::Duration;

/// The application in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontApp {
    pub id: String,
    pub name: String,
    pub pid: i32,
}

/// What a platform does for reading a selection (macOS: Accessibility).
/// Every call is answered at once or within the platform's own short time
/// limit. Nothing here presses a key or touches the clipboard.
pub trait SelectionPlatform {
    /// An element of an application's accessibility tree.
    type Element: Clone + Send + Sync + 'static;

    /// The application in front.
    fn front_app(&self) -> Option<FrontApp>;
    /// Secure Input is on (a password field anywhere has the keyboard).
    fn secure_input(&self) -> bool;
    /// The focused element of the application with process `pid`.
    fn focused_element(&self, pid: i32) -> Option<Self::Element>;
    /// Asks the application `pid` to build its accessibility tree
    /// (`AXManualAccessibility`; `enhanced`: also `AXEnhancedUserInterface`,
    /// which Chromium browsers need).
    fn ask_for_tree(&self, pid: i32, enhanced: bool);
    /// Sets `AXEnhancedUserInterface` of the application `pid` back to
    /// false.
    fn reset_enhanced(&self, pid: i32);
    fn role(&self, element: &Self::Element) -> Option<String>;
    fn subrole(&self, element: &Self::Element) -> Option<String>;
    fn parent(&self, element: &Self::Element) -> Option<Self::Element>;
    /// `AXSelectedText`; `None` when the element doesn't answer.
    fn selected_text(&self, element: &Self::Element) -> Option<String>;
    /// The text of the element's selected text-marker range; `None` when it
    /// has none.
    fn marker_text(&self, element: &Self::Element) -> Option<String>;
    /// The length of `AXSelectedTextRange`; `None` when the element doesn't
    /// answer.
    fn selected_range(&self, element: &Self::Element) -> Option<usize>;
    fn pause(&self, duration: Duration);
    /// The title of the application's focused window, as it is known
    /// without waiting for more than one call; `None` when it isn't.
    fn window_title(&self, _pid: i32) -> Option<String> {
        None
    }
}

/// Chromium browsers: they build their accessibility tree only after
/// `AXEnhancedUserInterface` (measured with Chrome, 2026-11-29). Other apps
/// without a focused element (Electron) get `AXManualAccessibility` only:
/// the enhanced flag slows window managers and animations down.
pub(super) const CHROMIUM_BROWSERS: &[&str] = &[
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    "org.chromium.Chromium",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.Beta",
    "com.microsoft.edgemac.Dev",
    "com.microsoft.edgemac.Canary",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "company.thebrowser.Browser",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
];

/// How far up from the focused element its web area is looked for.
const WEB_AREA_DEPTH: usize = 12;

/// A selection an element has, or why it has none.
pub(super) enum Lookup {
    /// The selected text, whole.
    Found(String),
    /// The element answered: nothing is selected.
    Empty,
    /// The element doesn't tell.
    NoAnswer,
}

fn is_blank(text: &Option<String>) -> bool {
    text.as_deref().is_none_or(|t| t.trim().is_empty())
}

pub(super) fn is_secure<P: SelectionPlatform>(platform: &P, element: &P::Element) -> bool {
    const SECURE: &str = "AXSecureTextField";
    platform.role(element).as_deref() == Some(SECURE)
        || platform.subrole(element).as_deref() == Some(SECURE)
}

/// The web area above `element`, if there is one.
fn web_area_above<P: SelectionPlatform>(platform: &P, element: &P::Element) -> Option<P::Element> {
    let mut current = platform.parent(element);
    for _ in 0..WEB_AREA_DEPTH {
        let candidate = current?;
        if platform.role(&candidate).as_deref() == Some("AXWebArea") {
            return Some(candidate);
        }
        current = platform.parent(&candidate);
    }
    None
}

/// The selection of the focused `element`: `AXSelectedText`, else its text
/// markers, else those of the web area above it.
pub(super) fn look_up<P: SelectionPlatform>(platform: &P, element: &P::Element) -> Lookup {
    let selected = platform.selected_text(element);
    if !is_blank(&selected) {
        return Lookup::Found(selected.unwrap_or_default());
    }
    let markers = platform.marker_text(element);
    if !is_blank(&markers) {
        return Lookup::Found(markers.unwrap_or_default());
    }
    let mut answered = selected.is_some() || markers.is_some();
    if let Some(web_area) = web_area_above(platform, element) {
        let markers = platform.marker_text(&web_area);
        if !is_blank(&markers) {
            return Lookup::Found(markers.unwrap_or_default());
        }
        answered |= markers.is_some();
    }
    answered |= platform.selected_range(element).is_some();
    if answered {
        Lookup::Empty
    } else {
        Lookup::NoAnswer
    }
}
