//! DanyWhere, macOS: the Space a window of DanyWhere's own comes up on.
//! Nothing on other systems, where a window that is shown comes to the
//! person by itself.
//!
//! macOS shows a window on the Space it was last on, and a new one of an
//! application that is in the Dock never on the Space of another program in
//! full screen, but on the desktop beside it: with DanyWhere in front already
//! nothing takes the person there, and the window opens unseen (user,
//! 2026-12-24). A window told to follow ([`follow`]) comes to the Space the
//! person is on. Into another program's full screen macOS lets it only while
//! the application is not in the Dock, and an application that enters the
//! Dock there throws the person out onto a desktop; so who shows a window
//! asks [`over_full_screen`] first and has the Dock wait
//! (`app_ports::window_space` in the app).
//!
//! Which kind of Space a screen shows, macOS tells in no public way
//! (`currentSystemPresentationOptions` says 0 there, measured on macOS 27);
//! the window server's own list, which window managers read too, does. It is
//! looked up as DanyWhere runs: without it no screen counts as one in full
//! screen, and DanyWhere enters the Dock as ever.

/// The kind of Space each display shows, as the window server names both.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShownSpace {
    /// The display's UUID; "Main" where the displays share their Spaces.
    display: String,
    kind: i64,
}

/// The kind of a Space that a window in full screen has to itself.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const FULL_SCREEN: i64 = 4;

/// Whether `display` shows a Space in full screen. Displays that share their
/// Spaces are one entry, which counts for each of them.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn full_screen_on(shown: &[ShownSpace], display: &str) -> bool {
    match (shown.iter().find(|space| space.display == display), shown) {
        (Some(space), _) | (None, [space]) => space.kind == FULL_SCREEN,
        (None, _) => false,
    }
}

