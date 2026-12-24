//! DanyWhere: how large a window of the app's own shows its page: ⌘+, ⌘− and
//! ⌘0 (Ctrl on Windows and Linux) go through [`SIZES`] and back to
//! [`NORMAL`]. The web view lays the page out anew at that size, as a
//! browser does, so texts break where the window ends; nothing on the page
//! scales itself.
//!
//! Each window has a size of its own, kept by its label, so that the
//! settings on a large screen don't change History on a small one, and a
//! window that is added needs no code for it: one that has no size yet
//! begins at the one the person chose last, in whichever window. A window
//! that is there as another one's size changes keeps what it shows.
//!
//! [`NORMAL`] is the web view's own size, which on Windows holds the text
//! size of the system's accessibility settings already: WebView2 counts it
//! apart from the size set here (`RasterizationScale` beside `ZoomFactor`),
//! so the two multiply and ⌘0 goes back to the system's, never below it.
//!
//! The recording overlay has no size: it isn't one of the app's own windows
//! (`app_windows::is_own`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_windows;
use crate::settings_access::{self, SettingsAccess};

/// The sizes a window can have, in percent: the steps Safari has around
/// 100 %, up to the 200 % every page has to hold.
pub const SIZES: [u16; 7] = [85, 100, 115, 125, 150, 175, 200];

/// The size of a window nobody changed.
pub const NORMAL: u16 = 100;

/// The windows' sizes in percent, as the settings keep them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(default)]
pub struct WindowZoom {
    /// The size chosen last, in whichever window: where one without a size
    /// of its own begins.
    pub last: u16,
    /// Each window's own size, by the window's label.
    pub windows: BTreeMap<String, u16>,
}

impl Default for WindowZoom {
    fn default() -> Self {
        Self {
            last: NORMAL,
            windows: BTreeMap::new(),
        }
    }
}

/// What a key, a menu's entry or a button asks of a window's size.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ZoomStep {
    Larger,
    Smaller,
    /// Back to [`NORMAL`].
    Normal,
}

/// The size nearest to `stored`, which a hand or another version may have
/// written.
fn nearest(stored: u16) -> u16 {
    SIZES
        .into_iter()
        .min_by_key(|size| size.abs_diff(stored))
        .unwrap_or(NORMAL)
}

impl WindowZoom {
    /// The size of the window `label`.
    pub fn of(&self, label: &str) -> u16 {
        nearest(self.windows.get(label).copied().unwrap_or(self.last))
    }

    /// The size of the window `label` as the web view takes it.
    pub fn factor(&self, label: &str) -> f64 {
        f64::from(self.of(label)) / 100.0
    }

    /// Goes one step with the window `label`; `there`: the labels of the
    /// windows there are now, each of which keeps the size it shows.
    fn step(&mut self, label: &str, step: ZoomStep, there: &[String]) {
        let now = self.of(label);
        let next = match step {
            ZoomStep::Larger => SIZES.into_iter().find(|size| *size > now),
            ZoomStep::Smaller => SIZES.into_iter().rev().find(|size| *size < now),
            ZoomStep::Normal => Some(NORMAL),
        }
        .unwrap_or(now);
        for other in there.iter().filter(|other| app_windows::is_own(other)) {
            let shown = self.of(other);
            self.windows.insert(other.clone(), shown);
        }
        self.windows.insert(label.to_string(), next);
        self.last = next;
    }
}

