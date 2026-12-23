//! The screen the recording overlay goes to: the one holding most of the
//! window in front, else the one with the mouse pointer, else the main
//! screen. Asked when the overlay shows and, while it shows a dictation,
//! by the poll that has it follow the screen with the focus
//! (`danywhere_core::overlay_follow`, `overlay::follow`).

use danywhere_core::overlay_follow::{Found, Screen};
use danywhere_platform::input;
use danywhere_platform::window_capture;
use danywhere_platform::window_capture::ScreenRect;
use tauri::{AppHandle, PhysicalPosition, PhysicalSize};

/// The screen `monitor` is, as the poll compares screens: its position and
/// size as the system reports them.
pub(super) fn screen_of(monitor: &tauri::Monitor) -> Screen {
    Screen {
        x: monitor.position().x,
        y: monitor.position().y,
        width: monitor.size().width,
        height: monitor.size().height,
    }
}

/// DanyWhere: the monitor the overlay goes to, chosen anew at every change of
/// its state (recording, transcribing, processing, a notice) and, while it
/// shows a dictation, at every look of the poll that has it follow the
/// screen with the focus (`overlay::follow`): the one holding most of the
/// frontmost window, else the one with the mouse pointer, else the main
/// screen.
///
/// Handy took the monitor with the mouse pointer, which it learned from
/// Enigo. Without Accessibility Enigo doesn't start, so on macOS the overlay
/// then always showed on the main screen. The window frame and the pointer
/// now come from `window_capture`, which needs no permission on macOS or
/// Windows; Enigo still tells the pointer on Linux.
pub(super) fn overlay_monitor(app_handle: &AppHandle) -> Option<tauri::Monitor> {
    monitor_told(app_handle, true).map(|(monitor, _)| monitor)
}

/// [`overlay_monitor`] without its log line, for the poll's looks, four a
/// second, and what such a look found.
pub(super) fn overlay_monitor_quietly(app_handle: &AppHandle) -> Option<(tauri::Monitor, Found)> {
    monitor_told(app_handle, false).map(|(monitor, choice)| {
        let found = Found {
            screen: screen_of(&monitor),
            by_window: matches!(choice, OverlayScreen::Window(_)),
        };
        (monitor, found)
    })
}

fn monitor_told(app_handle: &AppHandle, logged: bool) -> Option<(tauri::Monitor, OverlayScreen)> {
    let monitors = app_handle.available_monitors().unwrap_or_default();
    let screens: Vec<ScreenRect> = monitors
        .iter()
        .map(|monitor| {
            // Windows compares everything in physical pixels; macOS and Linux
            // in points (see `monitor_bounds`).
            let divisor = if cfg!(target_os = "windows") {
                1.0
            } else {
                monitor.scale_factor()
            };
            monitor_bounds(*monitor.position(), *monitor.size(), divisor)
        })
        .collect();
    let window = window_capture::frontmost_window_frame();
    let cursor = window_capture::cursor_location().or_else(|| {
        input::get_cursor_position(&crate::app_ports::AppSide::of(app_handle))
            .map(|(x, y)| (x as f64, y as f64))
    });
    let choice = choose_overlay_screen(window, cursor, &screens);
    // Only how the screen was chosen, never anything about the window.
    if logged {
        log::debug!(
            "Overlay screen: {:?} of {} screen(s)",
            choice,
            screens.len()
        );
    }
    let monitor = match choice {
        OverlayScreen::Window(index) | OverlayScreen::Cursor(index) => {
            monitors.into_iter().nth(index)
        }
        OverlayScreen::Primary => app_handle.primary_monitor().ok().flatten(),
    };
    monitor.map(|monitor| (monitor, choice))
}

/// DanyWhere: which screen the overlay goes to, and why (for the log).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayScreen {
    /// The screen at this index holds most of the frontmost window.
    Window(usize),
    /// The screen at this index has the mouse pointer.
    Cursor(usize),
    /// Neither told: the main screen.
    Primary,
}

/// A monitor's bounds as tao reports them, in the space the window frame and
/// the cursor use. `divisor` is the monitor's own scale on macOS and Linux:
/// tao multiplies each monitor's origin and size in points by that monitor's
/// scale, so dividing by it gives points again, even with mixed scales. On
/// Windows it is 1, everything there being physical pixels.
fn monitor_bounds(
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    divisor: f64,
) -> ScreenRect {
    ScreenRect {
        x: position.x as f64 / divisor,
        y: position.y as f64 / divisor,
        width: size.width as f64 / divisor,
        height: size.height as f64 / divisor,
    }
}

