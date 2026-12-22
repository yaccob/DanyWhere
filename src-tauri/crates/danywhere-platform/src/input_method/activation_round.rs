//! DanyWhere: the activation round of the input method on macOS
//! (`InputSources::reconnect_focused_field`): DanyWhere takes the
//! activation from the application in front for a moment and gives it
//! straight back, so that macOS hands that application's focused field to
//! DanyWhere's input source.
//!
//! Activating DanyWhere brings its windows in front of every other
//! application's, and giving the activation back brings only that
//! application's main and key window in front again (AppKit's default
//! without `NSApplicationActivateAllWindows`). A settings window that lay
//! behind other windows stayed in front of them after the dictation. So
//! the round notes first where DanyWhere's own windows lie and puts them
//! back there once the activation went back: a dictation never brings the
//! main window forward.
//!
//! The steps are a port ([`Round`]), so this order of them is tested on
//! every system; the macOS side is `platform::sources`.

use crate::window_capture::OwnPlace;

/// What the round asks of the system.
pub trait Round {
    /// Where DanyWhere's own windows lie now, each below the nearest window
    /// of another application above it (`window_capture::own_window_places`).
    fn own_places(&self) -> Vec<OwnPlace>;
    /// Activates DanyWhere; the process id of the application that was in
    /// front, or `None` when that is DanyWhere itself or unknown (then
    /// nothing happened).
    fn take_from_front(&self) -> Option<i32>;
    /// Waits while DanyWhere holds the activation.
    fn hold(&self);
    /// Activates the application with `pid` again.
    fn give_back(&self, pid: i32) -> bool;
    /// Orders each own window below the window it lay below, from the back
    /// to the front, never making one key.
    fn put_back(&self, places: &[OwnPlace]);
}

/// Takes the activation round; returns whether the activation went back to
/// the application that was in front.
pub fn go_round(round: &impl Round) -> bool {
    let places = round.own_places();
    let Some(front) = round.take_from_front() else {
        return false;
    };
    round.hold();
    let went_back = round.give_back(front);
    // Also where the activation didn't go back: DanyWhere's windows are
    // where they were all the same.
    if !places.is_empty() {
        round.put_back(&places);
    }
    went_back
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_capture::own_places_in_stack;
    use std::cell::RefCell;

    const OWN: i32 = 1;
    const FRONT: i32 = 2;
    const THIRD: i32 = 3;

    /// macOS's windows on layer 0, front to back, as (number, pid), played
    /// as AppKit orders them.
    struct Screen {
        stack: RefCell<Vec<(u32, i32)>>,
        front_app: Option<i32>,
    }

    impl Screen {
        fn new(stack: &[(u32, i32)]) -> Self {
            Screen {
                stack: RefCell::new(stack.to_vec()),
                front_app: Some(FRONT),
            }
        }

        fn order(&self) -> Vec<u32> {
            self.stack
                .borrow()
                .iter()
                .map(|(number, _)| *number)
                .collect()
        }

        /// Moves the windows `which` picks to the front, in their order.
        fn bring_forward(&self, which: impl Fn(usize, &(u32, i32)) -> bool) {
            let mut stack = self.stack.borrow_mut();
            let (forward, rest): (Vec<_>, Vec<_>) = stack
                .iter()
                .enumerate()
                .partition(|(index, window)| which(*index, window));
            *stack = forward
                .into_iter()
                .chain(rest)
                .map(|(_, window)| *window)
                .collect();
        }
    }

    impl Round for Screen {
        fn own_places(&self) -> Vec<OwnPlace> {
            own_places_in_stack(&self.stack.borrow(), OWN)
        }

        // `activateIgnoringOtherApps:` brings every window of DanyWhere's
        // in front.
        fn take_from_front(&self) -> Option<i32> {
            let front = self.front_app?;
            self.bring_forward(|_, (_, pid)| *pid == OWN);
            Some(front)
        }

        fn hold(&self) {}

        // Without `NSApplicationActivateAllWindows` only the application's
        // main and key window, its frontmost, comes in front again.
        fn give_back(&self, pid: i32) -> bool {
            let first = self.stack.borrow().iter().position(|(_, p)| *p == pid);
            if let Some(first) = first {
                self.bring_forward(|index, _| index == first);
            }
            true
        }

        // `orderWindow:NSWindowBelow relativeTo:`.
        fn put_back(&self, places: &[OwnPlace]) {
            for place in places {
                let mut stack = self.stack.borrow_mut();
                let Some(from) = stack.iter().position(|(n, _)| *n == place.own) else {
                    continue;
                };
                let window = stack.remove(from);
                let Some(to) = stack.iter().position(|(n, _)| *n == place.below) else {
                    stack.insert(from, window);
                    continue;
                };
                stack.insert(to + 1, window);
            }
        }
    }

    #[test]
    fn the_settings_window_behind_two_windows_of_the_app_in_front_stays_behind_them() {
        let screen = Screen::new(&[(20, FRONT), (21, FRONT), (10, OWN)]);
        assert!(go_round(&screen));
        assert_eq!(screen.order(), vec![20, 21, 10]);
    }

    #[test]
    fn the_settings_window_behind_another_application_s_window_stays_behind_it() {
        let screen = Screen::new(&[(20, FRONT), (30, THIRD), (10, OWN), (31, THIRD)]);
        assert!(go_round(&screen));
        assert_eq!(screen.order(), vec![20, 30, 10, 31]);
    }

    #[test]
    fn two_own_windows_keep_their_order_and_their_places() {
        let screen = Screen::new(&[(20, FRONT), (10, OWN), (21, FRONT), (11, OWN), (30, THIRD)]);
        assert!(go_round(&screen));
        assert_eq!(screen.order(), vec![20, 10, 21, 11, 30]);
    }

    #[test]
    fn without_an_own_window_on_screen_only_the_activation_goes_round() {
        let screen = Screen::new(&[(20, FRONT), (21, FRONT), (30, THIRD)]);
        assert!(go_round(&screen));
        assert_eq!(screen.order(), vec![20, 21, 30]);
    }

    #[test]
    fn with_danywhere_in_front_nothing_goes_round() {
        let mut screen = Screen::new(&[(10, OWN), (20, FRONT)]);
        screen.front_app = None;
        assert!(!go_round(&screen));
        assert_eq!(screen.order(), vec![10, 20]);
    }
}
