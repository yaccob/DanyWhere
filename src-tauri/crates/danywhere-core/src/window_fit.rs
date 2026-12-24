//! DanyWhere: where the main window opens, so that it lies wholly inside the
//! free part of a screen: not under the taskbar, the Dock, the menu bar or a
//! panel, and not beside every screen (`fit`).
//!
//! Plain numbers only. Every rectangle is in one coordinate space, which the
//! caller chooses: physical pixels on Windows, points (logical pixels) on
//! macOS and Linux. A screen's `scale` says how many units of that space one
//! logical pixel takes on it, so the window's smallest size, given in logical
//! pixels, is as large on each screen as the window itself makes it.

/// A rectangle in the caller's coordinate space: its upper left corner and
/// its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// Whether `other` lies wholly inside this rectangle; its edges may touch.
    pub fn contains(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    /// The area the two rectangles share, 0 where they don't meet.
    pub fn overlap_area(&self, other: &Rect) -> f64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        if width <= 0.0 || height <= 0.0 {
            0.0
        } else {
            width * height
        }
    }
}

/// One screen as the rule needs it: the part of it that is free for windows
/// (without taskbar, Dock, menu bar or panels) and its scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub free: Rect,
    /// Units of the coordinate space per logical pixel on this screen.
    pub scale: f64,
}

/// The screen a window that wants `wanted` goes to: the one whose free part
/// holds most of it (the first of several that hold as much), else the main
/// screen `primary`. `None` without screens.
pub fn screen_for(wanted: &Rect, screens: &[Screen], primary: usize) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (index, screen) in screens.iter().enumerate() {
        let area = screen.free.overlap_area(wanted);
        if area > 0.0 && best.is_none_or(|(_, largest)| area > largest) {
            best = Some((index, area));
        }
    }
    match best {
        Some((index, _)) => Some(index),
        None if screens.is_empty() => None,
        None => Some(primary.min(screens.len() - 1)),
    }
}

/// The rectangle the window opens in, from the one it wants (`wanted`), its
/// smallest size in logical pixels (`min_logical`: width, height) and the
/// screens (`primary` is the main screen's index).
///
/// A window that lies wholly inside the free part of its screen stays where
/// it is, to the pixel. One that doesn't is moved first, by as little as
/// takes, and made smaller only along a side that is longer than the free
/// part, never below its smallest size; if even that doesn't fit, its upper
/// left corner lies in the free part's upper left corner, so that the title
/// bar can be reached. Without screens nothing is known, and `wanted` stays.
pub fn fit(wanted: Rect, min_logical: (f64, f64), screens: &[Screen], primary: usize) -> Rect {
    let Some(index) = screen_for(&wanted, screens, primary) else {
        return wanted;
    };
    let screen = screens[index];
    let free = screen.free;
    if free.contains(&wanted) {
        return wanted;
    }
    let scale = if screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    let width = shrink(wanted.width, free.width, min_logical.0 * scale);
    let height = shrink(wanted.height, free.height, min_logical.1 * scale);
    Rect {
        x: slide(wanted.x, width, free.x, free.width),
        y: slide(wanted.y, height, free.y, free.height),
        width,
        height,
    }
}

/// A side's length: as wanted where it fits, else the free length, but never
/// below the smallest.
fn shrink(wanted: f64, free: f64, smallest: f64) -> f64 {
    if wanted <= free {
        wanted
    } else {
        free.max(smallest).min(wanted)
    }
}

/// A side's start: moved as little as takes to end inside the free part, and
/// at the free part's start where the side is longer than it.
fn slide(wanted: f64, length: f64, free_start: f64, free_length: f64) -> f64 {
    if length > free_length {
        return free_start;
    }
    // Rounding may put the last start a hair before the first one.
    let last = (free_start + free_length - length).max(free_start);
    wanted.clamp(free_start, last)
}

/// Where a window comes that is read beside another one, `anchor`, whose
/// controls are to stay in sight (the manual beside the settings), as both
/// show: on the side of `anchor`, on its screen, that has room for it, the
/// right one first; without that much room on either, on the side with more
/// of it, narrowed to it as far as its smallest size allows, so that it covers
/// as little as can be. Its upper edge is `anchor`'s, where it fits.
///
/// `now` is the window as it stands, with its place where it has one already:
/// `None` where it covers no more of `anchor` there than it would here, since
/// the person may have put it there. `None` without screens too.
pub fn beside(
    now: (Option<(f64, f64)>, f64, f64),
    anchor: &Rect,
    min_logical: (f64, f64),
    screens: &[Screen],
    primary: usize,
) -> Option<Rect> {
    let (place, width, height) = now;
    let screen = screens[screen_for(anchor, screens, primary)?];
    let scale = if screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    let left = (anchor.x - screen.free.x).max(0.0);
    let right = (screen.free.right() - anchor.right()).max(0.0);
    // Of two sides with as little room the left one: the settings have the
    // sidebar there, and their controls at the right.
    let to_the_right = right >= width || (left < width && right > left);
    let room = if to_the_right { right } else { left };
    let width = width.min(room.max(min_logical.0 * scale));
    let x = if to_the_right {
        anchor.right()
    } else {
        anchor.x - width
    };
    let free = [Screen { ..screen }];
    let best = fit(Rect::new(x, anchor.y, width, height), min_logical, &free, 0);
    let stays = place.is_some_and(|(x, y)| {
        let here = Rect::new(x, y, now.1, height);
        here.overlap_area(anchor) <= best.overlap_area(anchor)
    });
    (!stays).then_some(best)
}

/// How the main window stands just before it is shown: whether the person
/// is looking at it (visible and not minimized before it was shown), and,
/// once a minimized window was given back, whether it is maximized or full
/// screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowState {
    pub looked_at: bool,
    pub maximized: bool,
    pub full_screen: bool,
}

/// Whether the window is fitted (`fit`) before it is shown: not while the
/// person looks at it, and not while it is maximized or full screen, whose
/// place and size the system keeps (on Windows a maximized window's outer
/// rectangle reaches past the free part on every side, and setting a size or
/// a place would end its maximized state).
pub fn fits_before_showing(state: WindowState) -> bool {
    !state.looked_at && !state.maximized && !state.full_screen
}

#[cfg(test)]
mod tests;
