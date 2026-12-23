//! DanyWhere: macOS's own way of ending the app, `terminate:`, asked first.
//!
//! The Dock's Quit, a log-out, a restart and a shutdown send the app the
//! Apple Event "quit", which AppKit answers with `terminate:`: the process
//! ends right after `applicationWillTerminate:`, where a window can save
//! nothing any more. AppKit asks the delegate before that
//! (`applicationShouldTerminate:`), but tao's, the app's, has no answer to
//! it. [`ask_first`] gives it one: the caller hears of the end and may put it
//! off, and [`end_now`] lets it go on. AppKit runs the main run loop
//! meanwhile, in the mode of a modal panel, which tao's events and WebKit's
//! belong to.
//!
//! The answer is never "no" (`NSTerminateCancel`): that would call a
//! person's log-out off.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_core_foundation::{kCFRunLoopCommonModes, CFRunLoop};

type Ask = Box<dyn Fn() -> bool + Send + Sync>;

/// Who is asked; a process has one app.
static ASK: OnceLock<Ask> = OnceLock::new();

/// An end was put off and waits for [`end_now`].
static WAITS: AtomicBool = AtomicBool::new(false);

/// Why nobody will be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAsked {
    /// The app has no delegate (yet).
    NoDelegate,
    /// The delegate answers `applicationShouldTerminate:` itself.
    AnswersItself,
    /// Somebody is asked already.
    Again,
}

/// From now on `ask` runs, on the main thread, each time macOS wants to end
/// the app: `true` puts the end off until [`end_now`], which the caller has
/// to call in the end; `false` lets the app end at once. While an end waits
/// it isn't asked again.
pub fn ask_first(
    mtm: MainThreadMarker,
    ask: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<(), NotAsked> {
    let app = NSApplication::sharedApplication(mtm);
    let delegate = app.delegate().ok_or(NotAsked::NoDelegate)?;
    if ASK.get().is_some() {
        return Err(NotAsked::Again);
    }
    let object: &AnyObject = delegate.as_ref();
    let class: *const AnyClass = object.class();
    let answer: extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply =
        should_terminate;
    // SAFETY: the class is the delegate's own, and the function has the
    // signature AppKit calls the method with, which the encoding says: an
    // NSUInteger from self, the selector and the application.
    // `class_addMethod` replaces nothing.
    let added = unsafe {
        class_addMethod(
            class.cast_mut(),
            sel!(applicationShouldTerminate:),
            std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply,
                Imp,
            >(answer),
            c"Q@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        return Err(NotAsked::AnswersItself);
    }
    let _ = ASK.set(Box::new(ask));
    // AppKit notes which methods a delegate has as it is set.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
    Ok(())
}

/// AppKit's question, on the main thread.
extern "C-unwind" fn should_terminate(
    _delegate: &AnyObject,
    _selector: Sel,
    _app: &AnyObject,
) -> NSApplicationTerminateReply {
    let Some(ask) = ASK.get() else {
        return NSApplicationTerminateReply::TerminateNow;
    };
    // Before the question: its answer may be to end right away.
    if WAITS.swap(true, Ordering::SeqCst) {
        return NSApplicationTerminateReply::TerminateLater;
    }
    // A panic, which would run on through AppKit's frames, counts as
    // "nothing to wait for": nobody would let the end go on, and neither this
    // one nor a later one would ever come.
    if catch_unwind(AssertUnwindSafe(ask)).unwrap_or(false) {
        return NSApplicationTerminateReply::TerminateLater;
    }
    WAITS.store(false, Ordering::SeqCst);
    NSApplicationTerminateReply::TerminateNow
}

/// Lets the end that waits go on; whether one waited. From any thread; the
/// main one carries it out once it is free.
pub fn end_now() -> bool {
    if !WAITS.load(Ordering::SeqCst) {
        return false;
    }
    let Some(main) = CFRunLoop::main() else {
        return false;
    };
    let reply = block2::RcBlock::new(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(true);
        }
    });
    // SAFETY: the mode is one, and the block needs nothing but the main
    // thread, which runs it. The common modes hold the modal panel's, in
    // which AppKit waits.
    unsafe {
        main.perform_block(
            kCFRunLoopCommonModes.map(|mode| mode.as_ref()),
            Some(&reply),
        );
    }
    main.wake_up();
    true
}
