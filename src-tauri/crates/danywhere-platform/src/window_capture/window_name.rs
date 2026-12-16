//! DanyWhere: the frontmost window of an application in macOS's window
//! list, named so that two names are equal only for the same window
//! (`own_keys_out::front_window`): the process with the window's number,
//! `kCGWindowNumber`, which the list gives without Screen Recording.

use super::{frontmost_listed, ListedWindow};

/// `pid`'s frontmost window in `windows` (front to back, as
/// `frontmost_window_of` finds it), named `<pid>:<number>`. Two windows of
/// one application with the same frame have two names; a window moved or
/// resized keeps its name.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn front_window_name_of(windows: &[ListedWindow], pid: i32) -> Option<String> {
    frontmost_listed(windows, pid).map(|window| format!("{pid}:{}", window.number))
}

#[cfg(test)]
mod tests {
    use super::super::ScreenRect;
    use super::*;

    fn window(number: u32, owner_pid: i32, layer: i32, x: f64, width: f64) -> ListedWindow {
        ListedWindow {
            number,
            owner_pid,
            layer,
            alpha: 1.0,
            bounds: ScreenRect {
                x,
                y: 40.0,
                width,
                height: 600.0,
            },
        }
    }

    #[test]
    fn two_windows_of_one_app_with_the_same_frame_have_two_names() {
        // Two maximized browser windows; Cmd-backtick brings the second up.
        let first = window(4711, 77, 0, 0.0, 1440.0);
        let second = window(4712, 77, 0, 0.0, 1440.0);
        let before = front_window_name_of(&[first, second], 77);
        let after = front_window_name_of(&[second, first], 77);
        assert!(before.is_some());
        assert_ne!(before, after);
    }

    #[test]
    fn a_window_moved_or_resized_keeps_its_name() {
        assert_eq!(
            front_window_name_of(&[window(4711, 77, 0, 0.0, 1440.0)], 77),
            front_window_name_of(&[window(4711, 77, 0, 300.0, 800.0)], 77)
        );
    }

    #[test]
    fn the_name_is_of_the_apps_frontmost_window_past_others_in_front() {
        let others = window(9, 500, 0, 0.0, 900.0);
        let menu = window(10, 77, 101, 0.0, 200.0);
        let front = window(11, 77, 0, 0.0, 900.0);
        assert_eq!(
            front_window_name_of(&[others, menu, front], 77),
            Some("77:11".to_string())
        );
        assert_eq!(front_window_name_of(&[others], 77), None);
    }
}