/// Chooses the overlay's screen from the frontmost window's frame, the mouse
/// pointer and the screens' bounds, all in one space:
///
/// 1. the screen sharing the largest area with the window; on a tie the one
///    with the pointer, if it is among them, else the first in the list;
/// 2. with no window, or one on no screen (e.g. minimized), the screen with
///    the pointer;
/// 3. else the main screen.
fn choose_overlay_screen(
    window: Option<ScreenRect>,
    cursor: Option<(f64, f64)>,
    screens: &[ScreenRect],
) -> OverlayScreen {
    let cursor_screen =
        cursor.and_then(|point| screens.iter().position(|screen| screen.contains(point)));
    if let Some(window) = window {
        let areas: Vec<f64> = screens
            .iter()
            .map(|screen| screen.overlap_area(&window))
            .collect();
        let largest = areas.iter().copied().fold(0.0, f64::max);
        if largest > 0.0 {
            let index = cursor_screen
                .filter(|&index| areas[index] == largest)
                .or_else(|| areas.iter().position(|&area| area == largest));
            if let Some(index) = index {
                return OverlayScreen::Window(index);
            }
        }
    }
    match cursor_screen {
        Some(index) => OverlayScreen::Cursor(index),
        None => OverlayScreen::Primary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> ScreenRect {
        ScreenRect {
            x,
            y,
            width,
            height,
        }
    }

    /// A MacBook (1512x982 points) and a screen to its right, 200 points
    /// higher.
    fn two_screens() -> [ScreenRect; 2] {
        [
            rect(0.0, 0.0, 1512.0, 982.0),
            rect(1512.0, -200.0, 2560.0, 1440.0),
        ]
    }

    #[test]
    fn the_screen_holding_most_of_the_window_gets_the_overlay() {
        let screens = two_screens();
        // 312 points on the left screen, 688 on the right one.
        let window = rect(1200.0, 100.0, 1000.0, 600.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((100.0, 100.0)), &screens),
            OverlayScreen::Window(1),
            "the window wins over the cursor"
        );
        let window = rect(100.0, 100.0, 800.0, 600.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((2000.0, 0.0)), &screens),
            OverlayScreen::Window(0)
        );
        assert_eq!(
            choose_overlay_screen(Some(window), None, &screens),
            OverlayScreen::Window(0)
        );
    }

    #[test]
    fn without_a_window_the_cursor_picks_the_screen() {
        let screens = two_screens();
        assert_eq!(
            choose_overlay_screen(None, Some((2000.0, -150.0)), &screens),
            OverlayScreen::Cursor(1)
        );
        assert_eq!(
            choose_overlay_screen(None, Some((1511.5, 981.0)), &screens),
            OverlayScreen::Cursor(0)
        );
    }

    /// A minimized window on Windows sits at -32000, -32000.
    #[test]
    fn a_window_on_no_screen_leaves_the_choice_to_the_cursor() {
        let screens = two_screens();
        let window = rect(-32000.0, -32000.0, 160.0, 28.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((2000.0, 0.0)), &screens),
            OverlayScreen::Cursor(1)
        );
    }

    #[test]
    fn without_window_or_cursor_on_a_screen_the_main_screen_gets_it() {
        let screens = two_screens();
        assert_eq!(
            choose_overlay_screen(None, None, &screens),
            OverlayScreen::Primary
        );
        assert_eq!(
            choose_overlay_screen(None, Some((9000.0, 9000.0)), &screens),
            OverlayScreen::Primary
        );
        let window = rect(100.0, 100.0, 800.0, 600.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((100.0, 100.0)), &[]),
            OverlayScreen::Primary,
            "no screen listed"
        );
    }

    /// A window split exactly in half goes to the screen with the cursor;
    /// without one there, to the first screen in the list.
    #[test]
    fn a_tie_goes_to_the_cursors_screen_else_to_the_first() {
        let screens = [
            rect(0.0, 0.0, 1000.0, 800.0),
            rect(1000.0, 0.0, 1000.0, 800.0),
        ];
        let window = rect(500.0, 100.0, 1000.0, 400.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((1500.0, 50.0)), &screens),
            OverlayScreen::Window(1)
        );
        assert_eq!(
            choose_overlay_screen(Some(window), Some((9000.0, 50.0)), &screens),
            OverlayScreen::Window(0)
        );
        assert_eq!(
            choose_overlay_screen(Some(window), None, &screens),
            OverlayScreen::Window(0)
        );
    }

    /// macOS, Retina (2.0) on the left, a plain screen (1.0) to its right:
    /// tao reports each monitor's points times its own scale.
    #[test]
    fn mixed_scales_retina_left_plain_right() {
        let screens = [
            monitor_bounds(
                PhysicalPosition::new(0, 0),
                PhysicalSize::new(3024, 1964),
                2.0,
            ),
            monitor_bounds(
                PhysicalPosition::new(1512, -200),
                PhysicalSize::new(2560, 1440),
                1.0,
            ),
        ];
        assert_eq!(screens, two_screens());
        let window = rect(1700.0, 100.0, 900.0, 600.0);
        assert_eq!(
            choose_overlay_screen(Some(window), Some((100.0, 100.0)), &screens),
            OverlayScreen::Window(1)
        );
    }

    /// macOS, a plain screen on the left and Retina to its right: the Retina
    /// screen starts at 1920 points, which tao reports as 3840.
    #[test]
    fn mixed_scales_plain_left_retina_right() {
        let position = PhysicalPosition::new(3840, 0);
        let size = PhysicalSize::new(3024, 1964);
        let screens = [
            monitor_bounds(
                PhysicalPosition::new(0, 0),
                PhysicalSize::new(1920, 1080),
                1.0,
            ),
            monitor_bounds(position, size, 2.0),
        ];
        assert_eq!(screens[1], rect(1920.0, 0.0, 1512.0, 982.0));
        let window = rect(2000.0, 100.0, 800.0, 600.0);
        assert_eq!(
            choose_overlay_screen(Some(window), None, &screens),
            OverlayScreen::Window(1)
        );
        // Comparing tao's values as they are, the window would be on no
        // screen at all.
        let unscaled = [screens[0], monitor_bounds(position, size, 1.0)];
        assert_ne!(
            choose_overlay_screen(Some(window), None, &unscaled),
            OverlayScreen::Window(1)
        );
    }

    /// macOS, a plain screen left of the Retina main screen and higher, so
    /// its origin is negative.
    #[test]
    fn mixed_scales_with_a_negative_origin() {
        let screens = [
            monitor_bounds(
                PhysicalPosition::new(-2560, -200),
                PhysicalSize::new(2560, 1440),
                1.0,
            ),
            monitor_bounds(
                PhysicalPosition::new(0, 0),
                PhysicalSize::new(3024, 1964),
                2.0,
            ),
        ];
        assert_eq!(screens[0], rect(-2560.0, -200.0, 2560.0, 1440.0));
        assert_eq!(screens[1], rect(0.0, 0.0, 1512.0, 982.0));
        assert_eq!(
            choose_overlay_screen(
                Some(rect(-1800.0, 100.0, 1200.0, 800.0)),
                Some((700.0, 500.0)),
                &screens
            ),
            OverlayScreen::Window(0)
        );
        // 300 points on the left screen, 900 on the main one.
        assert_eq!(
            choose_overlay_screen(
                Some(rect(-300.0, 100.0, 1200.0, 700.0)),
                Some((-1000.0, 500.0)),
                &screens
            ),
            OverlayScreen::Window(1)
        );
    }

    /// Windows: monitors, the cursor and the foreground window's monitor
    /// (from MonitorFromWindow) are all physical pixels, compared unscaled.
    #[test]
    fn on_windows_everything_is_compared_in_physical_pixels() {
        let screens = [
            monitor_bounds(
                PhysicalPosition::new(0, 0),
                PhysicalSize::new(1920, 1080),
                1.0,
            ),
            monitor_bounds(
                PhysicalPosition::new(1920, 0),
                PhysicalSize::new(3840, 2160),
                1.0,
            ),
        ];
        // The second monitor runs at 150 %; MonitorFromWindow reports its
        // bounds as they are.
        let foreground_monitor = rect(1920.0, 0.0, 3840.0, 2160.0);
        assert_eq!(
            choose_overlay_screen(Some(foreground_monitor), Some((100.0, 100.0)), &screens),
            OverlayScreen::Window(1)
        );
        assert_eq!(
            choose_overlay_screen(None, Some((5000.0, 1000.0)), &screens),
            OverlayScreen::Cursor(1)
        );
        // Scaling the bounds down as on macOS would miss a cursor that is
        // visibly on the monitor at 150 %.
        let scaled = monitor_bounds(
            PhysicalPosition::new(1920, 0),
            PhysicalSize::new(3840, 2160),
            1.5,
        );
        assert!(!scaled.contains((5000.0, 1000.0)));
    }
}