/// Changes the size of the window `label` by one step and keeps it; `there`:
/// the labels of the windows there are now. Every stored change has the app
/// show each window at its size (`SettingsFile::changed`). Nothing is stored
/// where nothing changes, at the largest and the smallest size.
pub fn change(
    access: &(impl SettingsAccess + ?Sized),
    label: &str,
    step: ZoomStep,
    there: &[String],
) -> Result<(), String> {
    if !app_windows::is_own(label) {
        return Err(format!("The window {label} has no size of its own"));
    }
    let stepped = |zoom: &WindowZoom| {
        let mut next = zoom.clone();
        next.step(label, step, there);
        next
    };
    let now = settings_access::read(access).window_zoom;
    if stepped(&now).of(label) == now.of(label) {
        return Ok(());
    }
    settings_access::update(access, |settings| {
        settings.window_zoom = stepped(&settings.window_zoom);
        Ok(())
    })
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_windows::{MAIN, OVERLAY, SETTINGS};
    use crate::fake_app::FakeApp;
    use crate::settings::{self, AppSettings};
    use ZoomStep::{Larger, Normal, Smaller};

    fn app() -> FakeApp {
        FakeApp::with(&settings::get_default_settings())
    }

    fn both() -> Vec<String> {
        [MAIN, SETTINGS].map(String::from).to_vec()
    }

    fn zoom(app: &FakeApp) -> WindowZoom {
        settings_access::read(app).window_zoom
    }

    fn press(app: &FakeApp, label: &str, step: ZoomStep) -> u16 {
        change(app, label, step, &both()).unwrap();
        zoom(app).of(label)
    }

    #[test]
    fn the_keys_go_through_every_size_and_stop_at_the_ends() {
        let app = app();
        let up: Vec<u16> = (0..7).map(|_| press(&app, SETTINGS, Larger)).collect();
        assert_eq!(up, [115, 125, 150, 175, 200, 200, 200]);
        let down: Vec<u16> = (0..8).map(|_| press(&app, SETTINGS, Smaller)).collect();
        assert_eq!(down, [175, 150, 125, 115, 100, 85, 85, 85]);
        assert_eq!(press(&app, SETTINGS, Normal), 100);
        assert_eq!(press(&app, SETTINGS, Normal), 100);
    }

    #[test]
    fn a_window_keeps_its_size_while_another_one_changes() {
        let app = app();
        press(&app, SETTINGS, Larger);
        press(&app, SETTINGS, Larger);
        assert_eq!(zoom(&app).of(MAIN), 100, "History was there and stays");
        press(&app, MAIN, Smaller);
        assert_eq!(zoom(&app).of(MAIN), 85);
        assert_eq!(zoom(&app).of(SETTINGS), 125);
        press(&app, MAIN, Normal);
        assert_eq!(zoom(&app).of(SETTINGS), 125, "⌘0 is the window's too");
    }

    #[test]
    fn a_window_that_never_had_a_size_begins_at_the_one_chosen_last() {
        let app = app();
        assert_eq!(zoom(&app).of("any window to come"), 100);
        press(&app, SETTINGS, Larger);
        press(&app, SETTINGS, Larger);
        assert_eq!(zoom(&app).of("any window to come"), 125);
        // It goes on from there, and the others stay.
        assert_eq!(press(&app, "any window to come", Larger), 150);
        assert_eq!(zoom(&app).of(SETTINGS), 125);
        assert_eq!(zoom(&app).of(MAIN), 100);
        press(&app, SETTINGS, Normal);
        assert_eq!(zoom(&app).of("yet another one"), 100);
    }

    /// The main window alone is there: the settings, opened later for the
    /// first time, begin as large as it.
    #[test]
    fn a_window_that_is_not_there_yet_follows_the_first_choice() {
        let app = app();
        change(&app, MAIN, Larger, &[MAIN.to_string()]).unwrap();
        assert_eq!(zoom(&app).of(SETTINGS), 115);
    }

    #[test]
    fn the_recording_overlay_never_has_a_size() {
        let app = app();
        assert!(change(&app, OVERLAY, Larger, &both()).is_err());
        change(&app, MAIN, Larger, &[OVERLAY.to_string()]).unwrap();
        assert!(!zoom(&app).windows.contains_key(OVERLAY));
        assert_eq!(
            zoom(&app).windows,
            BTreeMap::from([(MAIN.to_string(), 115)])
        );
    }

    #[test]
    fn at_the_largest_size_nothing_is_stored() {
        let app = app();
        for _ in 0..5 {
            press(&app, MAIN, Larger);
        }
        let kept = zoom(&app);
        change(&app, MAIN, Larger, &["one more".to_string()]).unwrap();
        assert_eq!(zoom(&app), kept);
    }

    #[test]
    fn a_size_nobody_can_choose_counts_as_the_nearest_one() {
        for (stored, shown) in [
            (0, 85),
            (90, 85),
            (110, 115),
            (199, 200),
            (u16::MAX, 200),
            (125, 125),
        ] {
            let zoom = WindowZoom {
                last: stored,
                windows: BTreeMap::from([(MAIN.to_string(), stored)]),
            };
            assert_eq!(zoom.of(MAIN), shown, "{stored}");
            assert_eq!(zoom.of(SETTINGS), shown, "{stored}");
        }
        assert_eq!(WindowZoom::default().factor(MAIN), 1.0);
    }

    /// A store from before has none, and one that holds nonsense loses the
    /// nonsense alone.
    #[test]
    fn a_store_without_it_reads_as_the_normal_size() {
        let mut store = serde_json::to_value(settings::get_default_settings()).unwrap();
        let map = store.as_object_mut().unwrap();
        assert!(map.remove("window_zoom").is_some());
        let read: AppSettings = serde_json::from_value(store).unwrap();
        assert_eq!(read.window_zoom, WindowZoom::default());
        assert!(SIZES.contains(&NORMAL));
        // The window's own list, which switches its buttons off at the ends.
        let window = include_str!("../../../../src/lib/windowSize.ts");
        assert!(window.contains(&format!("WINDOW_SIZES = {SIZES:?};")));
        assert!(SIZES.windows(2).all(|two| two[0] < two[1]));
    }
}
