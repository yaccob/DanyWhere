//! macOS: the pasteboards of this crate's tests, each of its own
//! (`pasteboardWithUniqueName`), never the user's clipboard.
//!
//! Only a process in a login session with a window server reaches the
//! pasteboard service; elsewhere (a build agent, a daemon, `test-on macos`)
//! no pasteboard is made and the test fails at once with that reason.
//!
//! One at a time: a test holds its pasteboard's turn
//! (`pasteboard_turn::alone`) from making it until it is released. AppKit
//! crashed now and then (SIGSEGV in `-[NSPasteboard
//! _updateTypeCacheIfNeeded]`, an enumeration mutated while it ran) where one
//! thread released its pasteboard (`releaseGlobally`) while others read
//! theirs; on several threads without `releaseGlobally`, or with it one
//! thread at a time, it never did. The app itself releases no pasteboard: it
//! uses the general one only. Making and releasing a test's pasteboard also
//! take the turn every access of the app's takes (`pasteboard_turn`), so
//! neither runs beside an access of a test that doesn't hold a [`Board`].

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::ClassType;
use objc2_app_kit::NSPasteboard;
use std::sync::MutexGuard;

/// A pasteboard nobody else uses. Dropped, it is released in the pasteboard
/// service (`releaseGlobally`) where [`unique`] made it, and left there where
/// [`unique_kept`] did. It holds the pasteboards' turn until then.
pub(crate) struct Board {
    board: Retained<NSPasteboard>,
    release: bool,
    // Dropped last, after the release.
    _turn: MutexGuard<'static, ()>,
}

impl std::ops::Deref for Board {
    type Target = NSPasteboard;

    fn deref(&self) -> &NSPasteboard {
        &self.board
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        if self.release {
            let board = &*self.board;
            // SAFETY: `releaseGlobally` takes no arguments and returns
            // nothing; the pasteboard is this test's own.
            let released = crate::pasteboard_turn::in_turn("Releasing a test's pasteboard", || {
                let () = unsafe { msg_send![board, releaseGlobally] };
            });
            if let Err(error) = released {
                log::warn!("{error}");
            }
        }
    }
}

fn made(release: bool) -> Board {
    let turn = crate::pasteboard_turn::alone();
    // SAFETY: a class method without arguments; the result may be nil.
    let board = crate::pasteboard_turn::in_turn("Making a test's pasteboard", || {
        let board: Option<Retained<NSPasteboard>> =
            unsafe { msg_send![NSPasteboard::class(), pasteboardWithUniqueName] };
        board
    })
    .expect("making a test's pasteboard")
    .expect("no pasteboard in this session: run these tests in a login session");
    Board {
        board,
        release,
        _turn: turn,
    }
}

/// A pasteboard of the test's own, released again when dropped.
pub(crate) fn unique() -> Board {
    made(true)
}

/// A pasteboard of the test's own that stays in the pasteboard service when
/// dropped, for a test whose read may still run after it returns. Such a
/// test waits for that read before it lets go of the turn.
pub(crate) fn unique_kept() -> Board {
    made(false)
}
