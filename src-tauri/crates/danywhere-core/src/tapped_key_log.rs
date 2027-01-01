//! DanyWhere: a key typed as such leaves no line in the log, on any level.
//!
//! On macOS with handy-keys a hold shortcut on a key without ⌃, ⌥ or ⌘
//! (Space, Return, ⇧ Space) is a tap-through key
//! (`key_combo::registration`): every press of it starts a dictation
//! secretly, and a tap drops it and hands the key to the application in
//! front. Typing a sentence presses such a key at every word or line. As
//! long as such a press doesn't become a dictation, no line says which key
//! it was, or that and when one was pressed:
//!
//! - the keyboard library's report of a tap-through press is logged only
//!   from its hold on ([`key_event_logged`], `shortcut::handy_keys`);
//! - whatever the coordinator's thread logs below Warn from such a press
//!   on, the secret start, the microphone, the profile chosen, the phase,
//!   a press remembered while a dictation is processed, is held
//!   ([`begin`]): written out once the press is a hold ([`write_out`]),
//!   each line with how long after the press it came, or forgotten at a
//!   tap ([`forget`]). A warning or an error goes out at once; none on
//!   that way names the key.
//!
//! The loggers ask [`holds`] and hand what it holds to [`keep`]: the app's
//! (`src-tauri/src/logging.rs`) and the core's tests' (`log_capture`). A
//! line another command of the coordinator logs while a press is held is
//! held with it, so a tap takes it along.
//!
//! The hold is the thread's, in a thread-local: it is about log lines, no
//! domain data, and a logger has nothing else to ask.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use log::Level;

use crate::transcription_coordinator::TapThroughPhase;

/// What begins a line written out after it was held, before how long
/// after the press it came.
pub const HELD_MARK: &str = "(held)";

/// The most lines a hold keeps; the lines past them are only counted.
pub const MOST_HELD: usize = 200;

/// How long a hold lasts at most: a press is a hold or a tap within its
/// hold time, at most a second. A hold older than this lost the report that
/// ends it, and whatever the thread logged since is written out
/// ([`write_out_if_older`]), so a dictation's lines aren't lost.
pub const LONGEST_HOLD: Duration = Duration::from_secs(10);

/// Whether the keyboard library's report on a combination is logged:
/// `tap_through` is the phase of a tap-through press, `None` for any other
/// combination, which somebody presses to work a dictation. A tap-through
/// press is logged from its hold on: its press and its tap are a key typed
/// as such until then.
pub fn key_event_logged(tap_through: Option<TapThroughPhase>) -> bool {
    match tap_through {
        None | Some(TapThroughPhase::Held | TapThroughPhase::Released) => true,
        Some(TapThroughPhase::Pressed | TapThroughPhase::Tapped) => false,
    }
}

/// A line held, with when it came.
struct HeldLine {
    at: Instant,
    level: Level,
    target: String,
    line: String,
}

/// What a thread holds since its press.
struct Held {
    since: Instant,
    lines: Vec<HeldLine>,
    /// Lines past [`MOST_HELD`], dropped.
    past_most: usize,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// This thread holds its lines below Warn from now on; what it held before
/// is forgotten.
pub fn begin() {
    let held = Held {
        since: Instant::now(),
        lines: Vec::new(),
        past_most: 0,
    };
    let _ = HELD.try_with(|slot| *slot.borrow_mut() = Some(held));
}

/// Ends this thread's hold and logs what it held, in its order, each line
/// with [`HELD_MARK`] and how long after the press it came.
pub fn write_out() {
    let Some(held) = HELD
        .try_with(|slot| slot.borrow_mut().take())
        .ok()
        .flatten()
    else {
        return;
    };
    let logger = log::logger();
    for line in held.lines {
        let after = line.at.saturating_duration_since(held.since).as_millis();
        logger.log(
            &log::Record::builder()
                .level(line.level)
                .target(&line.target)
                .args(format_args!(
                    "{HELD_MARK} {after} ms after the press: {}",
                    line.line
                ))
                .build(),
        );
    }
    if held.past_most > 0 {
        log::debug!(
            "{HELD_MARK} {} more lines of the press were dropped",
            held.past_most
        );
    }
}

/// Writes out what this thread holds where its hold began more than
/// [`LONGEST_HOLD`] before `now`.
pub fn write_out_if_older(now: Instant) {
    let older = HELD
        .try_with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|held| now.saturating_duration_since(held.since) > LONGEST_HOLD)
        })
        .unwrap_or(false);
    if older {
        write_out();
    }
}

/// Ends this thread's hold and drops what it held.
pub fn forget() {
    let _ = HELD.try_with(|slot| slot.borrow_mut().take());
}

/// Runs `work` with this thread's lines below Warn dropped: for a question
/// that plays a step without carrying it out, whose lines would say that
/// it happened (`CoordinatorState::look_at_offer`). Where the thread holds its
/// lines already, they are held with the rest.
pub fn without_lines<R>(work: impl FnOnce() -> R) -> R {
    if holding() {
        return work();
    }
    begin();
    let done = work();
    forget();
    done
}

/// Whether this thread holds a line of `level` now: one below Warn while
/// it holds.
pub fn holds(level: Level) -> bool {
    level > Level::Warn
        && HELD
            .try_with(|slot| slot.borrow().is_some())
            .unwrap_or(false)
}

/// Whether this thread holds its lines now, for work it hands to another
/// thread, which then holds its own (`AudioRecordingManager`'s close of an
/// idle microphone).
pub fn holding() -> bool {
    holds(Level::Trace)
}

/// Keeps a line [`holds`] held: its `level`, `target` and text.
pub fn keep(level: Level, target: &str, line: String) {
    let _ = HELD.try_with(|slot| {
        if let Some(held) = slot.borrow_mut().as_mut() {
            if held.lines.len() < MOST_HELD {
                held.lines.push(HeldLine {
                    at: Instant::now(),
                    level,
                    target: target.to_string(),
                    line,
                });
            } else {
                held.past_most += 1;
            }
        }
    });
}

#[cfg(test)]
mod tests;