#[cfg(target_os = "macos")]
pub use mac::{follow, give_front_back, in_front, on_change, over_full_screen};

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_void, CStr};
    use std::ptr::NonNull;

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSScreen, NSWindow,
        NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
        NSWorkspaceActiveSpaceDidChangeNotification,
    };
    use objc2_foundation::{
        ns_string, NSArray, NSDictionary, NSNotification, NSNumber, NSRect, NSString,
    };

    use super::{full_screen_on, ShownSpace};

    #[link(name = "ColorSync", kind = "framework")]
    extern "C" {
        /// Returns a CFUUID the caller owns.
        fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *mut AnyObject;
    }

    extern "C" {
        /// Returns a CFString the caller owns, which is an NSString.
        fn CFUUIDCreateString(allocator: *const c_void, uuid: *const AnyObject) -> *mut NSString;
    }

    /// `window` comes to the Space the person is on as it is shown next, or
    /// stays with its own again. Not one that has a Space to itself. One open
    /// on another Space is taken off it first: macOS leaves it there else and
    /// takes the person to it.
    ///
    /// # Safety
    ///
    /// `window` is a live NSWindow, and this runs on the main thread.
    pub unsafe fn follow(window: *mut c_void, follows: bool) {
        let window = unsafe { &*(window as *const NSWindow) };
        let now = window.collectionBehavior();
        // AppKit refuses both at once with an exception.
        if window.styleMask().contains(NSWindowStyleMask::FullScreen)
            || now.contains(NSWindowCollectionBehavior::CanJoinAllSpaces)
        {
            return;
        }
        let mut wanted = now;
        wanted.set(NSWindowCollectionBehavior::MoveToActiveSpace, follows);
        if wanted != now {
            window.setCollectionBehavior(wanted);
        }
        if follows && window.isVisible() && !window.isOnActiveSpace() {
            window.orderOut(None);
        }
    }

    /// Whether another program in full screen fills the screen of one of
    /// `windows`, or the one with the keyboard.
    ///
    /// # Safety
    ///
    /// `windows` are live NSWindows, and this runs on the main thread.
    pub unsafe fn over_full_screen(windows: &[*mut c_void]) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let shown = shown_spaces();
        if shown.is_empty() {
            return false;
        }
        let screens = NSScreen::screens(mtm);
        let mut asked: Vec<u32> = NSScreen::mainScreen(mtm)
            .and_then(|screen| display_of(&screen))
            .into_iter()
            .collect();
        for window in windows {
            let window = unsafe { &*(*window as *const NSWindow) };
            // By its frame: a hidden window names no screen.
            asked.extend(
                screens
                    .iter()
                    .max_by(|a, b| {
                        overlap(window.frame(), a.frame())
                            .total_cmp(&overlap(window.frame(), b.frame()))
                    })
                    .and_then(|screen| display_of(&screen)),
            );
        }
        // DanyWhere's own window in full screen is no other program's.
        let own: Vec<u32> = NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .filter(|window| {
                window.styleMask().contains(NSWindowStyleMask::FullScreen)
                    && window.isOnActiveSpace()
            })
            .filter_map(|window| window.screen().and_then(|screen| display_of(&screen)))
            .collect();
        asked.into_iter().any(|display| {
            !own.contains(&display)
                && uuid_of(display).is_some_and(|uuid| full_screen_on(&shown, &uuid))
        })
    }

    /// Whether `window` shows on a Space in front.
    ///
    /// # Safety
    ///
    /// `window` is a live NSWindow, and this runs on the main thread.
    pub unsafe fn in_front(window: *mut c_void) -> bool {
        let window = unsafe { &*(window as *const NSWindow) };
        window.isVisible() && window.isOnActiveSpace()
    }

    /// DanyWhere, in front and not in the Dock, hands the front back to the
    /// program before it: the one whose menu bar macOS kept, since DanyWhere
    /// has none there. AppKit's `deactivate` leaves DanyWhere in front
    /// (measured on macOS 27). Where there is none, hiding DanyWhere for a
    /// moment does it, which takes the overlay along for as long.
    pub fn give_front_back() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        if !app.isActive() {
            return;
        }
        let given = NSWorkspace::sharedWorkspace()
            .menuBarOwningApplication()
            .filter(|before| before.processIdentifier() as u32 != std::process::id())
            .is_some_and(|before| {
                before.activateWithOptions(NSApplicationActivationOptions::empty())
            });
        if !given {
            log::info!("No program before DanyWhere takes the front back; DanyWhere hides");
            app.hide(None);
            app.unhideWithoutActivation();
        }
    }

    /// Calls `changed` on the main thread whenever a screen shows another
    /// Space, for the app's whole life.
    pub fn on_change(changed: impl Fn() + 'static) {
        let block = block2::RcBlock::new(move |_: NonNull<NSNotification>| changed());
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: the name is AppKit's constant; no object filter and no
        // queue: it comes on the posting thread, AppKit's main thread.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceActiveSpaceDidChangeNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(token);
    }

    fn overlap(a: NSRect, b: NSRect) -> f64 {
        let along = |a: f64, a_length: f64, b: f64, b_length: f64| {
            ((a + a_length).min(b + b_length) - a.max(b)).max(0.0)
        };
        along(a.origin.x, a.size.width, b.origin.x, b.size.width)
            * along(a.origin.y, a.size.height, b.origin.y, b.size.height)
    }

    fn display_of(screen: &NSScreen) -> Option<u32> {
        screen
            .deviceDescription()
            .objectForKey(ns_string!("NSScreenNumber"))?
            .downcast_ref::<NSNumber>()
            .map(|number| number.unsignedIntValue())
    }

    fn uuid_of(display: u32) -> Option<String> {
        // SAFETY: both return an object the caller owns, or null, which
        // `from_raw` hands on as `None`.
        unsafe {
            let uuid = Retained::from_raw(CGDisplayCreateUUIDFromDisplayID(display))?;
            let text = Retained::from_raw(CFUUIDCreateString(std::ptr::null(), &*uuid))?;
            Some(text.to_string())
        }
    }

    /// The window server's list; empty where it can't be asked.
    fn shown_spaces() -> Vec<ShownSpace> {
        type Connection = unsafe extern "C" fn() -> i32;
        type Displays = unsafe extern "C" fn(i32) -> *mut NSArray<AnyObject>;
        let (Some(connection), Some(displays)) = (
            symbol(c"CGSMainConnectionID"),
            symbol(c"CGSCopyManagedDisplaySpaces"),
        ) else {
            return Vec::new();
        };
        // SAFETY: the two calls as every window manager declares them; the
        // second returns a CFArray the caller owns, which is an NSArray.
        let list = unsafe {
            let connection = std::mem::transmute::<*mut c_void, Connection>(connection);
            let displays = std::mem::transmute::<*mut c_void, Displays>(displays);
            Retained::from_raw(displays(connection()))
        };
        list.map(|list| list.iter().filter_map(|one| shown_space(&one)).collect())
            .unwrap_or_default()
    }

    fn shown_space(display: &AnyObject) -> Option<ShownSpace> {
        let display = display.downcast_ref::<NSDictionary>()?;
        let current = display.objectForKey(ns_string!("Current Space"))?;
        let kind = current
            .downcast_ref::<NSDictionary>()?
            .objectForKey(ns_string!("type"))?;
        let name = display.objectForKey(ns_string!("Display Identifier"))?;
        Some(ShownSpace {
            display: name.downcast_ref::<NSString>()?.to_string(),
            kind: kind.downcast_ref::<NSNumber>()?.longLongValue(),
        })
    }

    fn symbol(name: &CStr) -> Option<*mut c_void> {
        // SAFETY: only looks the name up in what is loaded.
        let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
        (!found.is_null()).then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(spaces: &[(&str, i64)]) -> Vec<ShownSpace> {
        spaces
            .iter()
            .map(|(display, kind)| ShownSpace {
                display: display.to_string(),
                kind: *kind,
            })
            .collect()
    }

    #[test]
    fn each_display_shows_a_space_of_its_own() {
        let three = shown(&[("A", 0), ("B", FULL_SCREEN), ("C", 0)]);
        assert!(!full_screen_on(&three, "A"));
        assert!(full_screen_on(&three, "B"));
        assert!(!full_screen_on(&three, "C"));
    }

    #[test]
    fn displays_that_share_their_spaces_are_one_entry() {
        assert!(full_screen_on(&shown(&[("Main", FULL_SCREEN)]), "A"));
        assert!(!full_screen_on(&shown(&[("Main", 0)]), "A"));
    }

    #[test]
    fn a_display_the_list_leaves_out_shows_no_full_screen() {
        assert!(!full_screen_on(&[], "A"));
        assert!(!full_screen_on(
            &shown(&[("B", FULL_SCREEN), ("C", FULL_SCREEN)]),
            "A"
        ));
    }
}
